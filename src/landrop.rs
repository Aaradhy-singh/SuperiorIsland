//! Session-scoped local Wi-Fi HTTP file share and upload server (zero internet, zero background daemon).

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const MAX_UPLOAD_BYTES: usize = 32 * 1024 * 1024;
static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LanDropSnapshot {
    pub active: bool,
    pub url: String,
    pub shared_count: usize,
    pub uploaded_count: usize,
    pub last_event: String,
}

struct SharedDropState {
    token: String,
    shared_files: Vec<PathBuf>,
    pending_uploads: Vec<PathBuf>,
    uploaded_count: usize,
    last_event: String,
}

pub struct LanDropServer {
    active: Arc<AtomicBool>,
    url: String,
    state: Arc<Mutex<SharedDropState>>,
    thread: Option<JoinHandle<()>>,
}

impl LanDropServer {
    pub fn start(
        files: Vec<PathBuf>,
        notify_hwnd: isize,
        notify_message: u32,
    ) -> Result<Self, String> {
        let listener =
            TcpListener::bind("0.0.0.0:0").map_err(|e| format!("LAN bind failed: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Port query failed: {e}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Socket setup failed: {e}"))?;

        let token = generate_session_token();
        let ip = local_ipv4_address();
        let url = format!("http://{ip}:{port}/?t={token}");
        let active = Arc::new(AtomicBool::new(true));
        let state = Arc::new(Mutex::new(SharedDropState {
            token,
            shared_files: files,
            pending_uploads: Vec::new(),
            uploaded_count: 0,
            last_event: "LAN Drop active".to_owned(),
        }));

        let worker_active = Arc::clone(&active);
        let worker_state = Arc::clone(&state);
        let thread = thread::Builder::new()
            .name("superior-landrop".to_owned())
            .spawn(move || {
                while worker_active.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let s = Arc::clone(&worker_state);
                            handle_connection(stream, &s, notify_hwnd, notify_message);
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(45));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Thread spawn failed: {e}"))?;

        Ok(Self {
            active,
            url,
            state,
            thread: Some(thread),
        })
    }

    pub fn update_shared_files(&self, files: Vec<PathBuf>) {
        if let Ok(mut guard) = self.state.lock() {
            guard.shared_files = files;
        }
    }

    pub fn take_uploaded_paths(&self) -> Vec<PathBuf> {
        self.state
            .lock()
            .map(|mut g| std::mem::take(&mut g.pending_uploads))
            .unwrap_or_default()
    }

    pub fn snapshot(&self) -> LanDropSnapshot {
        let guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        LanDropSnapshot {
            active: self.active.load(Ordering::SeqCst),
            url: self.url.clone(),
            shared_count: guard.shared_files.len(),
            uploaded_count: guard.uploaded_count,
            last_event: guard.last_event.clone(),
        }
    }

    pub fn stop(mut self) {
        self.active.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LanDropServer {
    fn drop(&mut self) {
        self.active.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn generate_session_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TOKEN_COUNTER.fetch_add(1, Ordering::SeqCst) as u128;
    let mixed =
        nanos ^ (seq.wrapping_mul(0x9E37_79B9_7F4A_7C15)) ^ ((std::process::id() as u128) << 16);
    format!("{:016x}", (mixed as u64) ^ ((mixed >> 64) as u64))
}

pub fn local_ipv4_address() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && sock.connect("10.255.255.254:1").is_ok()
        && let Ok(addr) = sock.local_addr()
        && !addr.ip().is_loopback()
    {
        return addr.ip().to_string();
    }
    "127.0.0.1".to_owned()
}

pub fn verify_token_in_query(query: &str, expected: &str) -> bool {
    let mut provided = "";
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == "t"
        {
            provided = v;
            break;
        }
    }
    provided.len() == expected.len()
        && !expected.is_empty()
        && provided
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

pub fn sanitize_upload_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let cleaned: String = base
        .chars()
        .filter(|&c| {
            c >= ' '
                && !matches!(
                    c,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'
                )
        })
        .take(96)
        .collect();
    let trimmed = cleaned.trim_matches('.').trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "drop-file.bin".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn drop_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Downloads")
        .join("SuperiorIsland Drop")
}

fn handle_connection(
    mut stream: TcpStream,
    state: &Arc<Mutex<SharedDropState>>,
    notify_hwnd: isize,
    notify_msg: u32,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");

    let mut content_length = 0usize;
    let mut content_type = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            return;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("content-type") {
                content_type = v.trim().to_owned();
            }
        }
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (token, shared_files) = {
        let guard = state.lock().unwrap_or_else(|p| p.into_inner());
        (guard.token.clone(), guard.shared_files.clone())
    };
    if !verify_token_in_query(query, &token) {
        send_http_response(
            &mut stream,
            "403 Forbidden",
            "text/plain",
            b"Invalid or missing token",
        );
        return;
    }

    if method == "GET" && path == "/" {
        let html = build_index_html(&token, &shared_files);
        send_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
        );
        return;
    }

