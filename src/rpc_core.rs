//! Shared chain-query RPC handlers.
//!
//! Both the native JSON-RPC server (`rpc`) and the in-browser node driver
//! (`wasm`) answer these read-only methods with identical response shapes, so
//! the web client can target either backend transparently.

use crate::blockchain::chain::Chain;
use crate::crypto::hashing::Hash;
use crate::crypto::Address;

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn handle_chain_query(
    chain: &Chain,
    method: &str,
    params: &serde_json::Value,
) -> serde_json::Value {
    match method {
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
                                        "key": hex_bytes(k),
                                        "value": hex_bytes(v)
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
        "get_peers" => {
            serde_json::json!({"peers": []})
        }
        _ => serde_json::json!({"error": format!("Unknown method: {}", method)}),
    }
}
