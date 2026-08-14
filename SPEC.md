# Minara Chain Specification

This is the canonical consensus specification for Minara.

Any behavior affecting block hashes, transactions, state transitions, VM execution, or consensus must be documented here.

## 1. Cryptographic Primitives

### Hashing
- Algorithm: BLAKE3 (via `blake3` crate)
- Hash output: 32 bytes
- All hashes are computed over canonical binary representations

### Signatures
- Algorithm: Ed25519 (via `ed25519-dalek` v2)
- Secret key: 32 bytes
- Public key: 32 bytes
- Signature: 64 bytes

### Addresses
- Derived as `BLAKE3(public_key)[0..20]` — the first 20 bytes of the BLAKE3 hash of the 32-byte Ed25519 public key
- Hex-encoded, 40 characters
- The all-zero address (`0x0000…0000`) is reserved as the zero address

## 2. Account Model

Each account is identified by its 20-byte address.

Account state:

```
address       [20 bytes]
nonce         [u64 LE]
balance       [u64 LE]
code_hash     [32 bytes]   — zero if no contract
storage_root  [32 bytes]   — zero if no contract
```

## 3. Transactions

### Transaction Structure

```
version       [u8]          — currently 1
sender        [20 bytes]    — address
pubkey        [32 bytes]    — sender's Ed25519 public key
nonce         [u64 LE]
gas_limit     [u64 LE]
gas_price     [u64 LE]
payload       [variable]
signature     [64 bytes]    — Ed25519 signature over signing_data
```

### Payload Types

| Type | ID | Encoding |
|------|----|----------|
| Transfer | 0 | `to[20] \| amount[u64 LE]` |
| ContractDeploy | 1 | `bytecode_len[u32 LE] \| bytecode[bytecode_len]` |
| ContractCall | 2 | `contract[20] \| method_len[u32 LE] \| method[method_len] \| args_count[u32 LE] \| (arg_len[u32 LE] \| arg[arg_len]) × args_count` |

### Signing Data

The signed message consists of (in order):

```
version[1] + sender[20] + pubkey[32] + nonce[8] + gas_limit[8] + gas_price[8] + payload[variable]
```

### Transaction Hash

`BLAKE3(to_canonical_bytes(tx))` where `to_canonical_bytes` = signing_data + signature.

### Validation Rules

1. `gas_limit >= 21,000` (MIN_GAS_LIMIT)
2. `gas_limit <= 30,000,000` (MAX_GAS_LIMIT)
3. `gas_price > 0`
4. Canonical byte representation `<= 65,536` bytes (MAX_TX_SIZE)
5. `nonce == account.nonce` (sequential nonce protection)
6. Sufficient balance to cover `gas_limit * gas_price + transfer_amount`
7. Ed25519 signature verification against `tx.pubkey`

## 4. Blocks

### Block Header

```
version           [u8]            — currently 1
height            [u64 LE]
previous_hash     [32 bytes]
state_root        [32 bytes]
transaction_root  [32 bytes]
timestamp         [u64 LE]        — unix seconds, must be > 0
validator         [20 bytes]      — address of proposing validator
```

### Transaction Root

Merkle root: `BLAKE3(concat(sorted_tx_hashes))` where `sorted_tx_hashes` are the BLAKE3 hashes of all transactions in the block, sorted lexicographically by hash bytes.

### Block Hash

`BLAKE3(to_canonical_bytes(block))` — hash of the full block (header + serialized transactions).

### Block Validation Rules

1. `version == 1`
2. `height == expected_height`
3. `previous_hash == expected_previous_hash`
4. `validator` must be in the active validator set
5. Transaction count `<= MAX_TRANSACTIONS_PER_BLOCK`
6. Block hash must match recomputed hash
7. Transaction root must match recomputed root
8. `timestamp > 0`

## 5. State Transitions

When a block is applied:

