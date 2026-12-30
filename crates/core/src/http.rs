use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_HEADERS: usize = 100;
const IO_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json(status: u16, body_json: &str) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".into(), "application/json".into());
        Self {
            status,
            reason: status_reason(status),
            headers,
            body: body_json.as_bytes().to_vec(),
        }
    }

    pub fn text(status: u16, body: &str) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".into(), "text/plain; charset=utf-8".into());
        Self {
            status,
            reason: status_reason(status),
            headers,
            body: body.as_bytes().to_vec(),
        }
    }

    pub fn empty(status: u16) -> Self {
        Self {
            status,
            reason: status_reason(status),
            headers: BTreeMap::new(),
            body: Vec::new(),
        }
    }

    pub fn with_header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers
            .insert(key.into().to_ascii_lowercase(), value.into());
        self
    }
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

/// Hardened, bounded HTTP/1.1 server built purely on `std::net`.
/// Enforces max workers, socket timeouts, header limits, and body caps.
pub struct ServerHandle {
    shutdown: Arc<AtomicBool>,
    local_addr: SocketAddr,
    thread: Option<thread::JoinHandle<()>>,
}

impl std::fmt::Debug for ServerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerHandle")
            .field("local_addr", &self.local_addr)
            .finish()
    }
}

impl ServerHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // Poke the listener to break out of accept() immediately.
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(200));
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn_http_server<F>(
    addr: SocketAddr,
    max_body_bytes: usize,
    workers: usize,
    handler: F,
) -> io::Result<ServerHandle>
where
    F: Fn(HttpRequest) -> HttpResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind(addr)?;
    let local_addr = listener.local_addr()?;
    listener.set_nonblocking(false)?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_clone = shutdown.clone();
    let handler = Arc::new(handler);
    let worker_count = workers.clamp(1, 32);

    let (tx, rx) = mpsc::sync_channel::<TcpStream>(worker_count * 4);
    let rx = Arc::new(Mutex::new(rx));

    for _ in 0..worker_count {
        let rx_w = rx.clone();
        let h_w = handler.clone();
        thread::spawn(move || {
            loop {
                let stream = {
                    let guard = match rx_w.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    match guard.recv() {
                        Ok(s) => s,
                        Err(_) => return,
                    }
                };
                handle_connection(stream, max_body_bytes, h_w.as_ref());
            }
        });
    }

    let handle = thread::spawn(move || {
        for incoming in listener.incoming() {
            if shutdown_clone.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(stream) = incoming {
                let _ = tx.try_send(stream);
            }
        }
    });

    Ok(ServerHandle {
        shutdown,
        local_addr,
        thread: Some(handle),
    })
}

