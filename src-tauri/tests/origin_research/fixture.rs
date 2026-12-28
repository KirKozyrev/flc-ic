use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

pub(super) const PNG: &[u8] = include_bytes!("../../icons/32x32.png");
pub(super) fn foundry_snapshot() -> Option<Vec<u8>> {
    let path = std::env::var_os("FLC_RESEARCH_FOUNDRY_PNG")?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .unwrap()
        .take(7182)
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes.len(), 7181);
    Some(bytes)
}
pub(super) const FOUNDRY_HEADERS: &str = "Accept-Ranges: bytes\r\nCache-Control: no-cache\r\nContent-Length: 7181\r\nContent-Type: image/png\r\nETag: W/\"1c0d-1a2bbf9401d\"\r\nLast-Modified: Mon, 28 Dec 2026 09:26:43 GMT\r\n";
pub(super) fn png_headers() -> String {
    format!(
        "Content-Type: image/png\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nCross-Origin-Resource-Policy: cross-origin\r\n",
        PNG.len()
    )
}

pub(super) struct Fixture {
    pub base: String,
    pub finished: mpsc::Receiver<bool>,
    stop: Arc<AtomicBool>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Fixture {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let foreign = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let page = include_str!("page.html").replace("__FOREIGN__", &foreign);
        let (done, finished) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        let origin = base.clone();
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let mut connections = Vec::new();
            while !running.load(Ordering::Relaxed) && connections.len() < 128 {
                if let Ok((socket, _)) = listener.accept() {
                    let (origin, page, seen, done) =
                        (origin.clone(), page.clone(), seen.clone(), done.clone());
                    connections.push(std::thread::spawn(move || {
                        let _ = respond(socket, &origin, &page, &seen, &done);
                    }));
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            for connection in connections {
                let _ = connection.join();
            }
        });
        Self {
            base,
            finished,
            stop,
        }
    }
}

fn respond(
    mut socket: TcpStream,
    origin: &str,
    page: &str,
    seen: &Mutex<Vec<String>>,
    done: &mpsc::Sender<bool>,
) -> std::io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new(&socket).take(4096).read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("");
    if path == "/maps/server-test.png" {
        let bytes = foundry_snapshot().expect("Foundry snapshot required");
        if std::env::var("FLC_RESEARCH_PUBLIC_PNG").as_deref() == Ok("native") {
            let _ = done.send(false);
        }
        write!(
            socket,
            "HTTP/1.1 200 OK\r\n{FOUNDRY_HEADERS}Connection: close\r\n\r\n"
        )?;
        socket.write_all(&bytes)?;
        println!("Foundry server bytes={}", bytes.len());
        return Ok(());
    }
    if path == "/public.png" {
        if std::env::var("FLC_RESEARCH_PUBLIC_PNG").as_deref() == Ok("native") {
            eprintln!("Unexpected network fallback for the public image");
            let _ = done.send(false);
        }
        write!(
            socket,
            "HTTP/1.1 200 OK\r\n{}Connection: close\r\n\r\n",
            png_headers()
        )?;
        socket.write_all(PNG)?;
        println!("PNG server bytes={}", PNG.len());
        return Ok(());
    }
    if let Some(fields) = path.strip_prefix("/measurement?") {
        if fields.len() < 512
            && fields
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"&=_".contains(&c))
        {
            println!("PNG {fields}");
        }
    }
    let frame;
    let mut status = "200 OK";
    let mut headers = "";
    let (mime, body) = match path {
        "/" => ("text/html", page),
        p if p.starts_with("/foundry-page") => (
            "text/html",
            "<!doctype html><body><script src='/foundry.js'></script>",
        ),
        "/foundry.js" => {
            frame = include_str!("foundry.js")
                .replace("__BASE__", origin)
                .replace(
                    "__NETWORK__",
                    if std::env::var("FLC_RESEARCH_PUBLIC_PNG").as_deref() == Ok("network") {
                        "true"
                    } else {
                        "false"
                    },
                );
            ("text/javascript", frame.as_str())
        }
        p if p.starts_with("/public-page") => (
            "text/html",
            "<!doctype html><body><script src='/public_image.js'></script>",
        ),
        "/public_image.js" => {
            frame = include_str!("public_image.js")
                .replace("__BASE__", origin)
                .replace("__FOREIGN__", &origin.replace("127.0.0.1", "localhost"));
            ("text/javascript", frame.as_str())
        }
        "/policy" => {
            frame = include_str!("policy.html").replace("__BASE__", origin);
            ("text/html", frame.as_str())
        }
        "/policy/plain" | "/policy/public" | "/policy/corp" => {
            headers = match path {
                "/policy/public" => "Access-Control-Allow-Origin: *\r\n",
                "/policy/corp" => "Cross-Origin-Resource-Policy: same-origin\r\n",
                _ => "",
            };
            ("text/plain", "public")
        }
        "/frame?foreign" | "/frame?sandbox" => {
            let probe = path.split_once('?').unwrap().1;
            frame = format!(
                "<script>fetch('{origin}/probe/{probe}',{{mode:'no-cors',cache:'no-store'}}).then(r=>parent.postMessage(r.type,'*'))</script>"
            );
            ("text/html", frame.as_str())
        }
        "/worker.js" => (
            "text/javascript",
            "onmessage=async({data})=>postMessage(await (await fetch(data,{cache:'no-store'})).text())",
        ),
        "/shared.js" => (
            "text/javascript",
            "onconnect=({ports:[p]})=>{p.onmessage=async()=>p.postMessage(await(await fetch('/probe/shared')).text())}",
        ),
        "/sw.js" => (
            "text/javascript",
            "onmessage=e=>e.waitUntil(fetch('/probe/service').then(r=>r.text()).then(s=>e.ports[0].postMessage(s)))",
        ),
        "/next" => ("text/html", "<script>fetch('/done')</script>"),
        "/probe/redirect" => {
            status = "302 Found";
            headers = "Location: /probe/final\r\n";
            ("text/plain", "")
        }
        "/probe/kill" | "/probe/navigation" => {
            seen.lock().unwrap().push(path[7..].to_string());
            std::thread::sleep(Duration::from_millis(800));
            ("text/plain", "net")
        }
        "/probe/pair" | "/probe/mixed" | "/probe/foreign" => {
            // Hold the first response until both callers have reached the server.
            seen.lock().unwrap().push(path.to_string());
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            while seen
                .lock()
                .unwrap()
                .iter()
                .filter(|s| s.as_str() == path)
                .count()
                < 2
            {
                if std::time::Instant::now() >= deadline {
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            ("text/plain", "net")
        }
        p if p.starts_with("/seen/") => {
            let found = seen.lock().unwrap().iter().any(|name| name == &p[6..]);
            ("text/plain", if found { "yes" } else { "no" })
        }
        _ => ("text/plain", "net"),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\n{headers}Content-Type: {mime}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    if matches!(path, "/done" | "/failed") {
        let _ = done.send(path == "/done");
    }
    Ok(())
}