1. Verify block against validation rules
2. For each transaction in order:
   a. Validate transaction
   b. Deduct `gas_limit * gas_price` from sender balance
   c. Execute payload:
      - **Transfer**: Deduct `amount` from sender, add to recipient
      - **ContractDeploy**: Store bytecode, set code_hash
      - **ContractCall**: Execute VM code, apply state changes
   d. Refund unused gas: `(gas_limit - gas_used) * gas_price` to sender
   e. Increment sender nonce
3. Update state_root
4. Update block hash

## 6. Consensus (Proof-of-Authority)

### Validator Set

- Validators are identified by their 20-byte address
- Initial validator set is defined in genesis
- Validators must sign blocks with their Ed25519 key

### Proposer Selection

Deterministic: `proposer_index = BLAKE3(height || timestamp) mod validator_count`

The validator at the computed index is the sole block proposer for that height.

### Block Production

1. Proposer selects pending transactions from the mempool
2. Proposer creates a block with the selected transactions
3. Proposer signs the block
4. Block is broadcast to all peers

### Fork Selection

- Always follow the canonical chain (longest valid chain)
- Reject blocks that don't extend the current chain tip
- Reject duplicate block hashes
- Reject blocks with height <= current height

### Chain ID

Every network has a unique `chain_id` (u64) embedded in genesis. Nodes reject messages from mismatched chain IDs.

## 7. TinyVM Specification

### Registers

32 general-purpose 64-bit registers: R0–R31

Four registers are reserved for the call ABI:

- `R12`: scratch / string-heap pointer (`REG_SP`)
- `R13`: method selector
- `R14`: argument count
- `R15`: return value

The remaining 28 registers (R0–R11, R16–R31) are free for code generation.

### Memory

- Bounded byte-addressable memory, zero-filled
- Maximum size: 64 KiB
- Memory operations: LOAD (read 8 bytes at offset), STORE (write 8 bytes at offset)
- Reserved layout:
  - `0x000` – SLOAD scratch area (storage lookup results)
  - `0x400` – entry arguments (length-prefixed string refs)
  - `0x2000` – string-heap / scratch base (`REG_SP`)
  - `0xFFFF` (top) – context strings (addresses) written downward

### Stack

- Operand stack for PUSH/POP
- Maximum depth: 1,024 entries
- 64-bit values

### Gas

Every instruction has a deterministic gas cost:

| Category | Cost |
|----------|------|
| NOP, HALT, REVERT | 1 |
| MOV, LOAD, STORE, PUSH, POP | 3 |
| Arithmetic (ADD, SUB, MUL, DIV, MOD) | 3 |
| Bitwise (AND, OR, XOR, NOT, SHL, SHR) | 3 |
| Comparison (EQ, NE, LT, LE, GT, GE) | 3 |
| Control flow (JMP, JZ, JNZ) | 8 |
| CALL, RET | 10 |
| Storage (SLOAD, SSTORE) | 200 / 5,000 |
| System (CALLER, ADDRESS, BALANCE) | 10 |
| TRANSFER, CONTRACTCALL | 1,000 |
| HASH, VERIFY | 50 / 100 |
| PEDERSEN_COMMIT | 5,000 |
| ZK_RANGEPROOF | 50,000 |
| EMIT | 50 |

Memory expansion cost: `words^2 / 512` (words = ceil(new_size / 32))

### Call Depth

Maximum call depth: 16

### Integer Semantics

- All integers are 64-bit signed (i64) in registers
- Overflow/underflow: wrapping arithmetic for ADD, SUB, MUL
- Division by zero: REVERT
- Modulo by zero: REVERT

### Bytecode Encoding

```
opcode[1] + operands[variable]
```

Operand encoding:
- Register: `0x80 | register_index` (1 byte)
- Immediate: `0x00` + value[i64 LE] (9 bytes total)

### Opcodes

