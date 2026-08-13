// WebRTC data-channel transport for the Minara browser node.
//
// Implements the `minara` imports minara_js_net_send / minara_js_net_recv /
// minara_js_log expected by `minara::wasm`:
//
//   minara_js_net_send(dataPtr, len) -> 0
//   minara_js_net_recv(outPtr, cap) -> >=0 bytes read (0 = nothing), -N capacity
//   minara_js_log(ptr, len) -> 0
//
// Signaling is manual: two browsers exchange SDP by copy/paste, so no
// signaling server is needed. Each data-channel message is one protocol frame.

const LOG_PREFIX = '[minara]';

export class MinaraTransport {
  constructor(wasmExports, { onLog = () => {} } = {}) {
    this.exports = wasmExports;
    this.onLog = onLog;
    this.outbound = [];
    this.inbound = [];
    this.channels = [];
    this.pc = null;
  }

  imports(dbBridge) {
    const self = this;
    return {
      minara: {
        minara_js_sql: dbBridge,
        minara_js_net_send: (p, l) => self.send(p, l),
        minara_js_net_recv: (p, c) => self.recv(p, c),
        minara_js_log: (p, l) => self.log(p, l),
        minara_js_now: () => BigInt(Math.floor(Date.now() / 1000)),
      },
    };
  }

  connect(force) {
    if (this.pc && !force) return this.pc;
    const pc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] });
    this.pc = pc;
    pc.onicecandidate = (e) => {
      if (e.candidate) this._emit('candidate', e.candidate);
    };
    pc.ondatachannel = (e) => this._addChannel(e.channel);
    return pc;
  }

  _addChannel(channel) {
    channel.binaryType = 'arraybuffer';
    channel.onopen = () => {
      this.channels.push(channel);
      this._flush();
      this._emit('peer', true);
    };
    channel.onclose = () => {
      this.channels = this.channels.filter((c) => c !== channel);
      this._emit('peer', false);
    };
    channel.onmessage = (e) => {
      const buf = e.data instanceof ArrayBuffer ? new Uint8Array(e.data) : new TextEncoder().encode(String(e.data));
      this.inbound.push(buf);
    };
  }

  _emit(name, value) {
    if (this.onEvent) this.onEvent(name, value);
  }

  _flush() {
    const channels = [...this.channels];
    for (const frame of this.outbound) {
      for (const ch of channels) if (ch.readyState === 'open') ch.send(frame);
    }
    this.outbound.length = 0;
  }

  async createOffer() {
    const pc = this.connect();
    const channel = pc.createDataChannel('minara');
    this._addChannel(channel);
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    return offer.sdp;
  }

  async acceptOffer(offerSdp) {
    const pc = this.connect();
    await pc.setRemoteDescription({ type: 'offer', sdp: offerSdp });
    const answer = await pc.createAnswer();
    await pc.setLocalDescription(answer);
    return answer.sdp;
  }

  async acceptAnswer(answerSdp) {
    const pc = this.connect();
    await pc.setRemoteDescription({ type: 'answer', sdp: answerSdp });
  }

  // --- minara imports -------------------------------------------------------

  send(dataPtr, len) {
    const frame = new Uint8Array(this.exports.memory.buffer.slice(dataPtr, dataPtr + len));
    const open = this.channels.filter((c) => c.readyState === 'open');
    if (open.length) for (const ch of open) ch.send(frame);
    else this.outbound.push(frame);
    return 0;
  }

  recv(outPtr, cap) {
    if (!this.inbound.length) return 0;
    const frame = this.inbound.shift();
    if (frame.length > cap) return -frame.length;
    new Uint8Array(this.exports.memory.buffer, outPtr, frame.length).set(frame);
    return frame.length;
  }

  log(ptr, len) {
    const text = new TextDecoder().decode(new Uint8Array(this.exports.memory.buffer, ptr, len));
    const line = `${LOG_PREFIX} ${text}`;
    console.log(line);
    this.onLog(line);
    return 0;
  }
}
