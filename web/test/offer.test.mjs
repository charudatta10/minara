import { test, expect } from 'bun:test';
import { MinaraTransport } from '../js/webrtc.mjs';

class FakeRTCDataChannel {
  constructor(label) {
    this.label = label;
    this.binaryType = '';
    this.readyState = 'connecting';
    this.sent = [];
    this._onopen = null;
    this._onmessage = null;
    this._onclose = null;
  }
  set onopen(fn) { this._onopen = fn; }
  get onopen() { return this._onopen; }
  set onmessage(fn) { this._onmessage = fn; }
  get onmessage() { return this._onmessage; }
  set onclose(fn) { this._onclose = fn; }
  get onclose() { return this._onclose; }
  open() { this.readyState = 'open'; if (this._onopen) this._onopen(); }
  send(data) { this.sent.push(data); }
  emitMessage(data) { if (this._onmessage) this._onmessage({ data }); }
}

class FakeRTCPeerConnection {
  static instances = [];
  constructor(config) {
    this.config = config;
    this.localDescription = null;
    this.remoteDescription = null;
    this.createdChannels = [];
    this._ondatachannel = null;
    FakeRTCPeerConnection.instances.push(this);
  }
  set ondatachannel(fn) { this._ondatachannel = fn; }
  get ondatachannel() { return this._ondatachannel; }
  createDataChannel(label) {
    const ch = new FakeRTCDataChannel(label);
    this.createdChannels.push(ch);
    return ch;
  }
  async createOffer() { return { type: 'offer', sdp: 'v=0 fake-offer' }; }
  async createAnswer() { return { type: 'answer', sdp: 'v=0 fake-answer' }; }
  async setLocalDescription(desc) { this.localDescription = desc; }
  async setRemoteDescription(desc) { this.remoteDescription = desc; }
}

globalThis.RTCPeerConnection = FakeRTCPeerConnection;

function freshTransport() {
  const memory = { buffer: new ArrayBuffer(4096) };
  return { t: new MinaraTransport({ memory }), memory };
}

test('createOffer: creates a data channel and returns SDP', async () => {
  const { t } = freshTransport();
  const sdp = await t.createOffer();
  expect(sdp).toBe('v=0 fake-offer');
  const pc = FakeRTCPeerConnection.instances[FakeRTCPeerConnection.instances.length - 1];
  expect(pc.createdChannels[0].label).toBe('minara');
  expect(pc.localDescription.sdp).toBe('v=0 fake-offer');
  expect(pc.localDescription.type).toBe('offer');
});

test('acceptOffer: returns an answer and wires up the inbound channel', async () => {
  const { t } = freshTransport();
  const sdp = await t.acceptOffer('v=0 fake-offer');
  expect(sdp).toBe('v=0 fake-answer');
  const pc = FakeRTCPeerConnection.instances[FakeRTCPeerConnection.instances.length - 1];
  expect(pc.remoteDescription.type).toBe('offer');

  const channel = new FakeRTCDataChannel('minara');
  pc.ondatachannel({ channel });
  channel.open();
  expect(t.channels.length).toBe(1);
});

test('acceptAnswer: completes the handshake on the offerer side', async () => {
  const { t } = freshTransport();
  await t.createOffer();
  const pc = FakeRTCPeerConnection.instances[FakeRTCPeerConnection.instances.length - 1];
  await t.acceptAnswer('v=0 fake-answer');
  expect(pc.remoteDescription.type).toBe('answer');
  expect(pc.remoteDescription.sdp).toBe('v=0 fake-answer');
});

test('net roundtrip: send broadcasts to open channels, recv pops inbound frames', async () => {
  const { t, memory } = freshTransport();
  await t.createOffer();
  const channel = FakeRTCPeerConnection.instances[FakeRTCPeerConnection.instances.length - 1].createdChannels[0];
  channel.open();
  expect(t.channels.length).toBe(1);

  const payload = [1, 2, 3, 4, 5];
  new Uint8Array(memory.buffer, 8, payload.length).set(payload);
  expect(t.send(8, payload.length)).toBe(0);
  expect(channel.sent.length).toBe(1);
  expect([...channel.sent[0]]).toEqual(payload);

  channel.emitMessage(new Uint8Array([9, 9, 9]).buffer);
  const ret = t.recv(0, 16);
  expect(ret).toBe(3);
  expect([...new Uint8Array(memory.buffer, 0, ret)]).toEqual([9, 9, 9]);
  expect(t.recv(0, 16)).toBe(0);
});

test('send: frames queue when no channel is open yet, flush on connect', async () => {
  const { t, memory } = freshTransport();
  new Uint8Array(memory.buffer, 0, 2).set([7, 7]);
  t.send(0, 2);

  await t.createOffer();
  const channel = FakeRTCPeerConnection.instances[FakeRTCPeerConnection.instances.length - 1].createdChannels[0];
  expect(channel.sent.length).toBe(0);
  channel.open();
  expect(channel.sent.length).toBe(1);
  expect([...channel.sent[0]]).toEqual([7, 7]);
});
