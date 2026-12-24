use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct SingleInstanceGuard {
    sock_path: PathBuf,
    _shutdown: Arc<AtomicBool>,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self._shutdown.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_file(&self.sock_path);
    }
}

pub fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("superior-island.sock")
}

/// Acquires single-instance Unix socket, or signals the existing instance with `"SHOW"` and returns `None`.
pub fn acquire_or_signal_existing(
    on_reveal: impl Fn() + Send + 'static,
) -> Option<SingleInstanceGuard> {
    let sock = socket_path();
    if let Ok(mut stream) = UnixStream::connect(&sock) {
        let _ = stream.write_all(b"SHOW");
        return None;
    }
    let _ = std::fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(_) => return None,
    };
    let _ = listener.set_nonblocking(true);
    let shutdown = Arc::new(AtomicBool::new(false));
    let worker_shutdown = Arc::clone(&shutdown);

    std::thread::Builder::new()
        .name("superior-linux-ipc".to_owned())
        .spawn(move || {
            while !worker_shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut buf = [0u8; 32];
                        if let Ok(n) = stream.read(&mut buf)
                            && std::str::from_utf8(&buf[..n]).is_ok_and(|s| s.contains("SHOW"))
                        {
                            on_reveal();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
        })
        .ok();

    Some(SingleInstanceGuard {
        sock_path: sock,
        _shutdown: shutdown,
    })
}
