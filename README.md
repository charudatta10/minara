# Minara

<p align="center">
  <img src="assets/cover.png" alt="minara" width="800"/>
</p>


![Version](https://img.shields.io/github/v/release/chaito10/minara)

A tiny production-ready blockchain in a single binary.

## What is it?

Minara is a minimal, self-contained blockchain implementing:

- **PoA consensus** with deterministic proposer selection
- **TinyVM** — a custom register-based smart contract VM (44 opcodes, gas metering)
- **Lua smart contracts** — compile `function`-based Lua to TinyVM bytecode (`minara contract compile-lua`)
- **Ed25519 signatures** and **BLAKE3 hashing**
- **Zero-knowledge opcodes** — Pedersen commitments and Bulletproofs rangeproofs (64-bit range) verifiable on-chain via `PEDERSEN_COMMIT` / `ZK_RANGEPROOF`, no trusted setup
- **SQLite persistence** — blocks, state, receipts and events
- **P2P networking** over raw TCP (discovery, gossip, sync)
- **Embedded block explorer** served from the node
- **Wallet** and **CLI** for all operations
- **JSON-RPC** API with CORS
- **Client-only web app** — a full Node + Wallet + Explorer UI that runs in the browser; it can boot a real Minara node compiled to wasm (SQLite included) or talk to a remote RPC node, with keys and signing entirely in the browser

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

### Web App (Node + Wallet + Explorer)

The web app is a single static page with three tabs and **no backend of its own**:

- **Node** — boot a full Minara node compiled to wasm (`minara.wasm`) directly in the
  browser, backed by `sql.js` (SQLite in wasm). Seed the validator, start/stop it, and
  connect it to other browsers over WebRTC.
- **Wallet** — generate/import keys, derive addresses (BLAKE3), sign transactions with
  WebCrypto Ed25519, and submit them client-side. Same wallet module (`web/wallet.mjs`)
  the CLI RPC accepts.
- **Explorer** — status, blocks, accounts, contracts, events, receipts and peers.

A backend switch in the page lets both Wallet and Explorer run against **either** the
embedded browser node **or** a remote RPC node (`http://127.0.0.1:8732` by default;
CORS is already enabled on the RPC server).

```bash
# Terminal 1 — start a devnet (RPC on :8732)
./minara dev

# Terminal 2 — serve the web app on :8080 (browser-node default)
./minara web
```

Then open `http://127.0.0.1:8080/`. Signatures produced by the browser are verified
on-chain with `ed25519-dalek` and are byte-identical to the CLI wallet's (both implement
RFC 8032).

The browser node exposes the same JSON-RPC method shapes as the native node, so the
page works identically in either mode. Tests:

```bash
cd web && npm install && bun test      # boots the real minara.wasm + WebRTC mocks
RPC_URL=http://127.0.0.1:8732 npm run e2e
```

See [web/README.md](web/README.md) for the full web-app docs, the wasm build command,
and the JS↔Rust import/export ABI table.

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
minara web [port]                        Serve web app (Node + Wallet + Explorer)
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
| [MINA_COMPARISON.md](docs/MINA_COMPARISON.md) | Mina Protocol vs Minara feature comparison |
| [web/README.md](web/README.md) | Web app docs, wasm build, JS↔Rust ABI table |
| [CHANGELOG.md](CHANGELOG.md) | Release history |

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

The web client pulls `@noble/hashes` (BLAKE3 in pure JS) and `sql.js` (SQLite) from
esm.sh at runtime and uses the browser's built-in WebCrypto Ed25519 — no Node, no
bundler, no backend.

## Frontend / Backend split

The web app runs in **two switchable modes**:

**Browser-node mode** (the whole node runs in the page):

| Layer | Where | Runs |
|-------|-------|------|
| Key generation, signing | `web/wallet.mjs` (WebCrypto Ed25519) | **in the browser** |
| Address derivation | `web/wallet.mjs` (BLAKE3, @noble/hashes) | **in the browser** |
| Transaction building | `web/wallet.mjs` (signing_data layout) | **in the browser** |
| Chain, VM, PoA, state | `src/**` compiled to `web/minara.wasm` | **in the browser** |
| Persistence | `web/js/sqlite.mjs` (sql.js) via `minara_js_sql` | **in the browser** |
| P2P | `web/js/webrtc.mjs` (WebRTC data channels) | **in the browser** |
| JSON-RPC shapes | `src/rpc_core.rs` + wasm `minara_node_rpc` export | **in the browser** |

**RPC-node mode** (same UI, thin client over HTTP):

| Layer | Where | Runs |
|-------|-------|------|
| Key generation, signing, address, tx building | `web/wallet.mjs` | **in the browser** |
| JSON-RPC client | `web/index.html` (fetch) | **in the browser** |
| Signature verification, execution, state, PoA | `src/blockchain`, `src/vm`, `src/network` | node |

In both modes the node never sees a private key from the web client — it only verifies
signatures over `signing_data`. The frontend never executes contracts itself.

## License

See [LICENSE](LICENSE) for details.