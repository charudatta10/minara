# Minara web client (`web/`)

The unified Minara front end — **browser node**, **wallet**, and **explorer** in
a single page. Keys are generated and signed entirely in the browser (WebCrypto
Ed25519); the page works against either a remote RPC node or a full in-page node
that runs the same Rust crate compiled to WebAssembly (sqlite-wasm persistence +
WebRTC P2P).

`src/web.rs` (`minara web`, default `:8080`) and `src/explorer.rs` (started by
`minara node`, default `:7335`) both embed and serve this app; the explorer
server also answers JSON-RPC on the same port, so the page auto-defaults to the
same-origin RPC endpoint when it is served from there.

## Quick start

1. Build the wasm module (requires the `wasm32-unknown-unknown` target):

   ```sh
   rustup target add wasm32-unknown-unknown
   cargo build --target wasm32-unknown-unknown --no-default-features --features wasm --release --lib
   ```

2. Copy the artifact into the app bundle (committed so `cargo build` can embed
   it via `include_bytes!`):

   ```sh
   cp target/wasm32-unknown-unknown/release/minara.wasm web/minara.wasm
   ```

3. Run the native node (which serves RPC + the explorer page):

   ```sh
   cargo run -- node --validator
   # Explorer + web client:  http://127.0.0.1:7335/
   # RPC:                    http://127.0.0.1:8732/
   ```

   or serve just the client against any RPC node:

   ```sh
   cargo run -- web
   # http://127.0.0.1:8080/  (point the Backend bar at your RPC URL)
   ```

   WebRTC/IndexedDB need a secure context or localhost.

4. **Node tab** — press **Random** then **Start node** to run the in-page node.
   Link two browsers/tabs with the manual SDP copy/paste under *WebRTC peer
   link*; the validator tab produces a block every 6 seconds and the follower
   re-executes and stores each block, so both chains grow together.

5. **Wallet / Explorer tabs** — pick a backend (the in-page node or a remote
   RPC node) in the *Backend* bar; the wallet signs transfers/calls/deploys with
   your seed and submits them to that backend, and the explorer views
   status/blocks/accounts/events/receipts/peers from it.

## How it works

The wasm cdylib exports a small driver API (`src/wasm/mod.rs`):

| export | purpose |
|--------|---------|
| `minara_alloc` / `minara_dealloc` | linear-memory buffers for host↔Rust data |
| `minara_node_init(req, len)` | init the node (`{"seed_hex": "<64 hex>", "is_validator": true}`) |
| `minara_node_submit_tx(req, len)` | submit a signed tx (same JSON as RPC `submit_signed_transaction`) |
| `minara_node_rpc(req, len, out, cap)` | RPC-style queries (same methods/shapes as the native JSON-RPC) |
| `minara_node_pump(out, cap)` | process inbound P2P frames, produce blocks, write status JSON |
| `minara_node_status(out, cap)` | write current status JSON |

And imports from a JS import module named `minara`:

| import | purpose |
|--------|---------|
| `minara_js_sql(req, req_len, out, out_cap)` | sqlite-wasm persistence bridge |
| `minara_js_net_send(data, len)` | enqueue one outbound wire frame for all peers |
| `minara_js_net_recv(out, cap)` | pop one inbound wire frame (0 = none) |
| `minara_js_log(ptr, len)` | route a Rust log line to the console |
| `minara_js_now() -> u64` | unix seconds — `wasm32-unknown-unknown` has no wall clock |

The JS glue lives in `web/js/`:

- `sqlite.mjs` — the `minara_js_sql` bridge over **sql.js** (SQLite compiled to
  wasm). Parameters and results use a tiny tagged protocol: numbers as
  `["u", n]` / `["i", n]`, strings as `["s", s]`, blobs as `["b", "<hex>"]`,
  NULL as `null`. The whole database is snapshotted to IndexedDB with
  `db.export()` on a timer. The bridge shape is identical for
  `@sqlite.org/sqlite-wasm` + OPFS if you prefer that backend.
- `webrtc.mjs` — `minara_js_net_send` / `minara_js_net_recv` / `minara_js_log`
  over a WebRTC data channel. One data-channel message = one wire frame
  (`src/proto.rs`). Signaling is manual SDP copy/paste so no backend is needed.
- `wallet.mjs` — the client-only Ed25519 wallet (`newWallet`, `importWallet`,
  `buildSignedTx`, `deriveAddress`).
- `index.html` — the host page that wires it all together.

The read-only RPC handlers are shared between the native server and the wasm
driver in `src/rpc_core.rs`, so both backends answer `get_status`, `get_block`,
`get_account`, `get_contract`, `get_contract_storage`, `get_events`,
`get_receipt`, and `get_peers` with identical response shapes.

Because `SecretKey::generate()` returns zeros on wasm (no OS RNG), the host page
supplies the seed from `crypto.getRandomValues` in the init JSON. Never reuse a
browser-generated key for mainnet assets.

## Testing

The wasm node and the WebRTC transport are covered by a Bun test suite that
loads the real `web/minara.wasm` (sql.js + a mocked `RTCPeerConnection`):

```sh
cd web
npm install          # dev deps: sql.js, @noble/hashes
bun test
```

`test/node.test.mjs` boots the compiled wasm in-process and drives
`minara_node_init` / `minara_node_submit_tx` / `minara_node_rpc` /
`minara_node_pump` against a real sql.js database, asserting genesis creation,
address derivation parity with the JS wallet, tx acceptance/rejection, validator
block production (6s interval), and persistence across restart.
`test/offer.test.mjs` verifies the manual SDP offer/answer handshake and the net
send/recv frame queue with a fake `RTCPeerConnection`.

The end-to-end contract flow (fund → transfer → deploy → call) runs against a
native node:

```sh
minara node --validator
cd web
RPC_URL=http://127.0.0.1:8732 npm run e2e
```

## Notes and limitations

- Values passed to sqlite-wasm go through JS numbers, so quantities must stay
  below `2^53` (fits the demo balances/nonces; fine until Minara does huge
  values).
- Two validators on the same IndexedDB can race at the same height — the
  simple `accept_block` logic has no fork choice. The demo pairs one validator
  with non-validator followers.
- The wasm node is a self-contained full node: it re-executes every peer block
  locally, so no trust in the counterparty is required.
