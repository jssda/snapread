use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct CapturedRequest {
    pub raw: String,
    pub headers: String,
    pub body: String,
    pub request_line: String,
}

pub struct MockServer {
    pub base_url: String,
    request: Arc<Mutex<Option<CapturedRequest>>>,
}

impl MockServer {
    pub fn start(status: &str, response_body: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let request = Arc::new(Mutex::new(None));
        let request_clone = request.clone();
        let status = status.to_string();
        let response_body = response_body.to_string();
        thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut buf = Vec::new();
            let mut temp = [0u8; 4096];
            let mut content_length = 0usize;
            let mut header_end = None;
            loop {
                match stream.read(&mut temp) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&temp[..n]);
                        if header_end.is_none() {
                            if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                                header_end = Some(pos + 4);
                                let headers_str = String::from_utf8_lossy(&buf[..pos]);
                                for line in headers_str.lines() {
                                    if let Some((key, value)) = line.split_once(':') {
                                        if key.eq_ignore_ascii_case("content-length") {
                                            content_length = value.trim().parse().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(end) = header_end {
                            if buf.len() >= end + content_length {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let raw = String::from_utf8_lossy(&buf).to_string();
            let (headers, body) = match raw.find("\r\n\r\n") {
                Some(pos) => (raw[..pos].to_string(), raw[pos + 4..].to_string()),
                None => (raw.clone(), String::new()),
            };
            let request_line = headers.lines().next().unwrap_or("").to_string();
            *request_clone.lock().unwrap() = Some(CapturedRequest {
                raw,
                headers,
                body,
                request_line,
            });
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        Self {
            base_url: format!("http://{addr}"),
            request,
        }
    }

    pub fn request(&self) -> CapturedRequest {
        self.request
            .lock()
            .unwrap()
            .clone()
            .expect("mock server 未捕获到请求")
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
