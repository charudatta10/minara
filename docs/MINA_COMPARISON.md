# Mina Protocol vs Minara

A feature-by-feature comparison of [Mina Protocol](https://github.com/MinaProtocol/mina)
(a succinct Layer-1 blockchain) and Minara (this project), based on the official Mina
docs and the local Minara implementation.

Sources: `https://github.com/MinaProtocol/mina`, `https://docs.minaprotocol.com/`
(welcome, `/mina-protocol`, `/proof-of-stake`, `/block-producers`, `/snark-workers`,
`/zkapps/zkapp-development-frameworks`), `https://minaprotocol.com/lightweight-blockchain`,
and the Minara `SPEC.md`.

## 1. Design goal

| | Mina | Minara |
|---|---|---|
| Pitch | Layer-1 with a **constant-size (~22 KB) blockchain** via recursive zk-SNARKs — nodes discard history and keep only proofs | Tiny, self-contained, "one binary" PoA chain — full history in SQLite, runs anywhere incl. a browser (wasm) |

Both are minimal-at-heart, but opposite philosophies: Mina **compresses away** the chain
to stay light; Minara **embeds** the whole chain + VM + node + UI in ~307 KB of wasm /
a single binary.

## 2. Consensus

| | Mina | Minara |
|---|---|---|
| Type | Proof-of-Stake (Ouroboros Praos, extended for succinct blockchains) | Proof-of-Authority |
| Leader selection | **VRF lottery** — output must beat a threshold proportional to stake (from epoch-2 ledger). Secret, so nobody can target the next producer; short-range forks resolved by longest-chain | **Deterministic**: `BLAKE3(height \|\| timestamp) mod validator_count` — one fixed proposer per height |
| Stake | Delegation supported, funds not locked, **no slashing** | N/A (no staking) |
| Block production | Producer picks txns + **purchases SNARK work** (fee transfers to SNARK workers) | Proposer picks mempool txns, signs block |
| Finality | Longest valid chain via transition frontier | Longest valid chain, reject height ≤ current |

Mina's PoS is more complex because the SNARK must *prove* the VRF was won (an "epoch
ledger optimization"). Minara's PoA is trivially verifiable, which is why it compiles to
~307 KB of wasm.

## 3. Chain size / storage

- **Mina**: constant ~22 KB state — blockchain SNARK + SNARKed ledger; nodes never store
  full history; transactions are also SNARKed (binary-merge tree) so nodes can skip
  replaying them.
- **Minara**: full chain in SQLite — blocks, state, receipts, events, contract storage.
  Nothing is pruned.

## 4. Smart contracts (the biggest divergence)

| | Mina | Minara |
|---|---|---|
| Language | **TypeScript** via o1js (zkApp developers write TS; computation runs locally) | **Lua** — `function`-based contracts compiled to TinyVM bytecode (`minara contract compile-lua`) |
| Execution model | **Off-chain**: users compute a proof locally, only the proof + account updates go on-chain | **On-chain**: TinyVM executes bytecode in the node / browser node |
| VM | zkVM (proofs compiled to SNARK constraints) | Register VM: 32×64-bit regs, 64 KiB memory, 44 opcodes, 1,024-deep stack, call depth 16, gas-metered |
| Privacy | Optional zero-knowledge privacy (verifiable credentials) | None (everything transparent) — but see **ZK opcodes** in §6 |
| Composability | AccountUpdates — transactions are trees of account updates; composable, concurrent via actions/reducers | `CALL`/`CONTRACTCALL` opcodes, max depth 16 |
| Storage | Ledger state + Merkle-rooted **off-chain storage** (actions/events) | String-key contract storage (`SLOAD`/`SSTORE`), events via `EMIT` |

Mina's off-chain execution is what makes ZK cheap; Minara's on-chain VM is what makes it
portable and testable in a browser.

## 5. Account model

| | Mina | Minara |
|---|---|---|
| Identity | Public key + **token id** (an account per token) | 20-byte address = `BLAKE3(pubkey)[0..20]` |
| State | Balance, nonce, permissions (13 types), zkApp state fields, actions/events, time-locks | `{address, nonce, balance, code_hash, storage_root}` |
| Tokens | **Native custom tokens** at protocol level (`TokenContract`, mint/burn/send, token owner) | Single native token; no custom tokens |
| Permissions | Fine-grained (13 permission types per account; authorizers: proof/signature/none) | None — a contract is executable by anyone |
| Time-locks | Yes (time-locked accounts) | No |

## 6. Crypto

| | Mina | Minara |
|---|---|---|
| Hashing | Poseidon + Pedersen commitments (SNARK-friendly) | BLAKE3 |
| Signatures | Schnorr / ECDSA-style (SNARK-friendly) | Ed25519 (RFC 8032) |
| ZK | Recursive zk-SNARKs (Pickles) — the whole point | **Bulletproofs fragment**: on-chain Pedersen commitments + 64-bit rangeproofs (`PEDERSEN_COMMIT` 0x82, `ZK_RANGEPROOF` 0x83). No trusted setup, no pairings, discrete-log only |

Minara's choice of BLAKE3/Ed25519 gives it WebCrypto-in-browser signing that is
byte-identical to the CLI — Mina cannot use those primitives because they do not constrain
well. Its ZK story is deliberately smaller than Mina's: no recursive SNARK compression, no
SNARKed ledger. Instead TinyVM can *verify* Bulletproofs directly on-chain — proof
generation happens off-chain in the wallet, verification is a 64-bit range check against a
Pedersen commitment. Bulletproofs' inner-product argument is the same technique the
commitment component of Mina's Kimchi prover relies on, so Minara now mirrors a real
fragment of Mina's ZK stack. Verification uses a deterministic BLAKE3-seeded RNG for the
batching challenge, keeping it reproducible and wasm-safe (no OS entropy needed).

## 7. Network & node roles

| | Mina | Minara |
|---|---|---|
| Roles | Block producers **and** separate **SNARK workers** + coordinators (permissionless compute marketplace, "snarketplace") | Single role: validator or full node |
| Transport | libp2p-style P2P | Raw TCP (`length[4]\|type[1]\|payload`) + **WebRTC** for browser nodes |
| API | GraphQL | JSON-RPC over HTTP with CORS (`get_status`, `get_block`, `submit_signed_transaction`, …) |

Minara's `submit_signed_transaction` matches Mina's ethos of client-side signing: the node
only ever verifies, never holds keys.

## 8. What Minara could borrow from Mina

- **Custom tokens / permissions** — the account model is the cheapest thing to extend
  (`storage_root`/`code_hash` already exist).
- **Events-as-actions** append-only pattern for cheaper indexing.
- **Stake delegation** if PoA ever grows a permissioned → staked model.
- **Merkle-proof sync** (`GetHeaders`/`GetBlock` already exist) to light-client a portion
  of history.

## 9. What Mina does that Minara deliberately doesn't

Everything SNARK: the 22 KB chain, ZK privacy, off-chain execution, SNARK marketplace,
recursive proof composition. None of it survives a ~307 KB wasm budget. Minara instead
embeds the *smallest real ZK fragment* — Bulletproofs rangeproof verification — as plain VM
opcodes, so contracts can check ZK claims (range of a committed value) on-chain without
balance-level privacy or proof compression.

## Summary

Mina is a ZK-proof-compressed PoS Layer-1 with TypeScript/off-chain smart contracts;
Minara is a PoA single-binary chain with an on-chain Lua VM and a browser-embedded node.
They share "keep it tiny" as a goal and "client signs, node verifies" as a principle, but
diverge on everything cryptographic.
