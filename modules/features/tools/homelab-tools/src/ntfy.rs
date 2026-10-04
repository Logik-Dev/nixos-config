pub mod config;
pub mod drain;
pub mod publish;
pub mod spool;

use std::collections::HashMap;

pub fn drain_from_env() -> Result<(), String> {
    let env: HashMap<String, String> = std::env::vars().collect();
    let cfg = config::Settings::from_env(&env);
    drain::run(&cfg, &mut std::io::stderr()).map(|_| ())
}

/// Minimal HTTP stub for unit tests: binds a loopback port, answers with a
/// scripted sequence of statuses, records what it received. No dependency,
/// same spirit as `tests/common/mod.rs` (which integration tests use).
#[cfg(test)]
pub mod tests_support {
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    #[derive(Debug, Clone)]
    pub struct Recorded {
        pub target: String,
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
    }

    pub struct Stub {
        url: String,
        requests: Arc<Mutex<Vec<Recorded>>>,
        shutdown: Arc<AtomicBool>,
    }

    impl Stub {
        pub fn start_sequence(statuses: Vec<u16>) -> Stub {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let shutdown = Arc::new(AtomicBool::new(false));
            let statuses = Arc::new(Mutex::new(VecDeque::from(statuses)));
            {
                let requests = requests.clone();
                let shutdown = shutdown.clone();
                thread::spawn(move || {
                    while !shutdown.load(Ordering::SeqCst) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let status = statuses.lock().unwrap().pop_front().unwrap_or(200);
                                let _ = handle(stream, status, &requests);
                            }
                            Err(ref err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(2));
                            }
                            Err(_) => break,
                        }
                    }
                });
            }
            Stub {
                url,
                requests,
                shutdown,
            }
        }

        pub fn start_ok() -> Stub {
            Stub::start_sequence(Vec::new())
        }

        pub fn url(&self) -> String {
            self.url.clone()
        }

        pub fn requests(&self) -> Vec<Recorded> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for Stub {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::SeqCst);
        }
    }

    fn handle(
        mut stream: TcpStream,
        status: u16,
        requests: &Arc<Mutex<Vec<Recorded>>>,
    ) -> std::io::Result<()> {
        // Darwin: an accepted socket inherits O_NONBLOCK from the listener
        // (unlike Linux), so without this a read races the client and fails
        // with WouldBlock under parallel tests.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                return Ok(());
            }
            buffer.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
        let mut lines = header_text.split("\r\n");
        let target = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("")
            .to_string();
        let mut headers = Vec::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
            }
        }
        let content_length: usize = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .and_then(|(_, value)| value.parse().ok())
            .unwrap_or(0);
        let mut body = buffer[header_end..].to_vec();
        while body.len() < content_length {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(content_length);
        requests.lock().unwrap().push(Recorded {
            target,
            headers,
            body,
        });

        let text = if status == 200 { "OK" } else { "Error" };
        let body = format!("stub {status}");
        let out = format!(
            "HTTP/1.1 {status} {text}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(out.as_bytes())?;
        stream.flush()
    }
}
