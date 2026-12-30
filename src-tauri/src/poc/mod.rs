use serde::Deserialize;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tauri::Url;

#[cfg(all(windows, debug_assertions, feature = "poc-interception"))]
mod body;
#[cfg(all(windows, debug_assertions, feature = "poc-interception"))]
mod diagnostics;
#[cfg(all(windows, debug_assertions, feature = "poc-interception"))]
mod webview2;
#[cfg(all(windows, debug_assertions, feature = "poc-interception"))]
pub(super) use webview2::{configure, register_before_navigation};

const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CONFIG_BYTES: u64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
    target_url: String,
    local_file: PathBuf,
}

pub(super) struct Asset {
    target: Url,
    path: PathBuf,
    mime: &'static str,
}

fn load(path: &Path) -> Result<Asset, &'static str> {
    let file = File::open(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => "config_missing",
        _ => "config_unreadable",
    })?;
    let mut json = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut json)
        .map_err(|_| "config_unreadable")?;
    if json.len() as u64 > MAX_CONFIG_BYTES {
        return Err("config_too_large");
    }
    let settings: Settings = serde_json::from_slice(&json).map_err(|_| "invalid_config")?;
    if !settings.enabled {
        return Err("disabled");
    }
    let target = Url::parse(&settings.target_url).map_err(|_| "invalid_url")?;
    if !matches!(target.scheme(), "http" | "https")
        || target.host().is_none()
        || !target.username().is_empty()
        || target.password().is_some()
        || target.query().is_some()
        || target.fragment().is_some()
        || target.as_str() != settings.target_url
        || settings.target_url.contains('*')
    {
        return Err("invalid_url");
    }
    let suffix = target.path().rsplit('.').next().unwrap_or_default();
    let mime = match suffix.to_ascii_lowercase().as_str() {
        "webp" => "image/webp",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        _ => return Err("unsupported_type"),
    };
    if !settings.local_file.is_absolute() {
        return Err("invalid_path");
    }
    // Exclude UNC shares and device namespaces from this local disk experiment.
    #[cfg(windows)]
    if !matches!(
        settings.local_file.components().next(),
        Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_))
    ) {
        return Err("invalid_path");
    }
    Ok(Asset {
        target,
        path: settings.local_file,
        mime,
    })
}

impl Asset {
    fn same_origin(&self, source: &str) -> bool {
        Url::parse(source).is_ok_and(|url| url.origin() == self.target.origin())
    }

    fn matches(&self, method: &str, uri: &str, document: &str) -> bool {
        method == "GET" && uri == self.target.as_str() && self.same_origin(document)
    }

    fn same_origin_request(
        &self,
        site: Option<&str>,
        referer: Option<&str>,
        origin: Option<&str>,
    ) -> bool {
        (site.is_some() || referer.is_some())
            && site.is_none_or(|s| s == "same-origin")
            && referer.is_none_or(|s| self.same_origin(s))
            && origin.is_none_or(|s| self.same_origin(s))
    }

    fn open(&self) -> io::Result<(File, usize)> {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ: keep the snapshot stable during the read.
        }
        let file = options.open(&self.path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || !(1..=MAX_IMAGE_BYTES).contains(&meta.len()) {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok((file, meta.len() as usize))
    }

    fn read_into(
        &self,
        mut reader: impl Read,
        buffer: &mut [u8],
        cancelled: impl Fn() -> bool,
    ) -> io::Result<()> {
        for chunk in buffer.chunks_mut(256 * 1024) {
            if cancelled() {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            reader.read_exact(chunk)?;
        }
        let valid = match self.mime {
            "image/webp" => buffer.starts_with(b"RIFF") && buffer.get(8..12) == Some(b"WEBP"),
            "image/png" => buffer.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => buffer.starts_with(&[0xff, 0xd8, 0xff]),
            _ => false,
        };
        if !valid || reader.read(&mut [0])? != 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, windows, debug_assertions, feature = "poc-interception"))]
mod loopback;
