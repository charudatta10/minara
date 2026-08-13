use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

const INDEX_HTML: &str = include_str!("../web/index.html");
const WALLET_MJS: &str = include_str!("../web/wallet.mjs");
const SQLITE_MJS: &str = include_str!("../web/js/sqlite.mjs");
const WEBRTC_MJS: &str = include_str!("../web/js/webrtc.mjs");
const MINARA_WASM: &[u8] = include_bytes!("../web/minara.wasm");

pub fn start_web_server(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port))?;
    println!(
        "Web client on http://127.0.0.1:{}/ (default RPC node: http://127.0.0.1:8732)",
        port
    );
    for stream in listener.incoming().map_while(Result::ok) {
        std::thread::spawn(move || handle_web_request(stream));
    }
    Ok(())
}

fn handle_web_request(mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }

    let mut headers_done = false;
    while !headers_done {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        if line.trim_end().is_empty() {
            headers_done = true;
        }
    }

    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();

    match path.as_str() {
        "/" | "/index.html" => respond(&mut stream, "text/html", INDEX_HTML.as_bytes()),
        "/wallet.mjs" => respond(&mut stream, "text/javascript", WALLET_MJS.as_bytes()),
        "/js/sqlite.mjs" => respond(&mut stream, "text/javascript", SQLITE_MJS.as_bytes()),
        "/js/webrtc.mjs" => respond(&mut stream, "text/javascript", WEBRTC_MJS.as_bytes()),
        "/minara.wasm" => respond(&mut stream, "application/wasm", MINARA_WASM),
        _ => respond(&mut stream, "text/plain", b"404 Not Found"),
    }
}

fn respond(stream: &mut TcpStream, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n",
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_assets_present() {
        assert!(INDEX_HTML.contains("Minara"));
        assert!(INDEX_HTML.contains("submit_signed_transaction"));
        assert!(INDEX_HTML.contains("WebRTC peer link"));
        assert!(INDEX_HTML.contains("Latest Blocks"));
        assert!(WALLET_MJS.contains("deriveAddress"));
        assert!(SQLITE_MJS.contains("createSqlBridge"));
        assert!(WEBRTC_MJS.contains("MinaraTransport"));
        assert!(MINARA_WASM.len() > 100_000);
        assert!(MINARA_WASM.starts_with(b"\x00asm"));
    }
}
