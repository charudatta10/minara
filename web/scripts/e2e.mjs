import * as w from '../wallet.mjs';

const RPC = process.env.RPC_URL || 'http://127.0.0.1:8732';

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

  const from0 = await getBalance(wallet.address);
  console.log('sender balance before:', from0.balance, 'nonce:', from0.nonce);
  assert(from0.balance === 100000, 'wallet funded with 100000');

  const RECIPIENT = '0000000000000000000000000000000000000001';
  const AMOUNT = 7;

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
  assert(to1.balance === AMOUNT, 'recipient credited ' + AMOUNT);

  const receipt = await rpc('get_receipt', { tx_hash: res.tx_hash });
  assert(receipt.status === 1, 'receipt status 1, gas_used ' + receipt.gas_used);

  // Also submit a signed contract call against the genesis-deployed greet? Use empty to keep portable:
  console.log('sender balance:', from1.balance, 'nonce:', from1.nonce);
  console.log('ALL TESTS PASSED');
}

main().catch((e) => {
  console.error('FAIL: ' + e.message);
  process.exit(1);
});
