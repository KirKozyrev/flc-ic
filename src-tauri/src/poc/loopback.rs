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
const NEGATIVE_FRAME: &[u8] = br#"<!doctype html><script>
(async () => {
    const url = new URL('/map.png', location.href);
    url.hostname = '127.0.0.1';
    const kind = location.search.slice(1);
    async function check(url, kind) {
        if (kind === 'cors') {
            try { await fetch(url, {mode:'cors', cache:'no-store'}); }
            catch (e) { return e.name === 'TypeError'; }
            return false;
        }
        const r = await fetch(url, {mode:'no-cors', cache:'no-store'});
        return r.type === 'opaque' && r.status === 0 && (await r.blob()).size === 0;
    }
    if (kind.startsWith('worker-')) {
        const script = URL.createObjectURL(new Blob([check.toString(),
            ';onmessage=async e=>postMessage(await check(...e.data))'], {type:'text/javascript'}));
        const worker = new Worker(script);
        const ok = await new Promise((resolve,reject) => {
            worker.onmessage = e => resolve(e.data); worker.onerror = reject;
            worker.postMessage([url.href,kind.slice(7)]);
        });
        worker.terminate(); URL.revokeObjectURL(script); return ok;
    }
    if (kind !== 'canvas') return check(url,kind);
    const img = new Image(); img.src = url; await img.decode();
    if (img.naturalWidth !== 32) return false;
    const ctx = document.createElement('canvas').getContext('2d'); ctx.drawImage(img,0,0);
    try { ctx.getImageData(0,0,1,1); } catch(e) { return e.name === 'SecurityError'; }
    return false;
})().then(ok=>parent.postMessage(ok,'*'),()=>parent.postMessage(false,'*'));
</script>"#;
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
    if (location.search === '?regression') {
    const other = new URL(location.href); other.hostname = 'localhost';
    for (const [name, kinds] of [['foreign',['cors','opaque','canvas']],['sandbox',['cors','opaque','canvas']],['worker',['worker-cors','worker-opaque']]]) {
        for (const kind of kinds) {
            const frame = document.createElement('iframe');
            if (name === 'sandbox') frame.sandbox = 'allow-scripts';
            await fetch('/case-start');
            const ok = await new Promise(resolve => {
                function receive(e) {
                    if(e.source !== frame.contentWindow) return;
                    window.removeEventListener('message',receive);
                    resolve(e.origin === (name === 'sandbox' ? 'null' : other.origin) && e.data === true);
                }
                window.addEventListener('message', receive);
                frame.src = other.origin+'/negative?'+kind; document.documentElement.append(frame);
            });
            frame.remove();
            if (!ok) { await fetch('/case-fail/'+name+'/'+kind); return; }
            await fetch('/case-end/'+name+'/'+kind);
        }
    }
    await fetch('/regression-done/'+hit); return;
    }
    const workerUrl = URL.createObjectURL(new Blob([
        width.toString(),
        'self.onmessage = async ({data}) => { try { postMessage(await width(data)); } catch { postMessage(0); } };'
    ], {type: 'text/javascript'}));
    const worker = new Worker(workerUrl);
    const workerWidth = await new Promise((resolve, reject) => {
        worker.onmessage = event => resolve(event.data);
        worker.onerror = reject;
        worker.postMessage(new URL('/map.png', location.href).href);
    });
    worker.terminate();
    URL.revokeObjectURL(workerUrl);
    const sharedUrl = URL.createObjectURL(new Blob([width.toString(),
        'self.onconnect = ({ports:[port]}) => { port.onmessage = async ({data}) => port.postMessage(await width(data)); };'
    ], {type: 'text/javascript'}));
    const shared = new SharedWorker(sharedUrl);
    const sharedWidth = await new Promise(resolve => {
        shared.port.onmessage = event => resolve(event.data);
        shared.port.postMessage(new URL('/map.png', location.href).href);
    });
    shared.port.close();
    URL.revokeObjectURL(sharedUrl);
    await navigator.serviceWorker.register('/sw.js');
    const registration = await navigator.serviceWorker.ready;
    const channel = new MessageChannel();
    const serviceWidth = await new Promise(resolve => {
        channel.port1.onmessage = event => resolve(event.data);
        registration.active.postMessage('load', [channel.port2]);
    });
    await registration.unregister();
    const frame = document.createElement('iframe');
    frame.sandbox = 'allow-scripts';
    const frameWidth = await new Promise(resolve => {
        window.addEventListener('message', event => {
            if (event.source === frame.contentWindow) resolve(event.data);
        }, {once: true});
        frame.srcdoc = '<img src="/map.png" onload="parent.postMessage(this.naturalWidth,\'*\')" onerror="parent.postMessage(0,\'*\')">';
        document.documentElement.append(frame);
    });
    frame.remove();
    const range = await fetch('/map.png', {headers: {Range: 'bytes=0-'}});
    const rangeWidth = (await createImageBitmap(await range.blob())).width;
    const query = await width('/map.png?v=1');
    await fetch('/remove-local');
    const missing = await width('/map.png');
    await fetch('/done/' + [hit, workerWidth, sharedWidth, serviceWidth, frameWidth, rangeWidth, query, missing].join('-'));
})().catch(() => fetch('/failed'));
</script>"#;

