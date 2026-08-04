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
| Linux x86_64 | `microchain-x86_64-unknown-linux-gnu` |
| macOS x86_64 | `microchain-x86_64-apple-darwin` |
| Windows x86_64 | `microchain-x86_64-pc-windows-msvc.exe` |

### Build from Source

```bash
git clone https://github.com/chaito10/minara.git
cd minara
cargo build --release
```

The binary will be at `target/release/microchain` (or `microchain.exe` on Windows).

### Initialize and Run

```bash
# Initialize a new chain
./microchain init

# Start as a validator node
./microchain node --validator

# Or start and connect to a peer
./microchain node --peer <address>
```

### Wallet

```bash
# Create a new wallet
./microchain wallet new

# List wallets
./microchain wallet list

# Check balance
./microchain wallet balance <address>

# Send tokens
./microchain send <to_address> <amount>
```

### Smart Contracts

```bash
# Assemble from text
./microchain contract assemble counter.asm

# Disassemble binary
./microchain contract disassemble counter.bin

# Deploy
./microchain contract deploy counter.bin

# Call a contract method
./microchain contract call <contract_address> <method> [args]
```

### Block Explorer

The embedded explorer is served automatically when the node starts:

```
http://127.0.0.1:7334/
```

## CLI Commands

```
microchain init                              Initialize a new blockchain
microchain node [--validator] [--peer ADDR]  Start the node
microchain status                            Show chain status

microchain wallet new                        Create a wallet
microchain wallet list                       List wallets
microchain wallet balance <address>          Show balance

microchain send <to> <amount>                Send tokens
microchain block [height]                    Show block details
microchain tx <hash>                         Show transaction details

microchain contract assemble <file.asm>      Assemble contract
microchain contract disassemble <file.bin>   Disassemble contract
microchain contract deploy <file.bin>        Deploy contract
microchain contract call <addr> <method>     Call contract

microchain peers                             List connected peers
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
