//! In-browser node driver (`wasm32-unknown-unknown` cdylib exports).
//!
//! The host page drives the node with these exports:
//!
//! | export | purpose |
//! |--------|---------|
//! | `minara_alloc` / `minara_dealloc` | linear-memory buffers for host↔Rust data |
//! | `minara_node_init(req, len)` | init node (config JSON `{seed_hex, is_validator}`) |
//! | `minara_node_submit_tx(req, len)` | submit a signed transaction (same JSON as RPC `submit_signed_transaction`) |
//! | `minara_node_rpc(req, len, out, cap)` | serve RPC-style queries (same methods/shapes as the native JSON-RPC) |
//! | `minara_node_pump(out, cap)` | process inbound P2P frames, produce blocks, write status JSON |
//! | `minara_node_status(out, cap)` | write status JSON |
//!
//! JS imports (import module `minara`):
//!
//! | import | purpose |
//! |--------|---------|
//! | `minara_js_sql` | sqlite-wasm persistence (see `state::wasm_storage`) |
//! | `minara_js_net_send(data, len)` | enqueue one outbound wire frame for all peers |
//! | `minara_js_net_recv(out, cap)` | pop one inbound wire frame (0 if none) |
//! | `minara_js_log(ptr, len)` | route a Rust log line to the console |
//! | `minara_js_now() -> u64` | wall clock in unix seconds (wasm has no clock) |

use crate::blockchain::chain::{Chain, BLOCK_INTERVAL};
use crate::blockchain::transaction::Transaction;
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;
use crate::proto::Message;
use crate::state::WasmStorage;
use std::collections::HashMap;
use std::sync::Mutex;

#[link(wasm_import_module = "minara")]
extern "C" {
    fn minara_js_net_send(data: *const u8, len: usize) -> i32;
    fn minara_js_net_recv(out: *mut u8, cap: usize) -> i32;
    fn minara_js_log(ptr: *const u8, len: usize) -> i32;
}

const FRAME_CAP: usize = 1024 * 1024;
const MAX_FRAME: usize = 8 * 1024 * 1024;

pub struct NodeState {
    pub chain: Chain,
    pub secret: SecretKey,
    pub is_validator: bool,
    pub peer_heights: HashMap<String, u64>,
    peer_seq: u64,
    last_produced: u64,
}

static NODE: Mutex<Option<NodeState>> = Mutex::new(None);

fn log_msg(msg: &str) {
    unsafe {
        minara_js_log(msg.as_ptr(), msg.len());
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        log_msg(&format!("[minara-panic] {}", info));
    }));
}

fn now_secs() -> u64 {
    crate::blockchain::chain::now_secs()
}

fn broadcast(msg: &Message) {
    if let Ok(bytes) = crate::proto::serialize_message(msg) {
        unsafe {
            minara_js_net_send(bytes.as_ptr(), bytes.len());
        }
    }
}

fn status_json(node: &NodeState) -> String {
    let validator = node.secret.public_key();
    let address = Address::from_public_key(&validator);
    serde_json::json!({
        "chain_id": 1,
        "height": node.chain.height,
        "tip_hash": node.chain.tip_hash.to_hex(),
        "validator": validator.to_hex(),
        "is_validator": node.is_validator,
        "accounts": node.chain.state.accounts().len(),
        "peers": node.peer_heights.len(),
        "account": {
            "address": address.to_hex(),
            "balance": node.chain.state.get_balance(&address),
            "nonce": node.chain.state.get_nonce(&address),
        },
    })
    .to_string()
}

fn write_out(out: *mut u8, cap: usize, text: &str) -> i32 {
    if cap == 0 {
        return 0;
    }
    let bytes = text.as_bytes();
    if bytes.len() > cap {
        return -(bytes.len() as i32);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    }
    bytes.len() as i32
}

/// Handle one inbound wire frame.
fn handle_frame(node: &mut NodeState, payload: &[u8]) {
    let Ok(msg) = crate::proto::deserialize_message(payload) else {
        log_msg("[minara] dropping undecodable frame");
        return;
    };
    match msg {
        Message::Hello {
            chain_id,
            height,
            ..
        } => {
            if chain_id != 1 {
                return;
            }
            node.peer_seq += 1;
            let key = format!("peer-{}", node.peer_seq);
            node.peer_heights.insert(key, height);
            if height > node.chain.height {
                broadcast(&Message::GetBlock(node.chain.height + 1));
            }
        }
        Message::Status { chain_id, height } => {
            if chain_id != 1 {
                return;
            }
            if height > node.chain.height {
                broadcast(&Message::GetBlock(node.chain.height + 1));
            }
        }
        Message::GetBlock(height) => {
            if let Ok(Some(block)) = node.chain.get_block(height) {
                broadcast(&Message::Block(block));
            }
        }
        Message::Block(block) => {
            accept_block(node, &block);
        }
        Message::Tx(tx) => {
            if let Err(e) = node.chain.apply_transaction(&tx) {
                log_msg(&format!("[minara] tx rejected: {}", e));
            }
        }
        Message::Ping => {
            broadcast(&Message::Pong);
        }
        _ => {}
    }
}

