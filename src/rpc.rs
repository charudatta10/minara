use crate::blockchain::chain::Chain;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::hashing::Hash;
use crate::crypto::signatures::{PublicKey, Signature};
use crate::crypto::Address;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

const MAX_REQUEST_SIZE: usize = 1024 * 1024;

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        out.push(u8::from_str_radix(&hex[i..i + 2], 16).ok()?);
    }
    Some(out)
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
        "submit_signed_transaction" => submit_signed_transaction(params),
        _ => serde_json::json!({"error": format!("Unknown method: {}", method)}),
    };

    serde_json::to_string(&result)
        .unwrap_or_else(|_| r#"{"error":"Serialization error"}"#.to_string())
}

fn build_signed_tx(params: &serde_json::Value) -> Result<Transaction, String> {
    let version = params["version"].as_u64().unwrap_or(1) as u8;

    let sender = Address::from_hex(params["sender"].as_str().unwrap_or(""))
        .ok_or("Invalid sender address")?;
    let pubkey =
        PublicKey::from_hex(params["pubkey"].as_str().unwrap_or("")).ok_or("Invalid public key")?;
    if Address::from_public_key(&pubkey) != sender {
        return Err("Sender does not match public key".into());
    }

    let nonce = params["nonce"].as_u64().unwrap_or(0);
    let gas_limit = params["gas_limit"].as_u64().unwrap_or(21_000);
    let gas_price = params["gas_price"].as_u64().unwrap_or(1);

    let payload = match params["payload"]["type"].as_str().unwrap_or("") {
        "transfer" => {
            let to = Address::from_hex(params["payload"]["to"].as_str().unwrap_or(""))
                .ok_or("Invalid recipient address")?;
            let amount = params["payload"]["amount"].as_u64().unwrap_or(0);
            Payload::Transfer { to, amount }
        }
        "deploy" => {
            let bytecode = hex_decode(params["payload"]["bytecode"].as_str().unwrap_or(""))
                .ok_or("Invalid bytecode hex")?;
            Payload::ContractDeploy { bytecode }
        }
        "call" => {
            let contract =
                Address::from_hex(params["payload"]["contract"].as_str().unwrap_or(""))
                    .ok_or("Invalid contract address")?;
            let method = params["payload"]["method"].as_str().unwrap_or("").to_string();
            let args: Vec<Vec<u8>> = params["payload"]["args"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default()
                .into_iter()
                .map(|s| s.into_bytes())
                .collect();
            Payload::ContractCall {
                contract,
                method,
                args,
            }
        }
        _ => return Err("Invalid payload type".into()),
    };

    let signature = Signature::from_hex(params["signature"].as_str().unwrap_or(""))
        .ok_or("Invalid signature hex")?;

    let mut tx = Transaction {
        version,
        sender,
        pubkey,
        nonce,
        gas_limit,
        gas_price,
        payload,
        signature,
        hash: Hash::zero(),
    };
    tx.hash = Hash::from_data(&tx.to_canonical_bytes());
    Ok(tx)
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
