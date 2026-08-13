use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

const INDEX_HTML: &str = include_str!("../web/index.html");
const WALLET_MJS: &str = include_str!("../web/wallet.mjs");
const SQLITE_MJS: &str = include_str!("../web/js/sqlite.mjs");
const WEBRTC_MJS: &str = include_str!("../web/js/webrtc.mjs");
const MINARA_WASM: &[u8] = include_bytes!("../web/minara.wasm");

const MAX_BODY: usize = 1024 * 1024;

pub fn start_explorer_server(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port))?;
    println!("Explorer server listening on http://127.0.0.1:{}/", port);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                std::thread::spawn(move || {
                    handle_explorer_request(stream);
                });
            }
            Err(e) => {
                eprintln!("Explorer connection error: {}", e);
            }
        }
    }
    Ok(())
}

fn serve(stream: &mut std::net::TcpStream, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_explorer_request(mut stream: std::net::TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first_line = String::new();
    let mut content_length = 0;
    let mut is_get = false;

    let mut header_line = String::new();
    loop {
        header_line.clear();
        match reader.read_line(&mut header_line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let line = header_line.trim_end();
        if line.is_empty() {
            break;
        }
        if first_line.is_empty() {
            first_line = line.to_string();
            is_get = line.starts_with("GET ");
        }
        if line.to_lowercase().starts_with("content-length:") {
            content_length = line[15..].trim().parse().unwrap_or(0);
        }
    }

    if is_get {
        let path = first_line
            .split_whitespace()
            .nth(1)
            .unwrap_or("/")
            .to_string();
        let served = match path.as_str() {
            "/" | "/index.html" => Some(("text/html", INDEX_HTML.as_bytes())),
            "/wallet.mjs" => Some(("text/javascript", WALLET_MJS.as_bytes())),
            "/js/sqlite.mjs" => Some(("text/javascript", SQLITE_MJS.as_bytes())),
            "/js/webrtc.mjs" => Some(("text/javascript", WEBRTC_MJS.as_bytes())),
            "/minara.wasm" => Some(("application/wasm", MINARA_WASM)),
            _ => None,
        };
        if let Some((content_type, body)) = served {
            serve(&mut stream, content_type, body);
            return;
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && content_length <= MAX_BODY {
        reader.read_exact(&mut body).ok();
    }

    let body_str = String::from_utf8_lossy(&body);
    let response = crate::rpc::handle_request(&body_str);
    serve(&mut stream, "application/json", response.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_explorer_assets() {
        assert!(INDEX_HTML.contains("Minara"));
        assert!(INDEX_HTML.contains("WebRTC peer link"));
        assert!(INDEX_HTML.contains("Latest Blocks"));
        assert!(WALLET_MJS.contains("deriveAddress"));
        assert!(MINARA_WASM.len() > 100_000);
        assert!(MINARA_WASM.starts_with(b"\x00asm"));
    }

    #[test]
    fn test_explorer_http_get_serves_index() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                handle_explorer_request(stream);
            }
        });

        let mut sock = std::net::TcpStream::connect(format!("127.0.0.1:{}", port)).unwrap();
        sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        sock.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        sock.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Content-Type: text/html"));
        assert!(response.contains("Minara"));
    }

    #[test]
    fn test_explorer_http_post_json_rpc() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                handle_explorer_request(stream);
            }
        });

        let body = r#"{"method":"get_status","params":{}}"#;
        let mut sock = std::net::TcpStream::connect(format!("127.0.0.1:{}", port)).unwrap();
        sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        sock.write_all(
            format!(
                "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .as_bytes(),
        )
        .unwrap();
        let mut response = String::new();
        sock.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Content-Type: application/json"));
        assert!(
            response.contains("chain_id"),
            "response was: {}",
            response
        );
    }
}
