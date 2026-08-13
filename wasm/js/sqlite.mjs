// sqlite-wasm persistence bridge for the Minara browser node.
//
// Implements the `minara` import `minara_js_sql` expected by
// `minara::state::wasm_storage`:
//
//   req:  JSON {op: "exec"|"query", sql, params: [[type, value], ...]}
//   out:  JSON written by JS  (exec: {"ok":true}, query: {"ok":true, "rows": [...]})
//   ret:  >=0 bytes written, -1 bridge error, -N required capacity
//
// This demo uses sql.js (SQLite compiled to WebAssembly, synchronous API).
// The whole database is snapshotted into IndexedDB via `db.export()`; the same
// bridge shape works with `@sqlite.org/sqlite-wasm` + OPFS if you prefer.

import initSqlJs from 'sql.js';

const SQLITE_VERSION = '1.10.3';
const WASM_URL = `https://cdn.jsdelivr.net/npm/sql.js@${SQLITE_VERSION}/dist/sql-wasm.wasm`;
const DB_KEY = 'minara-node-sqljs';

const enc = new TextEncoder();
const dec = new TextDecoder();

let SQL = null;

async function initSql() {
  if (!SQL) {
    const isNode = typeof process !== 'undefined' && process.versions && process.versions.node;
    SQL = await initSqlJs(
      isNode
        ? {}
        : {
            locateFile: (f) =>
              f.endsWith('.wasm')
                ? WASM_URL
                : `https://esm.sh/sql.js@${SQLITE_VERSION}/dist/${f}`,
          },
    );
  }
  return SQL;
}

export function hexEncode(bytes) {
  let out = '';
  for (const b of bytes) out += b.toString(16).padStart(2, '0');
  return out;
}

export function hexDecode(hex) {
  if (typeof hex !== 'string' || hex.length % 2 !== 0) return null;
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) {
    const v = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
    if (Number.isNaN(v)) return null;
    out[i] = v;
  }
  return out;
}

function encodeCell(v) {
  if (v === null || v === undefined) return null;
  if (typeof v === 'number') return Number.isInteger(v) ? ['u', v] : ['f', v];
  if (typeof v === 'bigint') return ['u', Number(v)];
  if (typeof v === 'string') return ['s', v];
  if (v instanceof Uint8Array) return ['b', hexEncode(v)];
  if (v instanceof ArrayBuffer) return ['b', hexEncode(new Uint8Array(v))];
  return ['s', String(v)];
}

function toBind(params) {
  return (params || []).map(([t, v]) => {
    switch (t) {
      case 'u':
      case 'i':
      case 's':
        return v;
      case 'b':
        return hexDecode(v);
      case 'n':
        return null;
      default:
        return v;
    }
  });
}

export function openDatabase(existing) {
  return existing ? new SQL.Database(existing) : new SQL.Database();
}

export function createSqlBridge(wasmExports, db) {
  const memory = () => wasmExports.memory;

  return function minara_js_sql(reqPtr, reqLen, outPtr, outCap) {
    try {
      const req = JSON.parse(dec.decode(new Uint8Array(memory().buffer, reqPtr, reqLen)));
      const bind = toBind(req.params || []);
      let resp;
      if (req.op === 'query') {
        const result = db.exec(req.sql, bind);
        const rows = result.length ? result[0].values : [];
        resp = JSON.stringify({ ok: true, rows: rows.map((r) => r.map(encodeCell)) });
      } else {
        db.exec(req.sql, bind);
        resp = JSON.stringify({ ok: true });
      }
      const out = enc.encode(resp);
      if (out.length > outCap) return -out.length;
      new Uint8Array(memory().buffer, outPtr, out.length).set(out);
      return out.length;
    } catch (e) {
      console.error('[minara-sql]', e);
      return -1;
    }
  };
}

export async function loadDatabase() {
  await initSql();
  const data = await new Promise((resolve) => {
    const req = indexedDB.open(DB_KEY, 1);
    req.onupgradeneeded = () => req.result.createObjectStore('db');
    req.onsuccess = () => {
      const tx = req.result.transaction('db', 'readonly');
      const get = tx.objectStore('db').get('snapshot');
      get.onsuccess = () => resolve(get.result instanceof Uint8Array ? get.result : null);
      get.onerror = () => resolve(null);
      tx.oncomplete = () => req.result.close();
    };
    req.onerror = () => resolve(null);
  });
  return data;
}

export async function persistDatabase(db) {
  const bytes = db.export();
  await new Promise((resolve) => {
    const req = indexedDB.open(DB_KEY, 1);
    req.onupgradeneeded = () => req.result.createObjectStore('db');
    req.onsuccess = () => {
      const tx = req.result.transaction('db', 'readwrite');
      tx.objectStore('db').put(bytes, 'snapshot');
      tx.oncomplete = () => {
        req.result.close();
        resolve();
      };
      tx.onerror = () => resolve();
    };
    req.onerror = () => resolve();
  });
}