| Opcode | Hex | Operands | Description |
|--------|-----|----------|-------------|
| NOP | 0x00 | — | No operation |
| MOV | 0x01 | dst_reg, src_reg/imm | Move value |
| LOAD | 0x02 | dst_reg, offset_reg | Load 8 bytes from memory |
| STORE | 0x03 | src_reg, offset_reg | Store 8 bytes to memory |
| ADD | 0x04 | dst, a, b | dst = a + b |
| SUB | 0x05 | dst, a, b | dst = a - b |
| MUL | 0x06 | dst, a, b | dst = a * b |
| DIV | 0x07 | dst, a, b | dst = a / b (REVERT if b == 0) |
| MOD | 0x08 | dst, a, b | dst = a % b (REVERT if b == 0) |
| AND | 0x09 | dst, a, b | dst = a & b |
| OR | 0x0A | dst, a, b | dst = a \| b |
| XOR | 0x0B | dst, a, b | dst = a ^ b |
| NOT | 0x0C | dst, a | dst = ~a |
| SHL | 0x0D | dst, a, b | dst = a << b |
| SHR | 0x0E | dst, a, b | dst = a >> b |
| EQ | 0x10 | dst, a, b | dst = (a == b) ? 1 : 0 |
| NE | 0x11 | dst, a, b | dst = (a != b) ? 1 : 0 |
| LT | 0x12 | dst, a, b | dst = (a < b) ? 1 : 0 |
| LE | 0x13 | dst, a, b | dst = (a <= b) ? 1 : 0 |
| GT | 0x14 | dst, a, b | dst = (a > b) ? 1 : 0 |
| GE | 0x15 | dst, a, b | dst = (a >= b) ? 1 : 0 |
| JMP | 0x20 | target_imm | Unconditional jump |
| JZ | 0x21 | cond_reg, target_imm | Jump if zero |
| JNZ | 0x22 | cond_reg, target_imm | Jump if not zero |
| CALL | 0x30 | dst_reg, argc_imm, target_imm | Call contract method (args via entry-args table) |
| RET | 0x31 | — | Return from call |
| PUSH | 0x40 | value_reg/imm | Push to stack |
| POP | 0x41 | dst_reg | Pop from stack |
| SLOAD | 0x50 | dst_reg, ref_reg | Load storage value for string-ref key; copy to memory offset 0, dst = len |
| SSTORE | 0x51 | key_ref, value_ref | Store string-ref value at string-ref key |
| SDELETE | 0x52 | key_ref | Delete string-ref key from contract storage |
| CALLER | 0x60 | dst_reg | Get caller address (hex string ref) |
| ADDRESS | 0x61 | dst_reg | Get contract address (hex string ref) |
| BALANCE | 0x62 | dst_reg | Get contract balance |
| TRANSFER | 0x70 | to_reg, amount_imm | Transfer native tokens from caller |
| CONTRACTCALL | 0x71 | addr_reg, value_reg, gas_reg | Call another contract |
| HASH | 0x80 | dst_reg, off_imm, len_imm | BLAKE3 hash of memory range |
| VERIFY | 0x81 | dst_reg, key_reg, sig_reg | Ed25519 verify |
| PEDERSEN_COMMIT | 0x82 | dst_reg, value_imm/reg, blinding_ref | Pedersen commitment (32 bytes) written as string ref, offset → dst |
| ZK_RANGEPROOF | 0x83 | dst_reg, commitment_ref, proof_ref | Bulletproofs verify (64-bit range): 1 if valid, 0 otherwise; invalid ref lengths REVERT |
| EMIT | 0x90 | off_imm, len_imm | Emit event with memory range as payload |
| MEMCOPY | 0x93 | dst_imm, src_imm, len_imm | Copy memory range |
| HALT | 0xF0 | — | Stop execution |
| REVERT | 0xF1 | — | Revert execution |

### String References

Strings are passed as length-prefixed references in memory: `u64 LE length` followed by the
payload bytes, 8-byte aligned. Instructions that take a "ref" operand read the length and
payload at the given offset.

### Entry Arguments

On contract entry, arguments are written as length-prefixed string refs starting at offset
`ENTRY_ARGS_BASE` (1024). Each argument is `len[u64 LE] | payload`, packed consecutively.
Register `R14` holds the argument count. The method prologue reads each ref and advances its
scratch pointer past the argument table.

### Zero-Knowledge Primitives

