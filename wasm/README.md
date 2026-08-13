# Minara in-browser node (`wasm/`)

Run the full Minara node — TinyVM, consensus, and state — inside a browser.
Persistence uses **sqlite-wasm** (bridged through JS) and P2P uses **WebRTC**
data channels instead of raw TCP. The same Rust crate produces both the native
binary and the browser module via Cargo features.

## Quick start

1. Build the wasm module (requires the `wasm32-unknown-unknown` target):

   ```sh
   rustup target add wasm32-unknown-unknown
   cargo build --target wasm32-unknown-unknown --no-default-features --features wasm --release --lib
   ```

2. Copy the artifact next to the demo page:

   ```sh
   cp target/wasm32-unknown-unknown/release/minara.wasm wasm/minara.wasm
   ```

3. Serve `wasm/` over HTTP (WebRTC/IndexedDB need a secure context or
   localhost) and open it in two browsers/tabs:

   ```sh
   python3 -m http.server 8080 --directory wasm
   ```

   or with the native `minara web` explorer server:

   ```sh
   cargo run -- web
   ```

4. In each tab press **Random** then **Start node**. Link the two nodes with the
   manual SDP copy/paste under *WebRTC peer link*. The validator tab produces a
   block every 6 seconds; the other node re-executes and stores each block, so
   both chains grow together. Use *Send transaction* to sign a transfer with
   `web/wallet.mjs` and push it into the node.

## How it works

The wasm cdylib exports a small driver API (`src/wasm/mod.rs`):

| export | purpose |
|--------|---------|
| `minara_alloc` / `minara_dealloc` | linear-memory buffers for host↔Rust data |
| `minara_node_init(req, len)` | init the node (`{"seed_hex": "<64 hex>", "is_validator": true}`) |
| `minara_node_submit_tx(req, len)` | submit a signed tx (same JSON as RPC `submit_signed_transaction`) |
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

The JS glue lives in `wasm/js/`:

- `sqlite.mjs` — the `minara_js_sql` bridge over **sql.js** (SQLite compiled to
  wasm). Parameters and results use a tiny tagged protocol: numbers as
  `["u", n]` / `["i", n]`, strings as `["s", s]`, blobs as `["b", "<hex>"]`,
  NULL as `null`. The whole database is snapshotted to IndexedDB with
  `db.export()` on a timer. The bridge shape is identical for
  `@sqlite.org/sqlite-wasm` + OPFS if you prefer that backend.
- `webrtc.mjs` — `minara_js_net_send` / `minara_js_net_recv` / `minara_js_log`
  over a WebRTC data channel. One data-channel message = one wire frame
  (`src/proto.rs`). Signaling is manual SDP copy/paste so no backend is needed.
- `index.html` — the host page that wires it together.

Because `SecretKey::generate()` returns zeros on wasm (no OS RNG), the host page
supplies the seed from `crypto.getRandomValues` in the init JSON. Never reuse a
browser-generated key for mainnet assets.

## Testing

The wasm node and the WebRTC transport are covered by a Bun test suite that
loads the real `minara.wasm` (sql.js + a mocked `RTCPeerConnection`):

```sh
cd wasm
npm install          # dev deps: bun script, sql.js, @noble/hashes
bun test
```

`test/node.test.mjs` boots the compiled wasm in-process and drives
`minara_node_init` / `minara_node_submit_tx` / `minara_node_pump` against a real
sql.js database, asserting genesis creation, address derivation parity with the
JS wallet, tx acceptance/rejection, validator block production (6s interval),
and persistence across restart. `test/offer.test.mjs` verifies the manual SDP
offer/answer handshake and the net send/recv frame queue with a fake
`RTCPeerConnection`.

## Notes and limitations

- Values passed to sqlite-wasm go through JS numbers, so quantities must stay
  below `2^53` (fits the demo balances/nonces; fine until Minara does huge
  values).
- Two validators on the same IndexedDB can race at the same height — the
  simple `accept_block` logic has no fork choice. The demo pairs one validator
  with non-validator followers.
- The wasm node is a self-contained full node: it re-executes every peer block
  locally, so no trust in the counterparty is required.
