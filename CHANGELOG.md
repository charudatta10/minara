# Changelog

All notable changes to Minara are documented here.

## [v0.4.1] - 2026-08-14

### Added
- ZK opcodes: on-chain verification of Pedersen commitments and Bulletproofs rangeproofs (64-bit range) via `PEDERSEN_COMMIT` / `ZK_RANGEPROOF` with no trusted setup

### Fixed
- Release workflow now checks out the repository so `RELEASE_NOTES.md` is available
- Release workflow notes step corrected

### Changed
- Docs site updated for the unified web app

## [0.3.0] - 2026-08-13

### Added
- **Unified web app** — a single page with three tabs (Node / Wallet / Explorer), served by both `minara web` (:8080) and the embedded explorer (:7335)
- **Backend switch** — Wallet and Explorer can run against either the embedded browser node (wasm) or a remote RPC node (default `http://127.0.0.1:8732`)
- **In-browser wallet in browser-node mode** — generate/import keys, transfer, deploy and call contracts against the wasm node
- **Browser node RPC shapes** — the wasm node answers `get_status`, `get_block`, `get_account`, `get_contract`, `get_contract_storage`, `get_events`, `get_receipt`, `get_peers` and `submit_signed_transaction` with the same JSON as the native node, via the new `minara_node_rpc` wasm export and the shared `src/rpc_core.rs`
- `get_peers` support in the browser node (lists WebRTC peer heights)
- Explorer server now also handles JSON-RPC on its port, so the page can use it as a backend

### Fixed
- wasm storage `get_block_by_height` / `get_transaction` always returned "Block not found" (row was read as a cell in the JS bridge)
- explorer POST JSON-RPC requests hung indefinitely (BufReader read-ahead swallowed the request body before the raw-socket read)
- repo hygiene: untracked `target/` (2,227 build artifacts) and `web/node_modules/`

### Changed
- Browser-node assets moved from `wasm/` to `web/`; `wasm/` directory removed
- Native binaries now embed the full web app (`index.html`, JS, `minara.wasm`) via `include_bytes!`
- Root README and docs updated for the unified app and both backend modes

### Tests
- `bun test` (web): 12 passing — boots the real `minara.wasm` with sql.js, WebRTC mocks, and RPC-shaped queries
- `cargo test`: 137 passing

## [0.2.1] - 2026-08-13

### Fixed
- Browser node never started: fixed the JS host-memory holder so `minara_js_sql`/`net_send`/`net_recv`/`log` see the wasm memory
- sql.js `exec` now runs the full multi-statement schema (was only running the first statement)
- wasm has no wall clock: added `minara_js_now()` JS import (BigInt seconds) and a feature-gated clock in `chain.rs`
- Panic hook routes Rust panics to `minara_js_log` instead of an unreachable trap

### Added
- Bun test suite (`web/test/`): 11 passing — node boot, genesis, JS↔Rust address parity, signed-tx accept/reject, validator block production, persistence, non-validator behavior, WebRTC offer/answer handshake

## [0.2.0] - 2026-08-13

### Changed
- Persistence moved to SQLite in wasm (sql.js) for the browser node
- Frontend enhanced; client-only (browser) wallet flow

## [0.1.0] - 2026-08-04

### Added
- Initial release: single-binary PoA blockchain with TinyVM, Lua contracts, Ed25519/BLAKE3, SQLite, P2P, explorer, wallet, CLI and JSON-RPC
