import { blake3 } from '@noble/hashes/blake3.js';

export const TX_VERSION = 1;

const ALGO = { name: 'Ed25519' };

export function randomSeed() {
  const seed = new Uint8Array(32);
  crypto.getRandomValues(seed);
  return seed;
}

export function buf2hex(buf) {
  return Array.from(buf, (b) => b.toString(16).padStart(2, '0')).join('');
}

export function hex2buf(hex) {
  if (hex.length % 2 !== 0) throw new Error('Invalid hex');
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

export async function derivePubKey(seed) {
  const key = await crypto.subtle.importKey('raw', seed, ALGO, true, ['sign']);
  const pub = new Uint8Array(await crypto.subtle.exportKey('raw', key));
  return { key, pubKey: pub };
}

export function deriveAddress(pubKey) {
  return buf2hex(blake3(pubKey).subarray(0, 20));
}

export function u64LE(n) {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, BigInt(n), true);
  return out;
}

export function u32LE(n) {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, n >>> 0, true);
  return out;
}

export function concat(...parts) {
  const total = parts.reduce((n, p) => n + p.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.length;
  }
  return out;
}

const encoder = new TextEncoder();

function header(version, sender, pubKey, nonce, gasLimit, gasPrice) {
  return concat(
    Uint8Array.of(version),
    hex2buf(sender),
    pubKey,
    u64LE(nonce),
    u64LE(gasLimit),
    u64LE(gasPrice)
  );
}

export function transferSigningData({ sender, pubKey, nonce, to, amount, gasLimit, gasPrice }) {
  return concat(
    header(TX_VERSION, sender, pubKey, nonce, gasLimit, gasPrice),
    Uint8Array.of(0),
    hex2buf(to),
    u64LE(amount)
  );
}

export function deploySigningData({ sender, pubKey, nonce, bytecode, gasLimit, gasPrice }) {
  return concat(
    header(TX_VERSION, sender, pubKey, nonce, gasLimit, gasPrice),
    Uint8Array.of(1),
    u32LE(bytecode.length),
    bytecode
  );
}

export function callSigningData({ sender, pubKey, nonce, contract, method, args, gasLimit, gasPrice }) {
  const methodBytes = encoder.encode(method);
  const argParts = [];
  for (const a of args) {
    const ab = encoder.encode(a);
    argParts.push(u32LE(ab.length), ab);
  }
  return concat(
    header(TX_VERSION, sender, pubKey, nonce, gasLimit, gasPrice),
    Uint8Array.of(2),
    hex2buf(contract),
    u32LE(methodBytes.length),
    methodBytes,
    u32LE(args.length),
    ...argParts
  );
}

export async function signTx(seed, signingData) {
  const { key } = await derivePubKey(seed);
  const sig = new Uint8Array(await crypto.subtle.sign(ALGO, key, signingData));
  return buf2hex(sig);
}

export async function buildSignedTx(seed, { pubKey, sender, nonce, gasLimit, gasPrice, payload }) {
  let signingData;
  let payloadJson;
  switch (payload.type) {
    case 'transfer':
      signingData = transferSigningData({ sender, pubKey, nonce, to: payload.to, amount: payload.amount, gasLimit, gasPrice });
      payloadJson = { type: 'transfer', to: payload.to, amount: payload.amount };
      break;
    case 'deploy':
      signingData = deploySigningData({ sender, pubKey, nonce, bytecode: payload.bytecode, gasLimit, gasPrice });
      payloadJson = { type: 'deploy', bytecode: buf2hex(payload.bytecode) };
      break;
    case 'call':
      signingData = callSigningData({ sender, pubKey, nonce, contract: payload.contract, method: payload.method, args: payload.args, gasLimit, gasPrice });
      payloadJson = { type: 'call', contract: payload.contract, method: payload.method, args: payload.args };
      break;
    default:
      throw new Error('Unknown payload type');
  }
  const signature = await signTx(seed, signingData);
  return {
    version: TX_VERSION,
    sender,
    pubkey: buf2hex(pubKey),
    nonce,
    gas_limit: gasLimit,
    gas_price: gasPrice,
    payload: payloadJson,
    signature
  };
}

export async function newWallet() {
  const seed = randomSeed();
  const { pubKey } = await derivePubKey(seed);
  return {
    seed,
    seedHex: buf2hex(seed),
    pubKey,
    pubKeyHex: buf2hex(pubKey),
    address: deriveAddress(pubKey)
  };
}

export async function importWallet(seedHex) {
  const seed = hex2buf(seedHex);
  const { pubKey } = await derivePubKey(seed);
  return {
    seed,
    seedHex: buf2hex(seed),
    pubKey,
    pubKeyHex: buf2hex(pubKey),
    address: deriveAddress(pubKey)
  };
}
