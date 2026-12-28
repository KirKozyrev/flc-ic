use super::*;
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

const TARGET: &str = "https://example.test/table/maps/test.webp";
const PAGE: &str = "https://example.test/table/game";
const WEBP_HEADER: &[u8] = b"RIFF\x04\x00\x00\x00WEBP";

struct Fixture(TempDir);

impl Fixture {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("interception.json")
    }

    fn settings(&self) -> Value {
        json!({"enabled": true, "target_url": TARGET, "local_file": self.0.path().join("test.webp")})
    }

    fn configure(&self, settings: Value) -> Result<Asset, &'static str> {
        fs::write(self.path(), serde_json::to_vec(&settings).unwrap()).unwrap();
        load(&self.path())
    }
}

#[test]
fn missing_configuration() {
    assert_eq!(load(&Fixture::new().path()).err(), Some("config_missing"));
}

#[test]
fn disabled_configuration() {
    let f = Fixture::new();
    let mut settings = f.settings();
    settings["enabled"] = json!(false);
    assert_eq!(f.configure(settings).err(), Some("disabled"));
}

#[test]
fn invalid_configuration() {
    let f = Fixture::new();
    for (field, value) in [
        ("local_file", "relative.webp"),
        ("token", "placeholder"),
        ("target_url", "https://u:p@example.test/test.png"),
        ("target_url", "https://example.test/test.png?"),
        ("target_url", "https://example.test/test.png#part"),
        ("target_url", "https://example.test/*.png"),
        ("target_url", "https://*.example.test/test.png"),
        ("target_url", "https://example.test/other/../test.png"),
        ("target_url", "https://example.test/script.js"),
        ("target_url", "file:///test.png"),
    ] {
        let mut settings = f.settings();
        settings[field] = json!(value);
        assert!(f.configure(settings).is_err());
    }
    fs::write(f.path(), "{").unwrap();
    assert_eq!(load(&f.path()).err(), Some("invalid_config"));
    fs::write(f.path(), vec![b' '; MAX_CONFIG_BYTES as usize + 1]).unwrap();
    assert_eq!(load(&f.path()).err(), Some("config_too_large"));
}

#[test]
fn exact_get_from_selected_origin() {
    let f = Fixture::new();
    assert!(
        f.configure(f.settings())
            .unwrap()
            .matches("GET", TARGET, PAGE)
    );
}

#[test]
fn path_and_encoding_are_significant() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    for other in [
        "/maps/test.webp",
        "/table/maps/Test.webp",
        "/table/maps/%74est.webp",
        "/table/maps/a/../test.webp",
    ] {
        assert!(!asset.matches("GET", &format!("https://example.test{other}"), PAGE));
    }
}

#[test]
fn another_origin_is_ineligible() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    for origin in [
        "https://other.test",
        "https://example.test:444",
        "http://example.test",
    ] {
        assert!(!asset.matches("GET", TARGET, origin));
        assert!(!asset.matches("GET", &format!("{origin}/table/maps/test.webp"), PAGE));
    }
}

#[test]
fn only_get() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    for method in ["HEAD", "POST", "PUT", "PATCH", "DELETE", "get"] {
        assert!(!asset.matches(method, TARGET, PAGE));
    }
}

#[test]
fn query_is_significant_even_when_empty() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    for suffix in ["?", "?v=1", "#fragment"] {
        assert!(!asset.matches("GET", &format!("{TARGET}{suffix}"), PAGE));
    }
}

#[test]
fn missing_file() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    assert_eq!(asset.open().unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn read_errors_and_wrong_content() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    fs::write(&asset.path, WEBP_HEADER).unwrap();
    let (file, len) = asset.open().unwrap();
    // Deterministic short read on both Windows and Linux, even under a privileged test runner.
    let mut bytes = vec![0; len];
    assert_eq!(
        asset
            .read_into(file.take(3), &mut bytes, || false)
            .unwrap_err()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert!(
        asset
            .read_into(&b"<html></html>"[..], &mut bytes, || false)
            .is_err()
    );
    fs::File::create(&asset.path)
        .unwrap()
        .set_len(MAX_IMAGE_BYTES + 1)
        .unwrap();
    assert_eq!(asset.open().unwrap_err().kind(), io::ErrorKind::InvalidData);
}

#[test]
fn image_mime_agrees_with_signature_and_length() {
    let f = Fixture::new();
    for (ext, mime, bytes) in [
        ("webp", "image/webp", WEBP_HEADER),
        ("PNG", "image/png", &b"\x89PNG\r\n\x1a\n"[..]),
        ("jpg", "image/jpeg", &[0xff, 0xd8, 0xff][..]),
    ] {
        let mut settings = f.settings();
        settings["target_url"] = json!(format!("https://example.test/test.{ext}"));
        let asset = f.configure(settings).unwrap();
        assert_eq!(asset.mime, mime);
        fs::write(&asset.path, bytes).unwrap();
        let (file, len) = asset.open().unwrap();
        let mut buf = vec![0; len];
        asset.read_into(file, &mut buf, || false).unwrap();
        assert_eq!(buf, bytes);
    }
}

#[test]
fn subresource_requires_same_origin_evidence() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    assert!(asset.same_origin_request(Some("same-origin"), Some(PAGE), None));
    assert!(asset.same_origin_request(None, Some(PAGE), None));
    assert!(!asset.same_origin_request(None, None, None));
    assert!(!asset.same_origin_request(Some("same-site"), Some(PAGE), None));
    assert!(!asset.same_origin_request(Some("same-origin"), Some("https://other.test/"), None));
    assert!(!asset.same_origin_request(None, Some(PAGE), Some("null")));
}

#[test]
fn cancelled_read_stops_between_chunks() {
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    let mut buffer = vec![0; 512 * 1024];
    let chunks = std::cell::Cell::new(0);
    let result = asset.read_into(io::repeat(0xff), &mut buffer, || {
        chunks.set(chunks.get() + 1);
        chunks.get() > 1
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(buffer[0], 0xff);
    assert_eq!(buffer.last(), Some(&0));
}

#[cfg(all(windows, debug_assertions, feature = "poc-interception"))]
#[test]
fn com_stream_contains_exact_bytes_and_no_allocation_padding() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let f = Fixture::new();
    let asset = f.configure(f.settings()).unwrap();
    let mut image = WEBP_HEADER.to_vec();
    image.push(42);
    fs::write(&asset.path, &image).unwrap();
    let body = std::thread::spawn(move || super::body::Body::read(&asset, || false))
        .join()
        .unwrap()
        .unwrap();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let stream = body.into_stream().unwrap();
        let mut bytes = [0; 32];
        let mut read = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut read),
            )
            .ok()
            .unwrap();
        assert_eq!(&bytes[..read as usize], image.as_slice());
        drop(stream);
        CoUninitialize();
    }
}
