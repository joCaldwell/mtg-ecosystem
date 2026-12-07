import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import type { IncomingMessage } from "node:http";
import { Duplex } from "node:stream";
import test from "node:test";
import { acceptWebSocket } from "../server/websocket.ts";

/** A client frame (RFC 6455 §5.2): always masked. */
function frame(opcode: number, payload: Buffer | string, fin = true): Buffer {
  const body = Buffer.from(payload), mask = randomBytes(4);
  const length = body.length < 126 ? Buffer.from([body.length | 0x80]) : Buffer.from([126 | 0x80, body.length >> 8, body.length & 0xff]);
  const masked = Buffer.from(body.map((b, i) => b ^ mask[i & 3]!));
  return Buffer.concat([Buffer.from([(fin ? 0x80 : 0) | opcode]), length, mask, masked]);
}
/** A socket whose peer never reads: writes queue up without draining. */
function peer(maxMessageBytes = 1 << 20) {
  const written: Buffer[] = [];
  const socket = new Duplex({ read() {}, write(chunk, _e, done) { written.push(chunk); if (!stalled) done(); } });
  let stalled = false;
  const req = { method: "GET", httpVersion: "1.1", headers: { upgrade: "websocket", connection: "Upgrade", "sec-websocket-version": "13", "sec-websocket-key": randomBytes(16).toString("base64") } } as unknown as IncomingMessage;
  const messages: string[] = [], closes: number[] = [];
  let frames = 0;
  const ws = acceptWebSocket(req, socket, Buffer.alloc(0), maxMessageBytes, { message: m => messages.push(m), closed: c => closes.push(c), frame: () => { frames++; } })!;
  return { socket, ws, messages, closes, written, frames: () => frames, stall: () => { stalled = true; }, push: (b: Buffer) => socket.push(b) };
}
const tick = () => new Promise(resolve => setImmediate(resolve));

test("fragments are bounded: empty non-final fragments and over-long chains close the connection", async () => {
  const empty = peer();
  for (let i = 0; i < 3; i++) empty.push(frame(i === 0 ? 0x1 : 0x0, "", false));
  await tick();
  assert.deepEqual(empty.closes, [1008]);

  const chain = peer();
  chain.push(frame(0x1, "a", false));
  for (let i = 0; i < 1024; i++) chain.push(frame(0x0, "b", false));
  await tick();
  assert.deepEqual(chain.closes, [1009]);
  assert.equal(chain.messages.length, 0);
});

test("every frame is charged, and a frame split across many chunks is joined once whole", async () => {
  const p = peer();
  const whole = Buffer.concat([frame(0x9, "x"), frame(0x1, "he", false), frame(0x0, "llo"), frame(0x1, "y".repeat(5000))]);
  for (let i = 0; i < whole.length; i += 7) p.push(whole.subarray(i, i + 7));
  await tick();
  assert.deepEqual(p.messages, ["hello", "y".repeat(5000)]);
  assert.equal(p.frames(), 4);
  assert.deepEqual(p.closes, []);
});

test("a peer that never reads is dropped when pongs would grow the send buffer past its bound", async () => {
  const p = peer();
  p.stall();
  const big = "z".repeat(20 * 1024 * 1024);
  assert.equal(p.ws.send(big), true);
  assert.equal(p.ws.send(big), true);
  p.push(frame(0x9, "ping"));
  await tick();
  assert.deepEqual(p.closes, [1008]);
  assert.equal(p.socket.destroyed, true);
  assert.equal(p.ws.open, false);
});
