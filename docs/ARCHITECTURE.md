# Architecture

Minara is a single-binary blockchain implementing proof-of-authority consensus, a custom register-based VM (TinyVM), P2P networking, wallet, RPC, and an embedded block explorer.

## Crate Structure

```
minara (binary crate, also compiles to wasm32-unknown-unknown)
├── crypto
│   ├── hashing.rs      — BLAKE3-based Hash type, hex encoding
│   ├── signatures.rs   — Ed25519 SecretKey, PublicKey, Signature wrappers
│   ├── addresses.rs    — 20-byte Address derivation from public key hash
│   ├── zk.rs           — Pedersen commitments + Bulletproofs rangeproofs (64-bit), deterministic BLAKE3-seeded verifier RNG
│   └── mod.rs          — Re-exports
├── blockchain
│   ├── transaction.rs  — Transaction types (Transfer/Deploy/Call), canonical serialization
│   ├── block.rs        — BlockHeader, Block, genesis, transaction root
│   ├── validation.rs   — Transaction and block validation rules
│   ├── chain.rs        — Chain state machine, block application, mempool, clock
│   └── mod.rs          — Re-exports
├── state
│   ├── accounts.rs     — Account/State structs, snapshot/rollback, state root
│   ├── storage.rs      — Storage trait + native SQLite persistence (rusqlite, bundled)
│   ├── wasm_storage.rs — Storage trait impl over the JS sql.js bridge (wasm build)
│   └── mod.rs          — Re-exports
├── consensus
│   ├── mod.rs          — PoA consensus: validator set, proposer selection, block production
├── vm
│   ├── bytecode.rs     — Opcodes, binary encode/decode, disassembler
│   ├── interpreter.rs  — Register-based interpreter with gas metering
│   ├── memory.rs       — Bounded byte-addressable memory
│   ├── gas.rs          — Per-opcode gas costs, memory expansion cost
│   ├── host.rs         — Host functions (sload, sstore, balance, transfer, emit_event)
│   └── mod.rs          — VmContext, execute_contract entry point
├── contracts
│   ├── assembler.rs    — Text-to-bytecode assembler with labels
│   ├── lua/            — Lua → TinyVM bytecode compiler (lexer, parser, codegen)
│   └── mod.rs          — Contract CLI: assemble, disassemble, deploy, call
├── network
│   ├── discovery.rs    — Peer discovery with capacity limits
│   ├── gossip.rs       — Transaction and block gossip
│   ├── sync.rs         — Chain synchronization from peers
│   └── mod.rs          — Network struct, P2P loop, RPC server, consensus loop
├── proto.rs            — Binary message protocol (Hello/Ping/Pong/Status/Gossip/Sync)
├── rpc_core.rs         — Shared read-only RPC handlers (get_status, get_block, …) used by both servers
├── rpc.rs              — Native HTTP JSON-RPC server, delegates to rpc_core
├── explorer.rs         — Serves the web app + JSON-RPC on the explorer port (:7335)
├── web.rs              — Serves the web app (minara web, :8080)
├── wasm/mod.rs         — Browser driver: minara_js_* exports (sql, net, log, now, node_rpc)
├── wallet.rs           — Wallet create/list/balance, JSON persistence
└── main.rs             — CLI dispatcher
```

The `web/` directory is the client application (not compiled by cargo):

```
web/
├── index.html        — unified Node + Wallet + Explorer page
├── minara.wasm       — the node compiled to wasm (committed, embedded into native binaries)
├── wallet.mjs        — key generation, address derivation, tx building (WebCrypto + @noble/hashes)
├── js/sqlite.mjs     — sql.js bridge implementing minara_js_sql
├── js/webrtc.mjs     — WebRTC transport implementing minara_js_net_send/recv
├── test/             — bun test suite (boots the real wasm node)
└── README.md         — web app docs and JS↔Rust ABI table
```

The wasm build is feature-gated (`--no-default-features --features wasm`), so
`chain.rs` uses an injected `minara_js_now()` clock (wasm has no wall clock) and
`state/wasm_storage.rs` replaces rusqlite with calls into `sql.js`.

## Key Design Decisions

### Single Binary
Everything compiles into one self-contained native binary. No external runtime dependencies, no database server, no frontend build toolchain.

### No External Frameworks
- No libp2p — raw TCP sockets with a simple binary protocol (or WebRTC data channels in the browser)
- No EVM/WASM — custom register-based TinyVM
- No database server — SQLite bundled (rusqlite natively, sql.js in the browser)
- No web framework — hand-rolled HTTP JSON-RPC

### Determinism
- All consensus-critical operations use canonical binary serialization
- No floating-point in VM or consensus
- No HashMap iteration ordering dependency (BTreeMap used where order matters)
- No platform-dependent behavior in state transitions
- BLAKE3 for all hashing (deterministic across platforms)

