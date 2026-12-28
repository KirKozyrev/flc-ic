//! Desktop smoke test. Run explicitly on Windows with WebView2 installed.
use super::{configure, register_before_navigation};
use serde_json::json;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tauri::utils::config::AppDirectoriesOverride;
use tauri::{Manager, Url, WebviewUrl, WebviewWindowBuilder};

const SERVER: &[u8] = include_bytes!("../../icons/32x32.png");
const LOCAL: &[u8] = include_bytes!("../../icons/64x64.png");
const PAGE: &[u8] = br#"<!doctype html><script>
async function width(path) {
    const r = await fetch(path, {cache: 'no-store'});
    const blob = await r.blob();
    if (r.status !== 200 || blob.type !== 'image/png' ||
        Number(r.headers.get('Content-Length')) !== blob.size) throw Error();
    return (await createImageBitmap(blob)).width;
}
(async () => {
    const hit = await width('/map.png');
    const query = await width('/map.png?v=1');
    await fetch('/remove-local');
    const missing = await width('/map.png');
    await fetch('/done/' + [hit, query, missing].join('-'));
})().catch(() => fetch('/failed'));
</script>"#;

// Count only PNG response bodies written to a real TCP connection. No forwarding.
fn serve(listener: TcpListener, file: &Path) -> Result<[usize; 3], String> {
    let mut bytes = [0; 3]; // exact URL while present, query URL, exact URL after removal
    let mut removed = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        let (mut client, _) = match listener.accept() {
            Ok(client) => client,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        client
            .set_read_timeout(Some(Duration::from_millis(500)))
            .map_err(|e| e.to_string())?;
        let mut line = String::new();
        if BufReader::new(&client)
            .take(4096)
            .read_line(&mut line)
            .is_err()
        {
            continue; // Chromium may preconnect.
        }
        let path = line.split_ascii_whitespace().nth(1).unwrap_or_default();
        let mut counter = None;
        let (mime, body) = match path {
            "/scene" => ("text/html", PAGE),
            "/map.png" | "/map.png?v=1" => {
                counter = Some(if path.contains('?') {
                    1
                } else if removed {
                    2
                } else {
                    0
                });
                ("image/png", SERVER)
            }
            "/remove-local" => {
                fs::remove_file(file).map_err(|e| e.to_string())?;
                removed = true;
                ("text/plain", &b"ok"[..])
            }
            "/failed" => return Err("WebView2 could not fetch or decode the response".into()),
            _ => ("text/plain", &b""[..]),
        };
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        );
        client
            .write_all(headers.as_bytes())
            .and_then(|_| client.write_all(body))
            .map_err(|e| e.to_string())?;
        if let Some(i) = counter {
            bytes[i] += body.len();
        }
        if let Some(widths) = path.strip_prefix("/done/") {
            if widths != "64-32-32" {
                return Err(format!(
                    "Observed decoded widths {widths}, body bytes {bytes:?}"
                ));
            }
            return Ok(bytes);
        }
    }
    Err(format!("Timed out; body bytes {bytes:?}"))
}

#[test]
#[ignore = "requires an interactive Windows desktop and the WebView2 Runtime"]
fn actual_webview2_hit_query_and_missing() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("local.png");
    fs::write(&local, LOCAL).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let page = Url::parse(&format!("{base}/scene")).unwrap();
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    context.config_mut().identifier = "com.kirkozyrev.flc-ic.baseline".into();
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Root(root.path().into()));
    let profile = root.path().to_owned();
    let (observed, result) = mpsc::channel();
    let (log_path, log_location) = mpsc::channel();
    let app = tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .any_thread()
        .setup(move |app| {
            let data = app.path().app_local_data_dir()?;
            assert!(data.starts_with(&profile));
            let dir = data.join("poc");
            log_path.send(dir.join("events.jsonl"))?;
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join("interception.json"),
                serde_json::to_vec(&json!({
                    "enabled": true, "target_url": format!("{base}/map.png"), "local_file": local
                }))?,
            )?;
            let control = app.handle().clone();
            std::thread::spawn(move || {
                let outcome = serve(listener, &local);
                let _ = observed.send(outcome);
                control.exit(0);
            });
            let app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let asset = configure(&app, &page, false).await.expect("test config");
                let window = WebviewWindowBuilder::new(
                    &app,
                    "poc-smoke",
                    WebviewUrl::External("about:blank".parse().unwrap()),
                )
                .visible(false)
                .focused(false)
                .data_directory(profile.join("webview"))
                .build()
                .unwrap();
                register_before_navigation(&window, asset).await;
                window.navigate(page).unwrap();
            });
            Ok(())
        })
        .build(context)
        .unwrap();
    app.run_return(|_, _| {});
    let counts = result
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert_eq!(counts, [0, SERVER.len(), SERVER.len()]);
    // The writer is asynchronous. Wait for the last operation before reading the evidence.
    let log = log_location.recv().unwrap();
    let start = Instant::now();
    let events = loop {
        let text = fs::read_to_string(&log).unwrap();
        let events: Vec<serde_json::Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        if events
            .iter()
            .any(|e| e["event"] == "NETWORK_FALLBACK" && e["details"]["reason"] == "missing")
        {
            break events;
        }
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "Missing diagnostic evidence"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let lookup = |name| events.iter().find(|e| e["event"] == name).unwrap();
    let served = lookup("LOCAL_ASSET_SERVED");
    assert_eq!(served["details"]["bytes"], LOCAL.len());
    assert_eq!(served["request"], lookup("LOCAL_ASSET_HIT")["request"]);
    assert_eq!(
        lookup("LOCAL_ASSET_MISS")["request"],
        lookup("NETWORK_FALLBACK")["request"]
    );
    println!(
        "WebView2 {}; local response {}",
        lookup("INTERCEPTOR_REGISTERED")["details"]["webview2_version"],
        served["details"]
    );
    println!(
        "Server image body bytes [hit, query, miss]: {counts:?}; decoded widths: [64, 32, 32]"
    );
}
