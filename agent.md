# Build a Tiny Production-Ready Blockchain

Build a complete minimal blockchain from scratch in Rust.

The project must produce **one self-contained native binary under 10 MiB** containing the node, P2P networking, consensus, blockchain, state database, TinyVM, smart-contract runtime, wallet, CLI, RPC server, and embedded block explorer.

Do not use an existing blockchain framework, EVM, WASM runtime, libp2p, database server, or external runtime.

## Hard constraints

* Rust stable
* Single executable
* Release binary ≤ 10 MiB
* No runtime dependencies
* Cross-platform architecture: Windows/Linux first
* Prefer standard library over dependencies
* Minimize dependency count and binary size
* No unsafe Rust unless clearly justified
* Deterministic execution
* Persistent blockchain/state
* Tests for consensus-critical code
* Keep core implementation preferably below 15,000 LOC
* `cargo build --release` must build the entire system
* Do not create placeholder implementations and call them complete

Configure release builds for size:

```toml
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

## Architecture

Implement:

```text
microchain
├── blockchain
│   ├── block
│   ├── transaction
│   ├── validation
│   └── chain
├── crypto
│   ├── hashing
│   ├── signatures
│   └── addresses
├── state
│   ├── accounts
│   ├── contract storage
│   └── persistence
├── consensus
├── network
│   ├── peer protocol
│   ├── discovery
│   ├── gossip
│   └── synchronization
├── vm
│   ├── bytecode
│   ├── interpreter
│   ├── memory
│   ├── gas
│   └── host functions
├── contracts
│   ├── assembler
│   ├── deployment
│   └── ABI
├── wallet
├── rpc
├── explorer
└── cli
```

Keep these as Rust modules in one project unless splitting them provides a strong technical benefit.

# Blockchain

Use an account-based state model.

An account contains approximately:

```text
address
nonce
balance
code_hash
storage_root
```

Implement deterministic canonical binary serialization.

Blocks contain at minimum:

```text
version
height
previous_hash
state_root
transaction_root
timestamp
validator
transactions
signature
```

Transactions support:

```text
Transfer
ContractDeploy
ContractCall
```

Every transaction contains:

```text
sender
nonce
gas_limit
gas_price
payload
signature
```

Implement transaction verification, nonce protection, balance checking, block validation and deterministic state transitions.

# Cryptography

Use established audited crates rather than implementing cryptographic primitives yourself.

Prefer:

* BLAKE3 for hashing
* Ed25519 for signatures

Addresses should be deterministically derived from public keys.

Never invent custom cryptographic algorithms.

# Consensus

Start with deterministic Proof-of-Authority suitable for a small production/private/public test network.

Validators must sign blocks.

Implement:

* validator set
* deterministic proposer selection
* block verification
* fork selection
* duplicate/replay protection
* basic fork handling

Keep the consensus abstraction sufficiently clean that another consensus mechanism can eventually replace PoA.

# Networking

Do NOT use libp2p.

Implement a minimal TCP peer protocol.

Support:

```text
HELLO
PING
PONG
PEERS
GET_BLOCK
BLOCK
GET_HEADERS
HEADERS
TX
STATUS
```

Messages must use a compact length-prefixed binary protocol.

Implement:

* handshake
* protocol version
* chain ID
* peer discovery
* bootstrap peers
* transaction gossip
* block gossip
* chain synchronization
* connection limits
* message size limits
* malformed-message rejection
* timeouts

Never deserialize untrusted network input without explicit bounds.

# TinyVM

Design and implement our own deterministic register-based TinyVM.

Do not embed EVM, WASM, Lua or another VM.

Use fixed-width integer operations where practical.

Suggested registers:

```text
R0-R15
```

VM state:

```text
registers
memory
stack/call frames
program counter
gas remaining
contract address
caller
transaction context
```

Initial instruction set:

```text
NOP
MOV

LOAD
STORE

ADD
SUB
MUL
DIV
MOD

AND
OR
XOR
NOT
SHL
SHR

EQ
NE
LT
LE
GT
GE

JMP
JZ
JNZ

CALL
RET

PUSH
POP

SLOAD
SSTORE

CALLER
ADDRESS
BALANCE

TRANSFER
CONTRACTCALL

HASH
VERIFY

EMIT

HALT
REVERT
```

Define an explicit binary encoding for every instruction.

Example:

```text
opcode | operands
```

Document the bytecode specification.

VM execution MUST be deterministic across architectures.

Explicitly define:

* integer width
* overflow behavior
* division-by-zero behavior
* memory limits
* stack limits
* call-depth limit
* contract-code size
* storage limits
* invalid opcode behavior

No floating-point instructions.

# Gas

Every instruction has deterministic gas cost.

Expensive operations including storage, hashing, signatures and contract calls cost substantially more than arithmetic.

Execution stops when gas reaches zero.

State changes from reverted or failed execution must be rolled back.

Protect against:

* infinite loops
* memory exhaustion
* recursive contract calls
* storage abuse
* integer-related consensus differences

# Smart Contracts

Contracts are TinyVM bytecode stored on-chain.

Implement:

```text
microchain contract assemble contract.asm
microchain contract disassemble contract.bin
microchain contract deploy contract.bin
microchain contract call ADDRESS METHOD ARGS
```

Create a tiny assembly language.

Example contract:

```text
entry:

    CALLER R1
    SLOAD R2, 0
    ADD R2, R2, 1
    SSTORE 0, R2
    EMIT R2
    HALT