    if method == "GET"
        && let Some(idx_str) = path.strip_prefix("/dl/")
        && let Ok(idx) = idx_str.parse::<usize>()
        && let Some(file_path) = shared_files.get(idx)
    {
        serve_file(&mut stream, file_path);
        return;
    }

    if method == "POST" && path == "/upload" {
        if content_length == 0 || content_length > MAX_UPLOAD_BYTES {
            send_http_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                b"File exceeds 32 MiB cap",
            );
            return;
        }
        let boundary = extract_boundary(&content_type).unwrap_or_default();
        let mut body = vec![0u8; content_length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        if let Some((raw_name, bytes)) = parse_multipart_file(&body, &boundary) {
            match save_uploaded_file(&raw_name, bytes) {
                Ok(saved) => {
                    if let Ok(mut guard) = state.lock() {
                        guard.uploaded_count += 1;
                        guard.last_event = format!(
                            "Received {}",
                            saved.file_name().and_then(|n| n.to_str()).unwrap_or("file")
                        );
                        guard.pending_uploads.push(saved);
                    }
                    if notify_hwnd != 0 && notify_msg != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut _),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                    let redirect_html = format!(
                        "<!doctype html><meta http-equiv='refresh' content='0;url=/?t={token}'><body style='background:#0d0e12;color:#eee;font-family:sans-serif;padding:24px'>Uploaded! Returning...</body>"
                    );
                    send_http_response(
                        &mut stream,
                        "200 OK",
                        "text/html; charset=utf-8",
                        redirect_html.as_bytes(),
                    );
                    return;
                }
                Err(err) => {
                    send_http_response(
                        &mut stream,
                        "500 Internal Server Error",
                        "text/plain",
                        err.as_bytes(),
                    );
                    return;
                }
            }
        }
        send_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain",
            b"Malformed upload",
        );
        return;
    }

    send_http_response(&mut stream, "404 Not Found", "text/plain", b"Not found");
}

fn send_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
}

fn serve_file(stream: &mut TcpStream, path: &Path) {
    let Ok(mut file) = File::open(path) else {
        send_http_response(stream, "404 Not Found", "text/plain", b"File unavailable");
        return;
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let name = sanitize_upload_filename(
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download.bin"),
    );
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }
    let _ = std::io::copy(&mut file, stream);
}

fn extract_boundary(content_type: &str) -> Option<String> {
    content_type.split(';').find_map(|part| {
        let p = part.trim();
        p.strip_prefix("boundary=")
            .map(|b| b.trim_matches('"').to_owned())
    })
}

