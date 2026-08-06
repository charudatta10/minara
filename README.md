# Minara

A tiny production-ready blockchain in a single binary.

## What is it?

Minara is a minimal, self-contained blockchain implementing:

- **PoA consensus** with deterministic proposer selection
- **TinyVM** — a custom register-based smart contract VM (33 opcodes, gas metering)
- **Ed25519 signatures** and **BLAKE3 hashing**
- **P2P networking** over raw TCP (discovery, gossip, sync)
- **Embedded block explorer** served from the node
- **Wallet** and **CLI** for all operations
- **JSON-RPC** API

One binary. Under 700 KB. No external dependencies.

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
# Assemble from text
./minara contract assemble counter.asm

# Disassemble binary
./minara contract disassemble counter.bin

# Deploy
./minara contract deploy counter.bin

# Call a contract method
./minara contract call <contract_address> <method> [args]
```

### Block Explorer

The embedded explorer is served automatically when the node starts:

```
http://127.0.0.1:7334/
```

## CLI Commands

```
minara init                              Initialize a new blockchain
minara node [--validator] [--peer ADDR]  Start the node
minara status                            Show chain status

minara wallet new                        Create a wallet
minara wallet list                       List wallets
minara wallet balance <address>          Show balance

minara send <to> <amount>                Send tokens
minara block [height]                    Show block details
minara tx <hash>                         Show transaction details

minara contract assemble <file.asm>      Assemble contract
minara contract disassemble <file.bin>   Disassemble contract
minara contract deploy <file.bin>        Deploy contract
minara contract call <addr> <method>     Call contract

minara peers                             List connected peers
```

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
| `serde` / `serde_json` | Serialization |

## License

See [LICENSE](LICENSE) for details.