/// Accept a peer block by re-executing its transactions to produce an
/// equivalent block (this browser node is itself a validator).
fn accept_block(node: &mut NodeState, block: &crate::blockchain::block::Block) {
    if block.header.height <= node.chain.height {
        return;
    }
    if block.header.height != node.chain.height + 1 {
        // Out of order; request the missing predecessor.
        broadcast(&Message::GetBlock(node.chain.height + 1));
        return;
    }
    if block.header.previous_hash != node.chain.tip_hash {
        log_msg("[minara] block chain mismatch, requesting resync");
        broadcast(&Message::GetBlock(node.chain.height + 1));
        return;
    }

    let mut txs = Vec::new();
    for tx in &block.transactions {
        if node.chain.apply_transaction(tx).is_err() {
            log_msg("[minara] could not re-execute peer block transaction");
            return;
        }
        txs.push(tx.clone());
    }

    match node.chain.produce_block(txs, &node.secret) {
        Ok(b) => {
            node.last_produced = now_secs();
            log_msg(&format!("[minara] produced block #{}", b.header.height));
            broadcast(&Message::Block(b));
        }
        Err(e) => log_msg(&format!("[minara] block production failed: {}", e)),
    }
}

fn pump_inbound(node: &mut NodeState) {
    let mut cap = FRAME_CAP;
    loop {
        let mut buf = vec![0u8; cap];
        let ret = unsafe { minara_js_net_recv(buf.as_mut_ptr(), buf.capacity()) };
        if ret == 0 {
            return;
        }
        if ret > 0 {
            buf.truncate(ret as usize);
            handle_frame(node, &buf);
            continue;
        }
        if ret == -1 {
            return;
        }
        let needed = (-ret) as usize;
        cap = if needed > cap { needed } else { cap * 2 };
        if cap > MAX_FRAME {
            log_msg("[minara] frame too large, dropping");
            return;
        }
    }
}

fn pump(node: &mut NodeState) {
    pump_inbound(node);

    let now = now_secs();
    if node.is_validator && now.saturating_sub(node.last_produced) >= BLOCK_INTERVAL {
        match node.chain.produce_block(Vec::new(), &node.secret) {
            Ok(b) => {
                node.last_produced = now;
                log_msg(&format!("[minara] produced block #{}", b.header.height));
                broadcast(&Message::Block(b));
            }
            Err(e) => log_msg(&format!("[minara] block production failed: {}", e)),
        }
    }
}

/// `minara_alloc(len) -> ptr`: allocate `len` bytes of linear memory.
#[no_mangle]
pub extern "C" fn minara_alloc(len: usize) -> *mut u8 {
    unsafe {
        std::alloc::alloc(std::alloc::Layout::from_size_align_unchecked(len.max(1), 1))
    }
}

/// `minara_dealloc(ptr, len)`: free memory allocated with `minara_alloc`.
#[no_mangle]
pub extern "C" fn minara_dealloc(ptr: *mut u8, len: usize) {
    unsafe {
        std::alloc::dealloc(
            ptr,
            std::alloc::Layout::from_size_align_unchecked(len.max(1), 1),
        );
    }
}

/// `minara_node_init(req, len) -> i32`:
/// config JSON: `{"seed_hex":"<64 hex chars>","is_validator":true}`.
/// Returns 0 on success, -1 on failure.
#[no_mangle]
pub extern "C" fn minara_node_init(req: *const u8, len: usize) -> i32 {
    install_panic_hook();
    let bytes = unsafe { std::slice::from_raw_parts(req, len) };
    let Ok(json): Result<serde_json::Value, _> = serde_json::from_slice(bytes) else {
        return -1;
    };
    let seed_hex = json["seed_hex"].as_str().unwrap_or("");
    let Some(secret) = SecretKey::from_hex(seed_hex) else {
        return -1;
    };
    let is_validator = json["is_validator"].as_bool().unwrap_or(true);

    let storage = match WasmStorage::new() {
        Ok(s) => Box::new(s) as Box<dyn crate::state::ChainStorage>,
        Err(_) => return -1,
    };
    let mut chain = match Chain::from_storage(storage) {
        Ok(c) => c,
        Err(_) => return -1,
    };
    if chain.height == 0 {
        {
            let mut s = match WasmStorage::new() {
                Ok(s) => s,
                Err(_) => return -1,
            };
            if crate::blockchain::chain::bootstrap(&mut s, &secret).is_err() {
                return -1;
            }
        }
        chain = match Chain::from_storage(Box::new(match WasmStorage::new() {
            Ok(s) => s,
            Err(_) => return -1,
        })) {
            Ok(c) => c,
            Err(_) => return -1,
        };
    }

    let now = now_secs();
    let node = NodeState {
        chain,
        secret,
        is_validator,
        peer_heights: HashMap::new(),
        peer_seq: 0,
        last_produced: now,
    };
    match NODE.lock() {
        Ok(mut guard) => {
            *guard = Some(node);
        }
        Err(_) => return -1,
    }
    0
}

