import * as w from '../wallet.mjs';
import { blake3 } from '@noble/hashes/blake3.js';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const RPC = process.env.RPC_URL || 'http://127.0.0.1:8732';
const __dirname = dirname(fileURLToPath(import.meta.url));
const counterBin = readFileSync(join(__dirname, '..', '..', 'examples', 'counter.bin'));

function deriveContractAddress(deployer, nonce) {
  const enc = new TextEncoder();
  const prefix = enc.encode('minara:contract:');
  const data = w.concat(prefix, w.hex2buf(deployer), w.u64LE(nonce));
  return w.buf2hex(blake3(data).subarray(0, 20));
}

async function rpc(method, params) {
  const res = await fetch(RPC, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ method, params: params || {} })
  });
  const json = await res.json();
  if (json.error) throw new Error(method + ': ' + json.error);
  return json;
}

async function getBalance(addr) {
  const acc = await rpc('get_account', { address: addr });
  return { balance: acc.balance, nonce: acc.nonce };
}

function assert(cond, msg) {
  if (!cond) {
    console.error('FAIL: ' + msg);
    process.exit(1);
  }
  console.log('ok - ' + msg);
}

async function main() {
  const wallet = await w.newWallet();
  console.log('wallet address:', wallet.address);
  console.log('wallet pubkey :', wallet.pubKeyHex);

  // Fund the fresh wallet using the server-side validator (for test setup only).
  const fund = await rpc('send_transaction', { to: wallet.address, amount: 100000 });
  console.log('funded with tx:', fund.tx_hash);

  const RECIPIENT = '0000000000000000000000000000000000000001';
  const AMOUNT = 7;

  const from0 = await getBalance(wallet.address);
  const to0 = await getBalance(RECIPIENT);
  console.log('sender balance before:', from0.balance, 'recipient before:', to0.balance, 'nonce:', from0.nonce);
  assert(from0.balance === 100000, 'wallet funded with 100000');

  const params = await w.buildSignedTx(wallet.seed, {
    pubKey: wallet.pubKey,
    sender: wallet.address,
    nonce: from0.nonce,
    gasLimit: 21000,
    gasPrice: 1,
    payload: { type: 'transfer', to: RECIPIENT, amount: AMOUNT }
  });

  const res = await rpc('submit_signed_transaction', params);
  console.log('submitted tx_hash:', res.tx_hash, 'block:', res.block_height);
  assert(!!res.tx_hash, 'transaction accepted');

  const from1 = await getBalance(wallet.address);
  const to1 = await getBalance(RECIPIENT);
  console.log('sender after:', from1.balance, 'recipient after:', to1.balance);

  const expectedDebit = AMOUNT + 21000 * 1;
  assert(
    from1.balance === from0.balance - expectedDebit,
    'sender debited by amount+gas (' + expectedDebit + ')'
  );
  assert(to1.balance === to0.balance + AMOUNT, 'recipient credited ' + AMOUNT);

  const receipt = await rpc('get_receipt', { tx_hash: res.tx_hash });
  assert(receipt.status === 1, 'receipt status 1, gas_used ' + receipt.gas_used);

  // Client-signed contract DEPLOY (counter).
  const deployNonce = from1.nonce;
  const contractAddr = deriveContractAddress(wallet.address, deployNonce);
  console.log('expected contract address:', contractAddr);

  const deployParams = await w.buildSignedTx(wallet.seed, {
    pubKey: wallet.pubKey,
    sender: wallet.address,
    nonce: deployNonce,
    gasLimit: 21000,
    gasPrice: 1,
    payload: { type: 'deploy', bytecode: new Uint8Array(counterBin) }
  });
  const deployRes = await rpc('submit_signed_transaction', deployParams);
  console.log('deploy tx:', deployRes.tx_hash, 'block:', deployRes.block_height);
  assert(!!deployRes.tx_hash, 'deploy accepted');

  const deployed = await rpc('get_contract', { address: contractAddr });
  assert(deployed.code_size === counterBin.length, 'contract exists at derived address (code_size ' + deployed.code_size + ')');

  // Client-signed contract CALL (increment).
  const afterDeploy = await getBalance(wallet.address);
  const callParams = await w.buildSignedTx(wallet.seed, {
    pubKey: wallet.pubKey,
    sender: wallet.address,
    nonce: afterDeploy.nonce,
    gasLimit: 21000,
    gasPrice: 1,
    payload: { type: 'call', contract: contractAddr, method: 'increment', args: [] }
  });
  const callRes = await rpc('submit_signed_transaction', callParams);
  console.log('call tx:', callRes.tx_hash, 'block:', callRes.block_height);
  assert(!!callRes.tx_hash, 'contract call accepted');

  const callReceipt = await rpc('get_receipt', { tx_hash: callRes.tx_hash });
  assert(callReceipt.status === 1, 'call receipt status 1');
  assert(callReceipt.gas_used > 0, 'call consumed gas (' + callReceipt.gas_used + ')');
  if (callReceipt.data) {
    const n = parseInt(callReceipt.data.slice(0, 16), 16); // LE u64 of first 8 bytes
    console.log('increment returned:', n);
  }

  console.log('sender balance:', afterDeploy.balance, 'nonce:', afterDeploy.nonce);
  console.log('ALL TESTS PASSED');
}

main().catch((e) => {
  console.error('FAIL: ' + e.message);
  process.exit(1);
});