### Zero-Knowledge Verification
- TinyVM exposes two ZK opcodes: `PEDERSEN_COMMIT` (0x82) and `ZK_RANGEPROOF` (0x83).
- Uses Bulletproofs (Ristretto): no trusted setup, no pairings, discrete-log only — the
  smallest real ZK option, and a mirror of the inner-product argument fragment Mina's Kimchi
  uses.
- Proofs are generated off-chain (`crypto::zk::prove_range`); only verification runs on-chain.
- Verification uses a deterministic BLAKE3-seeded RNG for the verifier's batching challenge,
  so it is reproducible and needs no OS entropy source (the wasm browser node).

### Error Handling
- `Result<T, E>` throughout
- No unwrap/expect on external input paths
- Graceful degradation for malformed network messages

## Data Flow

```
CLI Command
    │
    ├── node ──→ Network.start()
    │               ├── P2P listener (TCP)
    │               ├── Consensus loop (block production)
    │               ├── RPC server (HTTP JSON)
    │               └── Explorer server (HTTP HTML)
    │
    ├── send ──→ Transaction::new()
    │               → Network.gossip_transaction()
    │
    └── status ──→ Chain.get_status()
                      → State.get_account()
                      → Storage.get_latest_height()
```

## Block Production Flow

```
1. Consensus loop triggers (every block_interval seconds)
2. Select proposer via BLAKE3(height || timestamp) mod validator_count
3. If this node is the proposer:
   a. Collect pending transactions from mempool
   b. Validate each transaction against current state
   c. Apply valid transactions to build new state
   d. Compute state_root and transaction_root
   e. Create and sign block
   f. Broadcast block to peers
   g. Apply block to local chain
```

## State Management

```
State
├── accounts: BTreeMap<Address, Account>
├── snapshot() → StateSnapshot (for rollback)
└── rollback(snapshot)

Storage (SQLite, native: rusqlite / wasm: sql.js via minara_js_sql)
├── blocks        — block_data, height, hash, prev_hash, timestamp, validator
├── transactions  — tx_data, tx_hash, block_height
├── accounts      — address, balance, nonce
├── contracts     — address, bytecode, code_hash
├── contract_storage — contract, key, value
├── receipts      — tx_hash, block_height, status, gas_used, data
└── events        — contract, height, tx_hash, topic, data
```

## Transaction Verification

```
Transaction received
  → Check gas limits
  → Check gas price > 0
  → Check canonical size
  → Verify nonce matches sender account
  → Verify sufficient balance (gas + transfer)
  → Verify Ed25519 signature against tx.pubkey
  → Add to mempool
```

## VM Execution

```
Bytecode → Decode → Instructions[]
  → For each instruction:
      → Check gas cost
      → Execute operation
      → Update registers/memory/stack
      → Handle jump/halt/revert
  → Return output or error
```

## Web App Architecture

The client is a single static page (`web/index.html`) with three tabs — **Node**,
**Wallet** and **Explorer** — and a backend switch that points Wallet/Explorer at
either the embedded browser node or a remote RPC node.

### Browser-node mode (full node in the page)

```
web/index.html (UI, fetch/WebRTC glue)
  │
  ├─ instantiate minara.wasm (compiled from src/ with --features wasm)
  │
  ├─ minara_js_sql(sql, params_json)  ──→  web/js/sqlite.mjs  ──→  sql.js (SQLite)
  ├─ minara_js_net_send/recv           ──→  web/js/webrtc.mjs  ──→  RTCPeerConnection
  ├─ minara_js_log                     ──→  console
  └─ minara_js_now                     ──→  Date.now()/1000 (BigInt — wasm has no clock)
```

The wasm node answers RPC-shaped queries (`get_status`, `get_block`, `get_account`,
`get_contract`, `get_contract_storage`, `get_events`, `get_receipt`, `get_peers`,
`submit_signed_transaction`) through the `minara_node_rpc` export with the same JSON
shapes as the native server — both share `src/rpc_core.rs`. Transactions submitted to
the browser node are mined on the next pump (validator mode) and persisted via the
sql.js bridge.

### RPC-node mode (thin client)

Wallet/Explorer call the native node's JSON-RPC endpoint (default
`http://127.0.0.1:8732`) over fetch. Keys are generated and transactions signed in the
browser (`web/wallet.mjs`); the node only verifies signatures over `signing_data`.

Both `minara web` (`src/web.rs`, :8080) and the embedded explorer (`src/explorer.rs`,
:7335) serve the same `web/` assets, including the committed `web/minara.wasm`, which
is also embedded into the native binaries via `include_bytes!`.

## Dependencies

| Crate | Purpose | Size Impact |
|-------|---------|-------------|
| blake3 | Hashing | Minimal |
| ed25519-dalek | Signatures | Minimal |
| rand | RNG for key generation | Minimal |
| serde / serde_json | Serialization | Small |

Total release binary: ~666 KB
