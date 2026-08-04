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

fn handle_rpc_request(mut stream: std::net::TcpStream) {
    let reader = BufReader::new(stream.try_clone().unwrap());
    let mut lines = Vec::new();
    let mut content_length = 0;
    let mut headers_done = false;

    for line in reader.lines() {
        match line {
            Ok(line) => {
                if line.is_empty() && headers_done {
                    break;
                }
                if line.to_lowercase().starts_with("content-length:") {
                    content_length = line[15..].trim().parse().unwrap_or(0);
                }
                if line.is_empty() {
                    headers_done = true;
                }
                if headers_done && !line.is_empty() {
                    lines.push(line);
                }
            }
            Err(_) => break,
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && content_length <= MAX_REQUEST_SIZE {
        stream.read_exact(&mut body).ok();
    }

    let body_str = String::from_utf8_lossy(&body);
    let response = handle_request(&body_str);
    let response_bytes = response.as_bytes();

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        response_bytes.len()
    );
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
        "get_status" => {
            let status = chain.status();
            serde_json::json!({
                "chain_id": status.chain_id,
                "height": status.height,
                "tip_hash": status.tip_hash.to_hex(),
                "validators": status.validators,
                "accounts": status.accounts
            })
        }
        "get_block" => {
            let height = params["height"].as_u64().unwrap_or(0);
            match chain.get_block(height) {
                Ok(Some(block)) => {
                    serde_json::json!({
                        "hash": block.hash.to_hex(),
                        "height": block.header.height,
                        "previous_hash": block.header.previous_hash.to_hex(),
                        "state_root": block.header.state_root.to_hex(),
                        "transaction_root": block.header.transaction_root.to_hex(),
                        "timestamp": block.header.timestamp,
                        "validator": block.header.validator.to_hex(),
                        "transactions": block.transactions.len()
                    })
                }
                _ => serde_json::json!({"error": "Block not found"})
            }
        }
        "get_account" => {
            let addr_str = params["address"].as_str().unwrap_or("");
            match Address::from_hex(addr_str) {
                Some(addr) => {
                    let balance = chain.state.get_balance(&addr);
                    let nonce = chain.state.get_nonce(&addr);
                    serde_json::json!({
                        "address": addr.to_hex(),
                        "balance": balance,
                        "nonce": nonce
                    })
                }
                None => serde_json::json!({"error": "Invalid address"})
            }
        }
        "get_peers" => {
            serde_json::json!({"peers": []})
        }
        "send_transaction" => {
            let to = params["to"].as_str().unwrap_or("");
            let amount = params["amount"].as_u64().unwrap_or(0);
            match send_rpc_transaction(to, amount) {
                Ok(tx_hash) => serde_json::json!({"tx_hash": tx_hash}),
                Err(e) => serde_json::json!({"error": e}),
            }
        }
        _ => serde_json::json!({"error": format!("Unknown method: {}", method)}),
    };

    serde_json::to_string(&result).unwrap_or_else(|_| r#"{"error":"Serialization error"}"#.to_string())
}

fn send_rpc_transaction(to: &str, amount: u64) -> Result<String, String> {
    let to_addr = Address::from_hex(to).ok_or("Invalid address")?;
    let secret = crate::wallet::get_default_wallet_secret()
        .map_err(|e| e.to_string())?;
    let from_addr = Address::from_public_key(&secret.public_key());
    let mut chain = Chain::open().map_err(|e| e.to_string())?;

    let nonce = chain.state.get_nonce(&from_addr);
    let tx = Transaction::new(
        from_addr,
        nonce,
        21000,
        1,
        Payload::Transfer { to: to_addr, amount },
        &secret,
    );

    chain.apply_transaction(&tx).map_err(|e| e.to_string())?;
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
    #[test]
    fn test_rpc_placeholder() {
    }
}