pub fn parse_multipart_file<'a>(body: &'a [u8], boundary: &str) -> Option<(String, &'a [u8])> {
    if boundary.is_empty() {
        return None;
    }
    let marker = format!("--{boundary}").into_bytes();
    let header_end = body.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header_text = String::from_utf8_lossy(&body[..header_end]);
    let fname = header_text
        .split("filename=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("drop-file.bin")
        .to_owned();
    let data_start = header_end + 4;
    let tail = &body[data_start..];
    let rel_end = tail
        .windows(marker.len())
        .position(|w| w == marker.as_slice())?;
    let mut data_end = data_start + rel_end;
    if data_end >= 2 && &body[data_end - 2..data_end] == b"\r\n" {
        data_end -= 2;
    }
    if data_end < data_start {
        return None;
    }
    Some((fname, &body[data_start..data_end]))
}

fn save_uploaded_file(raw_name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = drop_directory();
    fs::create_dir_all(&dir).map_err(|e| format!("Drop folder error: {e}"))?;
    let clean = sanitize_upload_filename(raw_name);
    let mut target = dir.join(&clean);
    if target.exists() {
        let stem = Path::new(&clean)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let ext = Path::new(&clean)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        for idx in 1..100 {
            let candidate = if ext.is_empty() {
                format!("{stem}-{idx}")
            } else {
                format!("{stem}-{idx}.{ext}")
            };
            let p = dir.join(candidate);
            if !p.exists() {
                target = p;
                break;
            }
        }
    }
    fs::write(&target, bytes).map_err(|e| format!("Write failed: {e}"))?;
    Ok(target)
}

fn build_index_html(token: &str, files: &[PathBuf]) -> String {
    let mut list = String::new();
    if files.is_empty() {
        list.push_str("<p style='color:#9ba1b2'>No files on the shelf right now.</p>");
    } else {
        for (i, path) in files.iter().enumerate() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("File")
                .replace('&', "&amp;")
                .replace('<', "&lt;");
            list.push_str(&format!(
                "<a href='/dl/{i}?t={token}' style='display:block;padding:12px 14px;margin:8px 0;background:#1b1f2a;color:#eef2ff;text-decoration:none;border-radius:10px;border:1px solid #2d3448'>{}</a>",
                name
            ));
        }
    }
    format!(
        "<!doctype html><html><meta name='viewport' content='width=device-width,initial-scale=1'><title>SuperiorIsland LAN Drop</title><body style='margin:0;background:#0d0e12;color:#f3f5fa;font-family:system-ui,sans-serif;padding:20px;max-width:480px'><h2 style='margin:0 0 8px'>SuperiorIsland LAN Drop</h2><p style='margin:0 0 16px;color:#9ba1b2;font-size:14px'>Local Wi-Fi session only (zero cloud).</p><h3 style='font-size:15px'>From PC Shelf</h3>{list}<h3 style='font-size:15px;margin-top:22px'>Send File to PC</h3><form method='POST' action='/upload?t={token}' enctype='multipart/form-data'><input type='file' name='file' required style='display:block;margin:10px 0;color:#cbd5e1'><button type='submit' style='padding:10px 18px;border:none;border-radius:10px;background:#4cc9f0;color:#081018;font-weight:700'>Upload to Shelf</button></form></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::{
        LanDropServer, parse_multipart_file, sanitize_upload_filename, verify_token_in_query,
    };
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[test]
    fn filename_sanitizer_blocks_traversal_and_reserved_chars() {
        assert_eq!(
            sanitize_upload_filename(r"..\..\..\Windows\System32\evil:?.exe"),
            "evil.exe"
        );
        assert_eq!(sanitize_upload_filename("..."), "drop-file.bin");
        assert!(verify_token_in_query(
            "a=1&t=0123456789abcdef",
            "0123456789abcdef"
        ));
        assert!(!verify_token_in_query("t=wrong", "0123456789abcdef"));
    }

    #[test]
    fn multipart_parser_extracts_filename_and_payload() {
        let payload = b"--ABC\r\nContent-Disposition: form-data; name=\"file\"; filename=\"note.txt\"\r\nContent-Type: text/plain\r\n\r\nHello LAN\r\n--ABC--\r\n";
        let (name, bytes) = parse_multipart_file(payload, "ABC").unwrap();
        assert_eq!(name, "note.txt");
        assert_eq!(bytes, b"Hello LAN");
    }

    #[test]
    fn lan_drop_server_enforces_token_over_loopback() {
        let server = LanDropServer::start(Vec::new(), 0, 0).unwrap();
        let snap = server.snapshot();
        assert!(snap.active);
        let addr_part = snap
            .url
            .strip_prefix("http://")
            .unwrap()
            .split('/')
            .next()
            .unwrap();
        let port = addr_part.split(':').nth(1).unwrap();
        let token = snap.url.split("?t=").nth(1).unwrap();

        let mut bad = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        bad.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut bad_resp = String::new();
        let _ = bad.read_to_string(&mut bad_resp);
        assert!(bad_resp.starts_with("HTTP/1.1 403"));

        let mut good = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        good.write_all(format!("GET /?t={token} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .unwrap();
        let mut good_resp = String::new();
        let _ = good.read_to_string(&mut good_resp);
        assert!(good_resp.starts_with("HTTP/1.1 200 OK"));
        assert!(good_resp.contains("SuperiorIsland LAN Drop"));

        server.stop();
    }
}