/// `minara_node_submit_tx(req, len) -> i32`:
/// submits a signed transaction (same JSON as RPC `submit_signed_transaction`).
/// Returns 0 on accepted, -1 on failure.
#[no_mangle]
pub extern "C" fn minara_node_submit_tx(req: *const u8, len: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(req, len) };
    let Ok(json): Result<serde_json::Value, _> = serde_json::from_slice(bytes) else {
        return -1;
    };
    let Ok(tx) = Transaction::from_signed_json(&json) else {
        return -1;
    };
    match NODE.lock() {
        Ok(mut guard) => match guard.as_mut() {
            Some(node) => match node.chain.apply_transaction(&tx) {
                Ok(()) => 0,
                Err(_) => -1,
            },
            None => -1,
        },
        Err(_) => -1,
    }
}

/// `minara_node_rpc(req, len, out, cap) -> i32`:
/// serves RPC-style queries against the in-memory node. Requests are the same
/// JSON as the native RPC server (`{"method":..., "params":...}`) and respond
/// with identical shapes. `submit_signed_transaction` applies the transaction
/// to the chain (it is mined by the next `minara_node_pump`). Returns bytes
/// written (negative if a larger buffer is needed).
#[no_mangle]
pub extern "C" fn minara_node_rpc(req: *const u8, len: usize, out: *mut u8, cap: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(req, len) };
    let Ok(json): Result<serde_json::Value, _> = serde_json::from_slice(bytes) else {
        return write_out(out, cap, r#"{"error":"Invalid JSON"}"#);
    };
    let method = json["method"].as_str().unwrap_or("");
    let params = &json["params"];
    let response = match NODE.lock() {
        Ok(mut guard) => match guard.as_mut() {
            Some(node) => match method {
                "submit_signed_transaction" => match Transaction::from_signed_json(params) {
                    Ok(tx) => match node.chain.apply_transaction(&tx) {
                        Ok(()) => serde_json::json!({
                            "tx_hash": tx.hash().to_hex(),
                            "queued": true
                        }),
                        Err(e) => serde_json::json!({"error": e.to_string()}),
                    },
                    Err(e) => serde_json::json!({"error": e}),
                },
                "get_peers" => {
                    let peers: Vec<String> = node
                        .peer_heights
                        .iter()
                        .map(|(k, v)| format!("{} (height {})", k, v))
                        .collect();
                    serde_json::json!({"peers": peers})
                }
                _ => crate::rpc_core::handle_chain_query(&node.chain, method, params),
            },
            None => serde_json::json!({"error": "Node not initialized"}),
        },
        Err(_) => serde_json::json!({"error": "Node lock poisoned"}),
    };
    write_out(out, cap, &response.to_string())
}

/// `minara_node_pump(out, cap) -> i32`:
/// processes inbound frames and produces blocks, then writes the status JSON
/// into `out`. Returns bytes written (negative if a larger buffer is needed).
#[no_mangle]
pub extern "C" fn minara_node_pump(out: *mut u8, cap: usize) -> i32 {
    match NODE.lock() {
        Ok(mut guard) => match guard.as_mut() {
            Some(node) => {
                pump(node);
                write_out(out, cap, &status_json(node))
            }
            None => -1,
        },
        Err(_) => -1,
    }
}

/// `minara_node_status(out, cap) -> i32`: writes the current status JSON.
#[no_mangle]
pub extern "C" fn minara_node_status(out: *mut u8, cap: usize) -> i32 {
    match NODE.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(node) => write_out(out, cap, &status_json(node)),
            None => {
                if cap >= 2 {
                    unsafe {
                        std::ptr::copy_nonoverlapping(b"{}".as_ptr(), out, 2);
                    }
                    2
                } else {
                    0
                }
            }
        },
        Err(_) => -1,
    }
}
