use crate::blockchain::chain::Chain;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::Address;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

const MAX_REQUEST_SIZE: usize = 1024 * 1024;

pub fn start_rpc_server(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port))?;
    println!("RPC server listening on port {}", port);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                std::thread::spawn(move || {
                    handle_rpc_request(stream);
                });
            }
            Err(e) => {
                eprintln!("Connection error: {}", e);
            }
        }
    }
    Ok(())
}

fn handle_rpc_request(stream: std::net::TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut content_length = 0;
    let mut is_options = false;

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_ok()
        && request_line.to_uppercase().starts_with("OPTIONS")
    {
        is_options = true;
    }

    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if line.to_lowercase().starts_with("content-length:") {
            content_length = line[15..].trim().parse().unwrap_or(0);
        }
    }

    if is_options {
        let mut stream = stream;
        let headers = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\n\r\n";
        stream.write_all(headers.as_bytes()).ok();
        stream.flush().ok();
        return;
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && content_length <= MAX_REQUEST_SIZE {
        reader.read_exact(&mut body).ok();
    }

    let body_str = String::from_utf8_lossy(&body);
    let response = handle_request(&body_str);
    let response_bytes = response.as_bytes();

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        response_bytes.len()
    );
    let mut stream = stream;
    stream.write_all(header.as_bytes()).ok();
    stream.write_all(response_bytes).ok();
    stream.flush().ok();
}

