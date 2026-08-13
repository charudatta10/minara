import { test, beforeAll, expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import initSqlJs from 'sql.js';
import { createSqlBridge } from '../js/sqlite.mjs';
import { MinaraTransport } from '../js/webrtc.mjs';
import { importWallet, buildSignedTx } from '../wallet.mjs';

const SEED = 'a'.repeat(64);
const OTHER_SEED = 'b'.repeat(64);
const RECIPIENT = '11'.repeat(20);
const INITIAL_BALANCE = 1_000_000_000;
const GAS_LIMIT = 21000;
const GAS_PRICE = 1;

let SQL;
beforeAll(async () => {
  SQL = await initSqlJs();
});

async function boot(db, seedHex, isValidator = true) {
  const refs = { memory: null };
  const sqlBridge = createSqlBridge(refs, db);
  const transport = new MinaraTransport(refs);
  const imports = transport.imports(sqlBridge);
  const bytes = readFileSync(new URL('../minara.wasm', import.meta.url));
  const result = await WebAssembly.instantiate(bytes, imports);
  refs.memory = result.instance.exports.memory;
  return result.instance.exports;
}

function alloc(exports, str) {
  const bytes = new TextEncoder().encode(str);
  const ptr = exports.minara_alloc(bytes.length);
  new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
}

function callJson(exports, fn, obj) {
  const [ptr, len] = alloc(exports, JSON.stringify(obj));
  const ret = fn(ptr, len);
  exports.minara_dealloc(ptr, len);
  return ret;
}

function readOut(exports, fn) {
  const cap = 65536;
  const ptr = exports.minara_alloc(cap);
  const ret = fn(ptr, cap);
  expect(ret >= 0, `export call failed (ret=${ret})`).toBe(true);
  const text = new TextDecoder().decode(new Uint8Array(exports.memory.buffer, ptr, ret));
  exports.minara_dealloc(ptr, cap);
  return text;
}

function status(exports) {
  return JSON.parse(readOut(exports, exports.minara_node_status));
}

function rpc(ex, obj) {
  return JSON.parse(
    readOut(ex, (outPtr, cap) => {
      const [reqPtr, reqLen] = alloc(ex, JSON.stringify(obj));
      const ret = ex.minara_node_rpc(reqPtr, reqLen, outPtr, cap);
      ex.minara_dealloc(reqPtr, reqLen);
      return ret;
    }),
  );
}

test('boot: init creates genesis, reports account matching the JS wallet', async () => {
  const db = new SQL.Database();
  const ex = await boot(db, SEED);

  expect(callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: true })).toBe(0);

  const s = status(ex);
  expect(s.chain_id).toBe(1);
  expect(s.height).toBe(0);
  expect(s.accounts).toBe(1);
  expect(s.is_validator).toBe(true);
  expect(s.account.nonce).toBe(0);
  expect(s.account.balance).toBe(INITIAL_BALANCE);

  const w = await importWallet(SEED);
  expect(s.account.address).toBe(w.address);
});

test('boot: invalid seed is rejected cleanly (no crash)', async () => {
  const db = new SQL.Database();
  const ex = await boot(db, SEED);
  expect(callJson(ex, ex.minara_node_init, { seed_hex: 'zz', is_validator: true })).toBe(-1);
  expect(status(ex).height ?? 0).toBe(0);
});

test('boot: re-initializing an existing chain succeeds', async () => {
  const db = new SQL.Database();
  const ex = await boot(db, SEED);
  callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: true });
  expect(callJson(ex, ex.minara_node_init, { seed_hex: OTHER_SEED, is_validator: true })).toBe(0);
  expect(status(ex).height).toBe(0);
});

test('tx: signed transfer is accepted, bad nonce is rejected', async () => {
  const db = new SQL.Database();
  const ex = await boot(db, SEED);
  callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: true });

  const w = await importWallet(SEED);
  const tx = await buildSignedTx(w.seed, {
    pubKey: w.pubKey,
    sender: w.address,
    nonce: 0,
    gasLimit: GAS_LIMIT,
    gasPrice: GAS_PRICE,
    payload: { type: 'transfer', to: RECIPIENT, amount: 10 },
  });

  expect(callJson(ex, ex.minara_node_submit_tx, tx)).toBe(0);

  const s = status(ex);
  expect(s.account.nonce).toBe(1);
  expect(s.account.balance).toBe(INITIAL_BALANCE - 10 - GAS_LIMIT * GAS_PRICE);

  const bad = { ...tx, nonce: 7 };
  expect(callJson(ex, ex.minara_node_submit_tx, bad)).toBe(-1);
});

test('rpc: minara_node_rpc serves RPC-shaped queries + signed tx submit', async () => {
  const db = new SQL.Database();
  const ex = await boot(db, SEED);
  callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: true });

  const w = await importWallet(SEED);

  const st = rpc(ex, { method: 'get_status', params: {} });
  expect(st.chain_id).toBe(1);
  expect(st.height).toBe(0);
  expect(st.accounts).toBe(1);
  expect(st.validators).toBe(1);

  const acc = rpc(ex, { method: 'get_account', params: { address: w.address } });
  expect(acc.address).toBe(w.address);
  expect(acc.balance).toBe(INITIAL_BALANCE);

  const block = rpc(ex, { method: 'get_block', params: { height: 0 } });
  expect(block.height).toBe(0);
  expect(block.transactions).toBe(0);

  const peers = rpc(ex, { method: 'get_peers', params: {} });
  expect(Array.isArray(peers.peers)).toBe(true);

  const tx = await buildSignedTx(w.seed, {
    pubKey: w.pubKey,
    sender: w.address,
    nonce: 0,
    gasLimit: GAS_LIMIT,
    gasPrice: GAS_PRICE,
    payload: { type: 'transfer', to: RECIPIENT, amount: 10 },
  });
  const sub = rpc(ex, { method: 'submit_signed_transaction', params: tx });
  expect(sub.queued).toBe(true);
  expect(sub.tx_hash).toBeTruthy();
  const s2 = status(ex);
  expect(s2.account.nonce).toBe(1);

  const bad = rpc(ex, { method: 'nonsense', params: {} });
  expect(bad.error).toContain('Unknown method');
});

test(
  'pump: validator produces a block and it persists across restart',
  { timeout: 20000 },
  async () => {
    const db = new SQL.Database();
    const ex = await boot(db, SEED);
    callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: true });
    expect(status(ex).height).toBe(0);

    await new Promise((r) => setTimeout(r, 6500)); // BLOCK_INTERVAL = 6s

    const afterPump = JSON.parse(readOut(ex, ex.minara_node_pump));
    expect(afterPump.height >= 1).toBe(true);

    const ex2 = await boot(db, SEED);
    callJson(ex2, ex2.minara_node_init, { seed_hex: SEED, is_validator: true });
    expect(status(ex2).height).toBe(afterPump.height);
  },
);

test(
  'node: non-validator does not produce blocks',
  { timeout: 20000 },
  async () => {
    const db = new SQL.Database();
    const ex = await boot(db, SEED, false);
    callJson(ex, ex.minara_node_init, { seed_hex: SEED, is_validator: false });
    await new Promise((r) => setTimeout(r, 6500));
    const afterPump = JSON.parse(readOut(ex, ex.minara_node_pump));
    expect(afterPump.height).toBe(0);
  },
);
