## Minara v0.3.0

Minara v0.3.0 ships a **unified web app**: one page with Node, Wallet and Explorer tabs, and a backend switch so the wallet/explorer can run against either a full Minara node compiled to wasm (running entirely in the browser, SQLite included) or a remote RPC node.

### What's new

- **Unified UI** — Node + Wallet + Explorer in one page, served by both `minara web` (:8080) and the embedded explorer (:7335)
- **Switchable backend** — the page's Wallet and Explorer work against the in-browser wasm node *or* any reachable RPC node (`http://127.0.0.1:8732` default)
- **Browser-node RPC** — the wasm node now answers the same JSON-RPC method shapes as the native node (`get_status`, `get_block`, `get_account`, `get_contract`, `get_contract_storage`, `get_events`, `get_receipt`, `get_peers`, `submit_signed_transaction`) via a shared `src/rpc_core.rs`
- **In-browser wallet** — generate/import keys, transfer, deploy and call contracts straight against the browser node

### Fixes

- wasm storage block/transaction lookups always returned "Block not found" — fixed (row vs cell bug in the JS↔SQLite bridge)
- explorer POST JSON-RPC requests hung — fixed (request body was swallowed by the header reader)

### Artifacts

- `minara-0.3.0-x86_64-unknown-linux-gnu` — Linux x86_64
- `minara-0.3.0-x86_64-apple-darwin` — macOS x86_64
- `minara-0.3.0-x86_64-pc-windows-msvc.exe` — Windows x86_64
- `minara-0.3.0-x86_64-pc-windows-gnu.exe` — Windows x86_64 (GNU)
- `minara-0.3.0-web.zip` — the full web app (open `index.html`, or serve with `minara web` / the node's embedded explorer)

### Try it

```bash
# terminal 1 — devnet (RPC on :8732, explorer on :7335)
./minara dev

# terminal 2 — web app (browser node / wallet / explorer)
./minara web

# or just open the explorer that ships with the node
http://127.0.0.1:7335/
```

See [CHANGELOG.md](CHANGELOG.md) and [web/README.md](web/README.md) for details.