```

Create several example contracts:

```text
counter
key-value store
token
escrow
multisig
```

Do not create a high-level contract compiler initially.

TinyVM assembly is the v1 smart-contract language.

# State and Storage

Do not depend on PostgreSQL, Redis, RocksDB or another external database.

Implement a compact embedded persistent store appropriate for blockchain workloads.

Prefer an append-only architecture with indexes.

Requirements:

* atomic commits
* crash recovery
* checksums
* deterministic state
* block lookup
* transaction lookup
* account lookup
* contract storage

State changes during block execution must support commit/rollback semantics.

# Wallet

Include wallet functionality inside the binary.

Commands:

```text
microchain wallet new
microchain wallet list
microchain wallet balance ADDRESS
microchain send TO AMOUNT
```

Private keys must never be logged.

Provide encrypted key storage using an established cryptographic/KDF implementation rather than designing encryption ourselves.

# RPC

Implement a tiny HTTP JSON API without a heavyweight web framework if practical.

Endpoints should expose:

```text
/status
/block/{height}
/tx/{hash}
/account/{address}
/contract/{address}
/peers
```

RPC transaction submission and contract calls should also be supported.

Apply strict request-size and resource limits.

# Embedded Explorer

Embed a minimal HTML/CSS/vanilla-JavaScript explorer in the executable.

No React, Node, npm or frontend build runtime.

The explorer should display:

```text
chain status
latest blocks
block details
transactions
accounts
contract information
peers
```

Serve it from the node:

```text
http://127.0.0.1:7334/
```

Keep the complete explorer extremely small.

# CLI

One binary must expose:

```text
microchain init
microchain node
microchain status

microchain wallet new
microchain wallet balance

microchain send

microchain block
microchain tx

microchain contract assemble
microchain contract disassemble
microchain contract deploy
microchain contract call

microchain peers
```

Running:

```text
microchain node
```

starts blockchain processing, networking, RPC and the explorer.

# Genesis

Support a human-readable genesis configuration containing:

```text
chain_id
timestamp
initial validators
initial balances
block interval
network parameters
```

The genesis hash uniquely identifies the network.

# Testing

Create extensive unit and integration tests.

Especially fuzz/property-test where practical:

* transaction decoding
* network message decoding
* VM bytecode decoding
* VM execution
* storage recovery

Critical integration test:

1. Start node A.
2. Start node B.
3. Connect them.
4. Submit transaction to A.
5. Produce block.
6. Synchronize B.
7. Verify identical block hash and state root.
8. Deploy TinyVM contract.
9. Call it.
10. Verify identical contract state on both nodes.
11. Restart both nodes.
12. Verify state persists.

# Security rules

Treat everything received over RPC, P2P and contract bytecode as hostile.

Enforce explicit limits everywhere.

Never panic because of malformed external input.

Avoid:

```rust
unwrap()
expect()
```

on externally influenced paths.

Prevent:

* oversized allocations
* malformed transaction attacks
* replay attacks
* VM infinite execution
* stack exhaustion
* call-depth exhaustion
* integer overflow inconsistencies
* path traversal
* RPC resource exhaustion
* invalid state transitions

Consensus-critical operations must never depend on HashMap iteration ordering, local timezone, floating point, platform-dependent behavior or nondeterministic randomness.

# Size discipline

After every major subsystem run:

```text
cargo build --release
```

Measure the final executable.

Maintain:

```text
docs/SIZE.md
```

containing binary size and major dependency decisions.

Reject unnecessary dependencies.

Do not sacrifice correctness or cryptographic security merely to save bytes.

Hard target:

```text
release executable <= 10 MiB
```

# Documentation

Create:

```text
README.md
SPEC.md
docs/
    ARCHITECTURE.md
    PROTOCOL.md
    TINYVM.md
    CONTRACTS.md
    CONSENSUS.md
    STORAGE.md
    SECURITY.md
    SIZE.md
examples/
```

`SPEC.md` is the canonical consensus specification.

Any behavior affecting block hashes, transactions, state transitions, VM execution or consensus must be documented there.

# Development strategy

Do NOT attempt the entire implementation in one giant pass.

Work incrementally:

```text
1. Project skeleton
2. Cryptographic primitives
3. Canonical serialization
4. Transactions
5. Blocks
6. Persistent state
7. Chain/state transition
8. PoA consensus
9. TinyVM specification
10. TinyVM interpreter
11. Gas + rollback
12. Contract deployment
13. Contract calls
14. TCP protocol
15. Peer management
16. Gossip
17. Chain synchronization
18. Wallet
19. RPC
20. Explorer
21. Integration tests
22. Security hardening
23. Fuzz testing
24. Binary-size optimization
```

After EACH stage:

1. compile
2. run tests
3. run clippy
4. inspect dependencies
5. measure release binary
6. update documentation
7. commit working code before proceeding

Never knowingly proceed with failing tests.

# Definition of Done

The project is complete only when I can open two terminals and run approximately:

```text
microchain init
microchain node --validator
```

and on another machine:

```text
microchain node --peer <node1>
```

Then:

```text
microchain wallet new

microchain send <address> 100

microchain contract assemble counter.asm

microchain contract deploy counter.bin

microchain contract call <address> increment
```

Both nodes must independently arrive at exactly the same:

```text
block hash
state root
balances
contract state
```

The node must survive restart without losing committed state.

The explorer must work from a browser.

The final release artifact must remain:

```text
ONE EXECUTABLE
<= 10 MiB
```

Start by writing `SPEC.md` and `docs/ARCHITECTURE.md`.

Then create the smallest compilable skeleton.

Do not generate the whole project speculatively before testing foundations.

Continue autonomously through the stages, fixing compilation errors, failing tests and architectural problems as they arise.

Prioritize in this order:

```text
correctness
determinism
security
simplicity
binary size
performance
features
```

The goal is not to build another feature-heavy blockchain.

The goal is to build the **smallest understandable, auditable, production-capable smart-contract blockchain possible**.
