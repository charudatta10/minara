# Architecture

Minara is a single-binary blockchain implementing proof-of-authority consensus, a custom register-based VM (TinyVM), P2P networking, wallet, RPC, and an embedded block explorer.

## Crate Structure

```
microchain (binary crate)
├── crypto
│   ├── hashing.rs      — BLAKE3-based Hash type, hex encoding
│   ├── signatures.rs   — Ed25519 SecretKey, PublicKey, Signature wrappers
│   ├── addresses.rs    — 20-byte Address derivation from public key hash
│   └── mod.rs          — Re-exports
├── blockchain
│   ├── transaction.rs  — Transaction types (Transfer/Deploy/Call), canonical serialization
│   ├── block.rs        — BlockHeader, Block, genesis, transaction root
│   ├── validation.rs   — Transaction and block validation rules
│   ├── chain.rs        — Chain state machine, block application, mempool
│   └── mod.rs          — Re-exports
├── state
│   ├── accounts.rs     — Account/State structs, snapshot/rollback, state root
│   ├── storage.rs      — PersistentStorage: file-based block/state persistence
│   └── mod.rs          — Re-exports
├── consensus
│   ├── mod.rs          — PoA consensus: validator set, proposer selection, block production
├── vm
│   ├── bytecode.rs     — Opcodes (33 instructions), binary encode/decode, disassembler
│   ├── interpreter.rs  — Register-based interpreter with gas metering
│   ├── memory.rs       — Bounded byte-addressable memory
│   ├── gas.rs          — Per-opcode gas costs, memory expansion cost
│   ├── host.rs         — Host functions (sload, sstore, balance, transfer, emit_event)
│   └── mod.rs          — VmContext, execute_contract entry point
├── contracts
│   ├── assembler.rs    — Text-to-bytecode assembler with labels
│   └── mod.rs          — Contract CLI: assemble, disassemble, deploy, call
├── network
│   ├── protocol.rs     — Binary message protocol (Hello/Ping/Pong/Status/Gossip/Sync)
│   ├── discovery.rs    — Peer discovery with capacity limits
│   ├── gossip.rs       — Transaction and block gossip
│   ├── sync.rs         — Chain synchronization from peers
│   └── mod.rs          — Network struct, P2P loop, RPC server, consensus loop
├── wallet.rs           — Wallet create/list/balance, JSON persistence
├── rpc.rs              — HTTP JSON-RPC server (get_status, get_block, send_transaction, etc.)
├── explorer.rs         — Embedded HTML/CSS/JS block explorer
└── main.rs             — CLI dispatcher
```

## Key Design Decisions

### Single Binary
Everything compiles into one self-contained native binary. No external runtime dependencies, no database server, no frontend build toolchain.

### No External Frameworks
- No libp2p — raw TCP sockets with a simple binary protocol
- No EVM/WASM — custom register-based TinyVM
- No database server — append-only file storage with in-memory state
- No web framework — hand-rolled HTTP JSON-RPC

### Determinism
- All consensus-critical operations use canonical binary serialization
- No floating-point in VM or consensus
- No HashMap iteration ordering dependency (BTreeMap used where order matters)
- No platform-dependent behavior in state transitions
- BLAKE3 for all hashing (deterministic across platforms)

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

PersistentStorage
├── blocks/       — block_{height}.bin (appended)
├── state/        — state.bin (latest snapshot)
├── index/        — hash → height mapping
└── blocks.idx    — height → offset mapping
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

## Dependencies

| Crate | Purpose | Size Impact |
|-------|---------|-------------|
| blake3 | Hashing | Minimal |
| ed25519-dalek | Signatures | Minimal |
| rand | RNG for key generation | Minimal |
| serde / serde_json | Serialization | Small |

Total release binary: ~666 KB