Minara ships a small Bulletproofs fragment for on-chain zero-knowledge verification. Unlike
SNARKs it needs no trusted setup and no pairing-friendly curves — only discrete-log
assumptions over the Ristretto group.

- Pedersen commitment: `C = value * B + blinding * B_blinding`, 32 bytes. Hiding (given
  unknown blinding) and binding. `PEDERSEN_COMMIT` writes the committed bytes as a string ref.
- Rangeproof: proves a committed value lies in `[0, 2^64)`. `ZK_RANGEPROOF` verifies a proof
  against a 32-byte commitment and writes `1`/`0` to `dst`.
- Proofs are generated off-chain (wallet/CLI) via the same `crypto::zk` module; only
  verification runs on-chain.
- Verification uses a deterministic BLAKE3-seeded RNG for the verifier's batching challenge,
  so it is reproducible and works without an OS entropy source (the wasm browser node).
- Wire format: commitment is 32 bytes, proofs are ~672 bytes.

## 8. Networking Protocol

### Binary Message Format

```
length[4 LE] | message_type[1] | payload[length - 1]
```

Maximum message size: 1 MiB

### Message Types

| Type | ID | Payload |
|------|----|---------|
| Hello | 0x01 | chain_id[u64 LE], version[u32 LE], best_height[u64 LE], addr[20] |
| Ping | 0x02 | timestamp[u64 LE] |
| Pong | 0x03 | timestamp[u64 LE] |
| Status | 0x04 | chain_id[u64 LE], height[u64 LE], hash[32] |
| GetBlock | 0x10 | height[u64 LE] |
| Block | 0x11 | block data (length-prefixed) |
| GetHeaders | 0x12 | start_height[u64 LE], count[u32 LE] |
| Headers | 0x13 | count[u32 LE] + headers |
| Tx | 0x20 | transaction data (length-prefixed) |
| Peers | 0x30 | count[u32 LE] + addresses |

### Handshake

1. Node opens TCP connection
2. Sends Hello message
3. Expects Hello response
4. Expects Status message
5. Peer is added on successful handshake

### Transaction Gossip

- New transactions are broadcast to all connected peers
- Peers forward transactions they haven't seen
- Duplicate transactions are dropped

### Block Gossip

- New blocks are broadcast to all connected peers
- Peers validate and extend their chain

### JSON-RPC API

Nodes expose an HTTP JSON-RPC-style API (`POST`, `Content-Type: application/json`,
CORS enabled). Request body: `{"method": "...", "params": {...}}`.

| Method | Params | Description |
|--------|--------|-------------|
| `get_status` | — | chain_id, height, tip_hash, validators, accounts |
| `get_block` | `height` | block header |
| `get_account` | `address` | balance, nonce |
| `get_contract` | `address` | code_size, code_hash |
| `get_contract_storage` | `address` | key/value hex entries |
| `get_events` | `height`? | events (all blocks if height omitted) |
| `get_receipt` | `tx_hash` | block_height, status, gas_used, data |
| `get_peers` | — | peer list |
| `call_contract` | `address`, `method`, `args` | local call using node wallet |
| `send_transaction` | `to`, `amount` | server-signed transfer |
| `submit_signed_transaction` | signed tx | verify + apply + produce block |

`submit_signed_transaction` accepts a fully client-signed transaction so nodes never
need to hold client keys. Payload types: `transfer` (`to`, `amount`), `deploy`
(`bytecode` hex), `call` (`contract`, `method`, `args[]`). The node rejects any
transaction where `sender != blake3(pubkey)[0..20]` and any transaction whose Ed25519
signature does not verify against `signing_data` (§5).

## 9. Gas Economics

- Gas is paid in native tokens
- `gas_limit * gas_price` is deducted from sender at transaction start
- Unused gas is refunded after execution
- Gas price is set by the transaction sender (must be > 0)
- No gas limit inheritance (each transaction has its own gas budget)

## 10. Genesis

Genesis block contains:
- `chain_id`: unique network identifier (u64)
- `timestamp`: genesis block creation time
- `initial_validators`: list of validator addresses
- `initial_balances`: map of address to initial balance
- `block_interval`: target seconds between blocks
