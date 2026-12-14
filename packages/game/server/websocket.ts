// Minimal server side of RFC 6455 (https://www.rfc-editor.org/rfc/rfc6455)
// for the self-hosted server relay: text messages only, no extensions or
// subprotocols, a bounded message size and a bounded send buffer. Node has a
// WebSocket client but no server, and the relay needs nothing more than this.
import { createHash } from "node:crypto";
import type { IncomingMessage } from "node:http";
import type { Duplex } from "node:stream";

// §1.3: the fixed GUID the accept value is derived from.
const GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const SEND_BUFFER = 32 * 1024 * 1024;
/** Fragments one message may span; empty non-final fragments are refused. */
const MAX_FRAGMENTS = 1024;
export interface WebSocketPeer {
  send(text: string): boolean;
  close(code: number, reason?: string): void;
  readonly open: boolean;
}
export interface WebSocketHandlers {
  message(text: string): void;
  closed(code: number): void;
  /** Called for every inbound frame, control and continuation frames
   * included, before its payload is read; it may close the peer to refuse it. */
  frame?(control: boolean): void;
}

/** Rejects a handshake before upgrading: the socket gets a plain HTTP reply. */
export function refuseUpgrade(socket: Duplex, status: string, headers = ""): void {
  socket.end(`HTTP/1.1 ${status}\r\nConnection: close\r\nContent-Length: 0\r\n${headers}\r\n`);
}

/** §4.2.1 opening handshake checks, then §4.2.2 response. Returns null after
 * refusing an invalid handshake. */
export function acceptWebSocket(req: IncomingMessage, socket: Duplex, head: Buffer, maxMessageBytes: number, handlers: WebSocketHandlers): WebSocketPeer | null {
  const token = (name: string, value: string) => (req.headers[name] ?? "").toString().toLowerCase().split(",").some(v => v.trim() === value);
  const key = req.headers["sec-websocket-key"];
  if (req.method !== "GET" || req.httpVersion !== "1.1" || !token("upgrade", "websocket") || !token("connection", "upgrade")
    || typeof key !== "string" || Buffer.from(key, "base64").length !== 16) { refuseUpgrade(socket, "400 Bad Request"); return null; }
  if (req.headers["sec-websocket-version"] !== "13") { refuseUpgrade(socket, "426 Upgrade Required", "Sec-WebSocket-Version: 13\r\n"); return null; }
  const accept = createHash("sha1").update(key + GUID).digest("base64");
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  return frames(socket, head, maxMessageBytes, handlers);
}

function frames(socket: Duplex, head: Buffer, maxMessageBytes: number, handlers: WebSocketHandlers): WebSocketPeer {
  let buffer = head, open = true, closing = false, finished = false;
  // Chunks wait in a list until a whole frame (or header) can be read, so a
  // large frame is joined once rather than copied on every chunk.
  let waiting: Buffer[] = [], waitingBytes = 0, need = 2;
  let message: Buffer[] | null = null, messageBytes = 0;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const finish = (code: number) => {
    if (finished) return;
    finished = true; open = false;
    handlers.closed(code);
  };
  const write = (opcode: number, payload: Buffer) => {
    if (socket.destroyed || !socket.writable) return false;
    // A peer that stops reading cannot grow our memory without bound, whatever
    // we were sending it (pongs included).
    if (socket.writableLength > SEND_BUFFER) { closing = true; open = false; socket.destroy(); finish(1008); return false; }
    // §5.2: server frames are never masked.
    const length = payload.length;
    const header = length < 126 ? Buffer.from([0x80 | opcode, length])
      : length < 65_536 ? Buffer.from([0x80 | opcode, 126, length >> 8, length & 0xff])
      : Buffer.concat([Buffer.from([0x80 | opcode, 127]), (() => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(length)); return b; })()]);
    socket.write(Buffer.concat([header, payload]));
    return true;
  };
  // §7.1.2: start the closing handshake, then end the TCP connection.
  const close = (code: number, reason = "") => {
    if (!closing) {
      closing = true; open = false;
      const body = Buffer.alloc(2); body.writeUInt16BE(code);
      write(0x8, Buffer.concat([body, Buffer.from(reason.slice(0, 120))]));
      socket.end();
      const timer = setTimeout(() => socket.destroy(), 5_000); timer.unref();
    }
    finish(code);
  };
  const fail = (code: number) => { close(code); buffer = Buffer.alloc(0); waiting = []; waitingBytes = 0; };
  const parse = () => {
    need = 2;
    while (!closing && buffer.length >= 2) {
      const first = buffer[0]!, second = buffer[1]!;
      const fin = (first & 0x80) !== 0, opcode = first & 0x0f;
      // §5.2: no extension was negotiated, so RSV bits must be clear. §5.1:
      // a client must mask every frame.
      if ((first & 0x70) !== 0 || (second & 0x80) === 0) return fail(1002);
      let length = second & 0x7f, offset = 2;
      if (length === 126) { if (buffer.length < 4) { need = 4; return; } length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) {
        if (buffer.length < 10) { need = 10; return; }
        const long = buffer.readBigUInt64BE(2);
        if (long > BigInt(maxMessageBytes)) return fail(1009);
        length = Number(long); offset = 10;
      }
      const control = opcode >= 0x8;
      // §5.5: control frames are unfragmented and at most 125 bytes.
      if (control && (!fin || length > 125)) return fail(1002);
      if (!control && messageBytes + length > maxMessageBytes) return fail(1009);
      if (buffer.length < offset + 4 + length) { need = offset + 4 + length; return; }
      handlers.frame?.(control);
      if (closing) return;
      const mask = buffer.subarray(offset, offset + 4);
      const payload = Buffer.from(buffer.subarray(offset + 4, offset + 4 + length));
      for (let i = 0; i < payload.length; i++) payload[i]! ^= mask[i & 3]!;
      buffer = buffer.subarray(offset + 4 + length);
      if (opcode === 0x8) return close(1000);
      if (opcode === 0x9) { write(0xa, payload); if (closing) return; continue; }
      if (opcode === 0xa) continue;
      // §5.4: a continuation needs a started message; a new one needs none.
      if (opcode === 0x0 ? message === null : opcode === 0x1 ? message !== null : true) return fail(opcode === 0x2 ? 1003 : 1002);
      if (!fin && length === 0) return fail(1008);
      (message ??= []).push(payload); messageBytes += length;
      if (message.length > MAX_FRAGMENTS) return fail(1009);
      if (!fin) continue;
      const bytes = Buffer.concat(message); message = null; messageBytes = 0;
      let text: string;
      // §8.1: invalid UTF-8 in a text message fails the connection.
      try { text = decoder.decode(bytes); } catch { return fail(1007); }
      handlers.message(text);
    }
  };
  socket.on("data", (chunk: Buffer) => {
    if (closing) return;
    waiting.push(chunk); waitingBytes += chunk.length;
    if (buffer.length + waitingBytes < need) return;
    buffer = Buffer.concat([buffer, ...waiting]); waiting = []; waitingBytes = 0;
    try { parse(); } catch { fail(1011); }
  });
  socket.on("close", () => finish(1006));
  socket.on("end", () => { if (!closing) close(1000); });
  queueMicrotask(() => { try { parse(); } catch { fail(1011); } });
  return {
    get open() { return open && !socket.destroyed; },
    send(text) {
      if (!open) return false;
      return write(0x1, Buffer.from(text, "utf8"));
    },
    close,
  };
}