fn handle_connection<F>(mut stream: TcpStream, max_body_bytes: usize, handler: &F)
where
    F: Fn(HttpRequest) -> HttpResponse,
{
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_nodelay(true);

    let mut reader = match stream.try_clone() {
        Ok(c) => BufReader::new(c),
        Err(_) => return,
    };

    let req = match read_http_request(&mut reader, max_body_bytes) {
        Ok(r) => r,
        Err((status, msg)) => {
            let mut escaped = String::new();
            crate::json::escape_string(&msg, &mut escaped);
            let body = format!(r#"{{"error":{escaped}}}"#);
            let _ = write_http_response(&mut stream, &HttpResponse::json(status, &body));
            return;
        }
    };

    let resp = handler(req);
    let _ = write_http_response(&mut stream, &resp);
}

fn read_http_request<R: BufRead>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<HttpRequest, (u16, String)> {
    let mut request_line = String::new();
    let n = read_bounded_line(reader, 8192, &mut request_line)
        .map_err(|_| (400, "failed reading request line".into()))?;
    if n == 0 {
        return Err((400, "empty request".into()));
    }
    let parts: Vec<&str> = request_line
        .trim_end_matches(['\r', '\n'])
        .split_whitespace()
        .collect();
    if parts.len() < 2 {
        return Err((400, "malformed HTTP request line".into()));
    }
    let method = parts[0].to_ascii_uppercase();
    let target = parts[1];
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers = BTreeMap::new();
    let mut header_bytes = 0usize;
    loop {
        let mut line = String::new();
        let read = read_bounded_line(reader, 8192, &mut line)
            .map_err(|_| (431, "header line too large".into()))?;
        if read == 0 {
            break;
        }
        header_bytes += read;
        if header_bytes > MAX_HEADER_BYTES || headers.len() >= MAX_HEADERS {
            return Err((431, "HTTP headers exceed limit".into()));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        } else {
            return Err((400, "malformed HTTP header".into()));
        }
    }

    let body = if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        read_chunked_body(reader, max_body_bytes)?
    } else if let Some(len_str) = headers.get("content-length") {
        let content_len: usize = len_str
            .parse()
            .map_err(|_| (400, "invalid Content-Length header".into()))?;
        if content_len > max_body_bytes {
            return Err((
                413,
                format!("request body exceeds maximum limit ({max_body_bytes} bytes)"),
            ));
        }
        let mut buf = vec![0u8; content_len];
        reader
            .read_exact(&mut buf)
            .map_err(|_| (400, "incomplete request body".into()))?;
        buf
    } else {
        Vec::new()
    };

    Ok(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_len: usize,
    out: &mut String,
) -> io::Result<usize> {
    let mut total = 0usize;
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if total + take > max_len {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
            }
            let s = std::str::from_utf8(&buf[..take])
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf-8"))?;
            out.push_str(s);
            reader.consume(take);
            return Ok(total + take);
        }
        let take = buf.len();
        if total + take > max_len {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
        }
        let s = std::str::from_utf8(buf)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf-8"))?;
        out.push_str(s);
        reader.consume(take);
        total += take;
    }
}

fn read_chunked_body<R: BufRead>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<Vec<u8>, (u16, String)> {
    let mut body = Vec::new();
    loop {
        let mut size_line = String::new();
        read_bounded_line(reader, 128, &mut size_line)
            .map_err(|_| (400, "invalid chunk header".into()))?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len =
            usize::from_str_radix(size_hex, 16).map_err(|_| (400, "invalid chunk size".into()))?;
        if chunk_len == 0 {
            let mut trailer = String::new();
            let _ = read_bounded_line(reader, 128, &mut trailer);
            break;
        }
        if body.len().saturating_add(chunk_len) > max_body_bytes {
            return Err((
                413,
                format!("chunked request body exceeds maximum limit ({max_body_bytes} bytes)"),
            ));
        }
        let mut chunk = vec![0u8; chunk_len];
        reader
            .read_exact(&mut chunk)
            .map_err(|_| (400, "incomplete chunk data".into()))?;
        body.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|_| (400, "missing CRLF after chunk".into()))?;
    }
    Ok(body)
}

fn write_http_response<W: Write>(writer: &mut W, resp: &HttpResponse) -> io::Result<()> {
    write!(
        writer,
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        resp.body.len()
    )?;
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("connection") {
            continue;
        }
        write!(writer, "{k}: {v}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    writer.write_all(&resp.body)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn loopback_server_handles_post_and_body_limit() {
        let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let mut srv = spawn_http_server(addr, 64, 2, |req| {
            if req.path == "/echo" {
                HttpResponse::json(200, &String::from_utf8_lossy(&req.body))
            } else {
                HttpResponse::empty(404)
            }
        })
        .unwrap();

        let port = srv.local_addr().port();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let body = r#"{"ok":true}"#;
        let raw = format!(
            "POST /echo HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(raw.as_bytes()).unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains(r#"{"ok":true}"#));

        // Exceed body limit -> 413
        let mut stream2 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let big = "x".repeat(128);
        let raw2 = format!(
            "POST /echo HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{big}",
            big.len()
        );
        let _ = stream2.write_all(raw2.as_bytes());
        let mut resp2 = String::new();
        let _ = stream2.read_to_string(&mut resp2);
        assert!(resp2.starts_with("HTTP/1.1 413 Payload Too Large"));

        srv.stop();
    }
}