pub fn handle_request(body: &str) -> String {
    let request: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return r#"{"error":"Invalid JSON"}"#.to_string(),
    };

    let method = request["method"].as_str().unwrap_or("");
    let params = &request["params"];

    let chain = Chain::open().ok();
    let chain = match chain {
        Some(c) => c,
        None => return r#"{"error":"Chain not initialized"}"#.to_string(),
    };

    let result = match method {
        "send_transaction" => {
            let to = params["to"].as_str().unwrap_or("");
            let amount = params["amount"].as_u64().unwrap_or(0);
            match send_rpc_transaction(to, amount) {
                Ok(tx_hash) => serde_json::json!({"tx_hash": tx_hash}),
                Err(e) => serde_json::json!({"error": e}),
            }
        }
        "submit_signed_transaction" => submit_signed_transaction(params),
        "call_contract" => {
            let addr_str = params["address"].as_str().unwrap_or("");
            let method = params["method"].as_str().unwrap_or("");
            let args: Vec<String> = params["args"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            match crate::contracts::call(addr_str, method, &args) {
                Ok(()) => serde_json::json!({"ok": true}),
                Err(e) => serde_json::json!({"error": e.to_string()}),
            }
        }
        _ => crate::rpc_core::handle_chain_query(&chain, method, params),
    };

    serde_json::to_string(&result)
        .unwrap_or_else(|_| r#"{"error":"Serialization error"}"#.to_string())
}

fn build_signed_tx(params: &serde_json::Value) -> Result<Transaction, String> {
    Transaction::from_signed_json(params)
}

fn submit_signed_transaction(params: &serde_json::Value) -> serde_json::Value {
    let tx = match build_signed_tx(params) {
        Ok(tx) => tx,
        Err(e) => return serde_json::json!({"error": e}),
    };

    let mut chain = match Chain::open() {
        Ok(c) => c,
        Err(_) => return serde_json::json!({"error": "Chain not initialized"}),
    };

    if let Err(e) = chain.apply_transaction(&tx) {
        return serde_json::json!({"error": e.to_string()});
    }

    let secret = match crate::wallet::get_default_wallet_secret() {
        Ok(s) => s,
        Err(_) => return serde_json::json!({"tx_hash": tx.hash().to_hex()}),
    };
    match chain.produce_block(vec![tx.clone()], &secret) {
        Ok(block) => serde_json::json!({
            "tx_hash": tx.hash().to_hex(),
            "block_height": block.header.height
        }),
        Err(e) => serde_json::json!({"tx_hash": tx.hash().to_hex(), "block_error": e.to_string()}),
    }
}

fn send_rpc_transaction(to: &str, amount: u64) -> Result<String, String> {
    let to_addr = Address::from_hex(to).ok_or("Invalid address")?;
    let secret = crate::wallet::get_default_wallet_secret().map_err(|e| e.to_string())?;
    let from_addr = Address::from_public_key(&secret.public_key());
    let mut chain = Chain::open().map_err(|e| e.to_string())?;

    let nonce = chain.state.get_nonce(&from_addr);
    let tx = Transaction::new(
        from_addr,
        nonce,
        21000,
        1,
        Payload::Transfer {
            to: to_addr,
            amount,
        },
        &secret,
    );

    chain.apply_transaction(&tx).map_err(|e| e.to_string())?;

    if let Ok(secret) = crate::wallet::get_default_wallet_secret() {
        if let Ok(block) = chain.produce_block(vec![tx.clone()], &secret) {
            return Ok(format!("{} (block #{})", tx.hash().to_hex(), block.header.height));
        }
    }

    let tx_hash = tx.hash().to_hex();
    Ok(tx_hash)
}

pub fn print_status() -> Result<(), Box<dyn std::error::Error>> {
    let chain = Chain::open()?;
    let status = chain.status();
    println!("Chain Status:");
    println!("  Chain ID: {}", status.chain_id);
    println!("  Height: {}", status.height);
    println!("  Tip Hash: {}", status.tip_hash);
    println!("  Validators: {}", status.validators);
    println!("  Accounts: {}", status.accounts);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handle_request_methods() {
        let resp = handle_request(r#"{"method":"get_status","params":{}}"#);
        assert!(resp.contains("chain_id"));
        let resp = handle_request(r#"{"method":"get_events","params":{}}"#);
        assert!(resp.contains("events"));
        let resp = handle_request(r#"{"method":"get_receipt","params":{"tx_hash":"1111111111111111111111111111111111111111111111111111111111111111"}}"#);
        assert!(resp.contains("Receipt not found"));
        let resp = handle_request(r#"{"method":"nonsense","params":{}}"#);
        assert!(resp.contains("Unknown method"));
        let resp = handle_request("not json");
        assert!(resp.contains("Invalid JSON"));
    }

    #[test]
    fn test_http_roundtrip() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                handle_rpc_request(stream);
            }
        });

        let body = r#"{"method":"get_status","params":{}}"#;
        let mut sock = std::net::TcpStream::connect(format!("127.0.0.1:{}", port)).unwrap();
        sock.write_all(
            format!(
                "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .as_bytes(),
        )
        .unwrap();
        sock.shutdown(std::net::Shutdown::Write).unwrap();
        let mut response = String::new();
        sock.read_to_string(&mut response).unwrap();
        let hex: String = response
            .bytes()
            .map(|b| format!("{:02x} ", b))
            .collect();
        println!("HEX: {}", hex);
        assert!(
            response.contains("chain_id"),
            "response was: {}",
            response
        );
    }

    #[test]
    fn test_submit_signed_transaction_builder() {
        let secret = crate::crypto::signatures::SecretKey::generate();
        let pubkey = secret.public_key();
        let sender = Address::from_public_key(&pubkey);

        let mut signing_data = vec![1u8];
        signing_data.extend_from_slice(sender.as_bytes());
        signing_data.extend_from_slice(pubkey.as_bytes());
        signing_data.extend_from_slice(&0u64.to_le_bytes());
        signing_data.extend_from_slice(&21000u64.to_le_bytes());
        signing_data.extend_from_slice(&1u64.to_le_bytes());
        signing_data.push(0);
        signing_data.extend_from_slice(&[0u8; 19]);
        signing_data.push(1);
        signing_data.extend_from_slice(&100u64.to_le_bytes());
        let signature = secret.sign(&signing_data);

        let params = serde_json::json!({
            "version": 1,
            "sender": sender.to_hex(),
            "pubkey": pubkey.to_hex(),
            "nonce": 0,
            "gas_limit": 21000,
            "gas_price": 1,
            "payload": {
                "type": "transfer",
                "to": "0000000000000000000000000000000000000001",
                "amount": 100
            },
            "signature": signature.to_hex()
        });

        let tx = build_signed_tx(&params).expect("should build tx");
        assert_eq!(tx.sender, sender);
        assert_eq!(tx.nonce, 0);
        assert!(tx.signature.verify(&pubkey, &tx.signing_data()));
    }

    #[test]
    fn test_submit_signed_transaction_rejects_bad_input() {
        let secret = crate::crypto::signatures::SecretKey::generate();
        let pubkey = secret.public_key();
        let sender = Address::from_public_key(&pubkey);

        let params = serde_json::json!({
            "version": 1,
            "sender": sender.to_hex(),
            "pubkey": pubkey.to_hex(),
            "nonce": 0,
            "gas_limit": 21000,
            "gas_price": 1,
            "payload": {"type": "transfer", "to": "0000000000000000000000000000000000000001", "amount": 1},
            "signature": "zz"
        });
        assert!(build_signed_tx(&params).is_err());

        let params = serde_json::json!({
            "version": 1,
            "sender": sender.to_hex(),
            "pubkey": pubkey.to_hex(),
            "nonce": 0,
            "gas_limit": 21000,
            "gas_price": 1,
            "payload": {"type": "unknown"},
            "signature": "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"
        });
        assert!(build_signed_tx(&params).is_err());

        let wrong_sender = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let params = serde_json::json!({
            "version": 1,
            "sender": wrong_sender.to_hex(),
            "pubkey": pubkey.to_hex(),
            "nonce": 0,
            "gas_limit": 21000,
            "gas_price": 1,
            "payload": {"type": "transfer", "to": "0000000000000000000000000000000000000002", "amount": 1},
            "signature": "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"
        });
        assert!(build_signed_tx(&params).is_err());
    }
}
