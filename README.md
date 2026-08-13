# Minara

A tiny production-ready blockchain in a single binary.

## What is it?

Minara is a minimal, self-contained blockchain implementing:

- **PoA consensus** with deterministic proposer selection
- **TinyVM** — a custom register-based smart contract VM (42 opcodes, gas metering)
- **Lua smart contracts** — compile `function`-based Lua to TinyVM bytecode (`minara contract compile-lua`)
- **Ed25519 signatures** and **BLAKE3 hashing**
- **SQLite persistence** — blocks, state, receipts and events
- **P2P networking** over raw TCP (discovery, gossip, sync)
- **Embedded block explorer** served from the node
- **Wallet** and **CLI** for all operations
- **JSON-RPC** API with CORS
- **Client-only web wallet** — keys and signing happen entirely in the browser

One binary. A few hundred KB (plus the bundled SQLite). No runtime dependencies.

## Quick Start

### Download

Grab the latest binary from [Releases](https://github.com/chaito10/minara/releases/latest).

| Platform | Binary |
|----------|--------|
| Linux x86_64 | `minara-x86_64-unknown-linux-gnu` |
| macOS x86_64 | `minara-x86_64-apple-darwin` |
| Windows x86_64 | `minara-x86_64-pc-windows-msvc.exe` |

### Build from Source

```bash
git clone https://github.com/chaito10/minara.git
cd minara
cargo build --release
```

The binary will be at `target/release/minara` (or `minara.exe` on Windows).

### Initialize and Run

```bash
# Initialize a new chain
./minara init

# Start as a validator node
./minara node --validator

# Or start and connect to a peer
./minara node --peer <address>
```

### Wallet

```bash
# Create a new wallet
./minara wallet new

# List wallets
./minara wallet list

# Check balance
./minara wallet balance <address>

# Send tokens
./minara send <to_address> <amount>
```

### Smart Contracts

```bash
# Compile a Lua contract to TinyVM bytecode
./minara contract compile-lua token.lua

# Deploy
./minara contract deploy token.bin

# Call a contract method
./minara contract call <contract_address> <method> [args]

# Inspect
./minara contract info <address>
./minara contract storage <address>
./minara contract events [height]
```

### Client-Only Web Wallet

The web client is a static app with **no backend of its own**: it talks directly to
a Minara JSON-RPC node, generates keys in the browser (WebCrypto Ed25519), derives
addresses (BLAKE3) and signs transactions client-side before submitting them.

```bash
# Terminal 1 — start a devnet (RPC on :8732)
./minara dev

# Terminal 2 — serve the web client on :8080
./minara web
```

Then open `http://127.0.0.1:8080/`. The RPC node URL is editable in the page
(default `http://127.0.0.1:8732`). CORS is already enabled on the RPC server, so you
can point the page at any reachable Minara node.

Signatures produced by the browser are verified on-chain with `ed25519-dalek` and are
byte-identical to the CLI wallet's (both implement RFC 8032). The web client shares
one wallet module (`web/wallet.mjs`) with a Node.js end-to-end test:

```bash
cd web && npm install && npm run e2e
```

### Block Explorer

The embedded explorer is served when running `minara node`:

```
http://127.0.0.1:7335/
```

## CLI Commands

```
minara init                              Initialize a new blockchain
minara node [--validator] [--peer ADDR]  Start the node
minara dev [--port N]                    Start devnet (node + RPC on :8732)
minara rpc-server [port]                 Start JSON-RPC server
minara web [port]                        Serve client-only web wallet (:8080)
minara status                            Show chain status

minara wallet new                        Create a wallet
minara wallet list                       List wallets
minara wallet balance <address>          Show balance

minara send <to> <amount>                Send tokens
minara block [height]                    Show block details
minara tx <hash>                         Show transaction details

minara contract assemble <file.asm>      Assemble contract
minara contract disassemble <file.bin>   Disassemble contract
minara contract compile-lua <file.lua>   Compile Lua to TinyVM bytecode
minara contract deploy <file.bin>        Deploy contract
minara contract call <addr> <method> [args]  Call contract
minara contract info <addr>              Show contract info
minara contract storage <addr>           Show contract storage
minara contract events [height]          Show events

minara peers                             List connected peers
```

## JSON-RPC API

`minara dev` / `minara rpc-server` expose a JSON-RPC-style API over HTTP POST
(`Content-Type: application/json`, CORS enabled). Request: `{"method": "...", "params": {...}}`.

| Method | Params | Returns |
|--------|--------|---------|
| `get_status` | — | `chain_id`, `height`, `tip_hash`, `validators`, `accounts` |
| `get_block` | `height` | block header fields |
| `get_account` | `address` | `balance`, `nonce` |
| `get_contract` | `address` | `code_size`, `code_hash` |
| `get_contract_storage` | `address` | list of `key`/`value` hex entries |
| `get_events` | `height` (optional) | events (all blocks if omitted) |
| `get_receipt` | `tx_hash` | `block_height`, `status`, `gas_used`, `data` |
| `get_peers` | — | peer list |
| `call_contract` | `address`, `method`, `args` | server-side call (uses validator wallet) |
| `send_transaction` | `to`, `amount` | server-signed transfer (uses validator wallet) |
| `submit_signed_transaction` | see below | accepts client-signed transactions |

### `submit_signed_transaction`

Accepts a transaction signed entirely by the client (browser wallet / any Ed25519
implementation). The node verifies the signature, applies it, and produces a block.

```json
{
  "method": "submit_signed_transaction",
  "params": {
    "version": 1,
    "sender": "<40 hex>",
    "pubkey": "<64 hex>",
    "nonce": 0,
    "gas_limit": 21000,
    "gas_price": 1,
    "payload": {
      "type": "transfer",
      "to": "<40 hex>",
      "amount": 7
    },
    "signature": "<128 hex>"
  }
}
```

`payload.type` may be `transfer` (`to`, `amount`), `deploy` (`bytecode` hex), or
`call` (`contract`, `method`, `args[]`). The signed bytes are `Transaction::signing_data`
(SPEC.md §5): `version | sender | pubkey | nonce | gas_limit | gas_price | payload`. The
node rejects any transaction whose `sender` does not match `blake3(pubkey)[0..20]`.

## Architecture

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full architecture overview.

See [SPEC.md](SPEC.md) for the canonical consensus specification.

## Documentation

| Document | Description |
|----------|-------------|
| [SPEC.md](SPEC.md) | Consensus specification |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | Module structure and design |

## Web Frontend

A static PWA front page is available at [https://chaito10.github.io/minara/](https://chaito10.github.io/minara/) once deployed. It provides:

- Download links for all platforms
- Documentation links
- Real-time node status dashboard (connect to your running node's RPC)

## Dependencies

| Crate | Purpose |
|-------|---------|
| `blake3` | Hashing |
| `ed25519-dalek` | Ed25519 signatures |
| `rand` | RNG for key generation |
| `rusqlite` | SQLite persistence (bundled) |
| `serde` / `serde_json` | Serialization |

The web client pulls `@noble/hashes` (BLAKE3 in pure JS) from esm.sh at runtime and
uses the browser's built-in WebCrypto Ed25519 — no Node, no bundler, no backend.

## Frontend / Backend split

| Layer | Where | Runs |
|-------|-------|------|
| Key generation, signing | `web/wallet.mjs` (WebCrypto Ed25519) | **in the browser** |
| Address derivation | `web/wallet.mjs` (BLAKE3, @noble/hashes) | **in the browser** |
| Transaction building | `web/wallet.mjs` (signing_data layout) | **in the browser** |
| JSON-RPC client | `web/index.html` (fetch) | **in the browser** |
| Signature verification | `src/blockchain/validation.rs` (ed25519-dalek) | node |
| Transaction execution | `src/blockchain/chain.rs` → `src/vm/` (TinyVM) | node |
| State persistence | `src/state/storage.rs` (SQLite) | node |
| Block production / PoA | `src/network/mod.rs` (consensus loop) | node |
| Lua → bytecode compile | `src/contracts/lua/` | node (CLI) |

The node never sees a private key from the web client; it only verifies signatures over
`signing_data`. The frontend never executes contracts — it asks the node via RPC.

## License

See [LICENSE](LICENSE) for details.