// Count only PNG response bodies written to a real TCP connection. No forwarding.
fn serve(listener: TcpListener, file: &Path, cache_enabled: bool) -> Result<[usize; 3], String> {
    let mut bytes = [0; 3]; // exact URL while present, query URL, exact URL after removal
    let mut removed = false;
    let mut case_bytes = None;
    let mut completed = 0;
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
            "/scene" | "/scene?regression" => ("text/html", PAGE),
            p if p.starts_with("/negative?") => ("text/html", NEGATIVE_FRAME),
            "/case-start" => {
                case_bytes = Some(0usize);
                ("text/plain", &b"ok"[..])
            }
            p if p.starts_with("/case-end/") => {
                let count = case_bytes.take().ok_or("missing case start")?;
                if count < SERVER.len() {
                    return Err(format!("Missing network body for {p}"));
                }
                completed += 1;
                println!("PASS {p} network body bytes={count}");
                ("text/plain", &b"ok"[..])
            }
            p if p.starts_with("/case-fail/") => {
                return Err(format!("Browser invariant failed for {p}"));
            }
            "/sw.js" => (
                "text/javascript",
                &br#"self.onmessage = e => e.waitUntil((async () => {
                const r = await fetch('/map.png', {cache:'no-store'});
                e.ports[0].postMessage((await createImageBitmap(await r.blob())).width);
            })());"#[..],
            ),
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
            if let Some(count) = case_bytes.as_mut() {
                *count += body.len();
            } else {
                bytes[i] += body.len();
            }
        }
        if let Some(width) = path.strip_prefix("/regression-done/") {
            if completed != 8 || width != if cache_enabled { "64" } else { "32" } {
                return Err(format!(
                    "Incomplete regression: {completed} scenarios, width {width}"
                ));
            }
            return Ok(bytes);
        }
        if let Some(widths) = path.strip_prefix("/done/") {
            // Current contract: without positive initiator evidence, the worker falls back.
            let expected = if cache_enabled {
                "64-32-32-32-32-32-32-32"
            } else {
                "32-32-32-32-32-32-32-32"
            };
            if widths != expected {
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
    let cache_enabled = std::env::var("FLC_TEST_NETWORK_CONTROL").as_deref() != Ok("1");
    let regression = std::env::var_os("FLC_TEST_NETWORK_CONTROL").is_some();
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("local.png");
    fs::write(&local, LOCAL).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let route = if regression {
        "scene?regression"
    } else {
        "scene"
    };
    let page = Url::parse(&format!("{base}/{route}")).unwrap();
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
                let outcome = serve(listener, &local, cache_enabled);
                let _ = observed.send(outcome);
                control.exit(0);
            });
            let app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                assert!(configure(&app, &page, true).await.is_none());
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
                if cache_enabled {
                    register_before_navigation(&window, asset).await;
                }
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
    if regression {
        assert_eq!(counts, [if cache_enabled { 0 } else { SERVER.len() }, 0, 0]);
        return;
    }
    let present = if cache_enabled { 5 } else { 6 };
    assert_eq!(counts, [present * SERVER.len(), SERVER.len(), SERVER.len()]);
    if !cache_enabled {
        return;
    }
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
    assert_eq!(
        events
            .iter()
            .filter(|e| e["event"] == "LOCAL_ASSET_SERVED")
            .count(),
        1
    );
    assert_eq!(served["details"]["bytes"], LOCAL.len());
    assert_eq!(served["request"], lookup("LOCAL_ASSET_HIT")["request"]);
    assert_eq!(
        lookup("LOCAL_ASSET_MISS")["request"],
        events
            .iter()
            .find(|e| e["details"]["reason"] == "missing")
            .unwrap()["request"]
    );
    println!(
        "WebView2 {}; local response {}",
        lookup("INTERCEPTOR_REGISTERED")["details"]["webview2_version"],
        served["details"]
    );
    println!("Server image body bytes [present, query, miss]: {counts:?}");
    let worker = events
        .iter()
        .find(|e| e["details"]["reason"] == "unverified_initiator")
        .unwrap();
    println!("Worker fallback: {}", worker["details"]);
}
