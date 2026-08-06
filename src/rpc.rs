use crate::blockchain::chain::Chain;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::hashing::Hash;
use crate::crypto::Address;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

const MAX_REQUEST_SIZE: usize = 1024 * 1024;

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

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
                _ => serde_json::json!({"error": "Block not found"}),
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
                None => serde_json::json!({"error": "Invalid address"}),
            }
        }
        "get_contract" => {
            let addr_str = params["address"].as_str().unwrap_or("");
            match Address::from_hex(addr_str) {
                Some(addr) => match chain.state.get_code(&addr) {
                    Some(code) => serde_json::json!({
                        "address": addr.to_hex(),
                        "code_size": code.len(),
                        "code_hash": chain.state.get_code_hash(&addr)
                    }),
                    None => serde_json::json!({"error": "Contract not found"}),
                },
                None => serde_json::json!({"error": "Invalid address"}),
            }
        }
        "get_contract_storage" => {
            let addr_str = params["address"].as_str().unwrap_or("");
            match Address::from_hex(addr_str) {
                Some(addr) => {
                    let entries: Vec<serde_json::Value> = chain
                        .state
                        .contract_storage()
                        .get(&addr)
                        .map(|m| {
                            m.iter()
                                .map(|(k, v)| {
                                    serde_json::json!({
                                        "key": k.iter().map(|b| format!("{:02x}", b)).collect::<String>(),
                                        "value": v.iter().map(|b| format!("{:02x}", b)).collect::<String>()
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    serde_json::json!({"address": addr.to_hex(), "storage": entries})
                }
                None => serde_json::json!({"error": "Invalid address"}),
            }
        }
        "get_events" => {
            let height = params["height"].as_u64();
            let events: Vec<serde_json::Value> = match height {
                Some(h) => match chain.storage.get_events_by_height(h) {
                    Ok(evts) => evts
                        .iter()
                        .map(|(a, d)| serde_json::json!({"address": a.to_hex(), "data": hex_bytes(d)}))
                        .collect(),
                    Err(_) => vec![],
                },
                None => {
                    let mut all = Vec::new();
                    for h in 0..=chain.height {
                        if let Ok(evts) = chain.storage.get_events_by_height(h) {
                            for (a, d) in evts {
                                all.push(serde_json::json!({
                                    "height": h,
                                    "address": a.to_hex(),
                                    "data": hex_bytes(&d)
                                }));
                            }
                        }
                    }
                    all
                }
            };
            serde_json::json!({"events": events})
        }
        "get_receipt" => {
            let tx_hex = params["tx_hash"].as_str().unwrap_or("");
            match Hash::from_hex(tx_hex) {
                Some(h) => match chain.storage.get_receipt(&h) {
                    Ok(Some(r)) => serde_json::json!({
                        "tx_hash": tx_hex,
                        "block_height": r.block_height,
                        "status": r.status,
                        "gas_used": r.gas_used,
                        "data": r.data.as_deref().map(hex_bytes).unwrap_or_default()
                    }),
                    _ => serde_json::json!({"error": "Receipt not found"}),
                },
                None => serde_json::json!({"error": "Invalid tx hash"}),
            }
        }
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

    serde_json::to_string(&result)
        .unwrap_or_else(|_| r#"{"error":"Serialization error"}"#.to_string())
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
}
