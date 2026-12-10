import { ProtocolError } from './validation.ts';
import { strictJSON } from './strict-json.ts';
export class HttpError extends Error {
  readonly status: number;
  constructor(status: number) { super(`Game server returned HTTP ${status}`); this.name = 'HttpError'; this.status = status; }
}
export class TransportError extends Error {
  constructor() { super('Game server request failed; outcome may be unknown'); this.name = 'TransportError'; }
}
export function aborted(): Error { const error = new Error('Request aborted; outcome may be unknown'); error.name = 'AbortError'; return error; }
/** Shared bounded raw response boundary. No retry or session policy. */
export async function requestJSON(fetcher: typeof fetch, url: string, init: RequestInit, maximumBytes: number, signal?: AbortSignal): Promise<{value:unknown;bytes:Uint8Array}> {
  if (signal?.aborted) throw aborted();
  let response: Response;
  try { response = await fetcher(url, { ...init, ...(signal === undefined ? {} : {signal}), redirect:'error', credentials:'omit', cache:'no-store', referrerPolicy:'no-referrer' }); }
  catch { if (signal?.aborted) throw aborted(); throw new TransportError(); }
  const reject = async (error: Error): Promise<never> => { await response.body?.cancel().catch(()=>{}); throw error; };
  if (response.redirected) return reject(new ProtocolError('Unexpected redirected response'));
  if (!response.ok) return reject(new HttpError(response.status));
  if (!/^application\/json(?:\s*;|$)/i.test(response.headers.get('content-type') ?? '')) return reject(new ProtocolError('Expected JSON response'));
  const declared = Number(response.headers.get('content-length'));
  if (Number.isFinite(declared) && declared > maximumBytes) return reject(new ProtocolError('Response body exceeds limit'));
  const reader=response.body?.getReader();
  if (!reader) throw new ProtocolError('Missing JSON response body');
  let size=0; const chunks:Uint8Array[]=[];
  try {
    for (;;) {
      if (signal?.aborted) throw aborted();
      // A rejected body read is a transport failure, even after valid headers.
      // Decoding/schema errors from a completed body remain protocol failures.
      let result: ReadableStreamReadResult<Uint8Array>;
      try { result=await reader.read(); } catch { throw new TransportError(); }
      if (result.done) break;
      size+=result.value.byteLength; if (size>maximumBytes) throw new ProtocolError('Response body exceeds limit'); chunks.push(result.value);
    }
    const bytes=new Uint8Array(size); let offset=0;
    for (const chunk of chunks) { bytes.set(chunk,offset); offset+=chunk.length; }
    const text=new TextDecoder('utf-8',{fatal:true}).decode(bytes);
    return {value:strictJSON(text),bytes};
  } catch(error) {
    await reader.cancel().catch(()=>{});
    if(signal?.aborted) throw aborted();
    if(error instanceof ProtocolError || error instanceof TransportError) throw error;
    throw new ProtocolError('Invalid JSON response');
  } finally {reader.releaseLock();}
}
/** Hosts send a comment at least every 15 s, so a stream silent this long has dropped. */
const EVENT_SILENCE_MS = 45_000;
/** Server-sent events (https://html.spec.whatwg.org/multipage/server-sent-events.html#event-stream-interpretation):
 * each event's `data` as strict JSON, until the host ends the stream.
 * Comments and other fields are ignored; one event is bounded like a response. */
export async function* requestEvents(fetcher: typeof fetch, url: string, init: RequestInit, maximumBytes: number, signal?: AbortSignal): AsyncGenerator<unknown, void, void> {
  if (signal?.aborted) throw aborted();
  const silence = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const heard = () => { clearTimeout(timer); timer = setTimeout(() => silence.abort(), EVENT_SILENCE_MS); };
  const live = signal === undefined ? silence.signal : AbortSignal.any([signal, silence.signal]);
  heard();
  let reader: ReadableStreamDefaultReader<Uint8Array> | undefined;
  try {
    let response: Response;
    try { response = await fetcher(url, { ...init, signal: live, redirect:'error', credentials:'omit', cache:'no-store', referrerPolicy:'no-referrer' }); }
    catch { if (signal?.aborted) throw aborted(); throw new TransportError(); }
    const reject = async (error: Error): Promise<never> => { await response.body?.cancel().catch(()=>{}); throw error; };
    if (response.redirected) return reject(new ProtocolError('Unexpected redirected response'));
    if (!response.ok) return reject(new HttpError(response.status));
    if (!/^text\/event-stream(?:\s*;|$)/i.test(response.headers.get('content-type') ?? '')) return reject(new ProtocolError('Expected an event stream'));
    reader=response.body?.getReader();
    if (!reader) throw new ProtocolError('Missing event stream body');
    const decoder=new TextDecoder('utf-8',{fatal:true});
    let buffer='', data: string[] = [];
    try {
      for (;;) {
        if (signal?.aborted) throw aborted();
        // A rejected body read is a transport failure (the stream dropped).
        let result: ReadableStreamReadResult<Uint8Array>;
        try { result=await reader.read(); } catch { throw new TransportError(); }
        if (result.done) return;
        heard();
        buffer+=decoder.decode(result.value,{stream:true});
        // Lines end in LF or CRLF; the hosts never send a lone CR.
        for (let end; (end=buffer.indexOf('\n'))>=0;) {
          const line=buffer.slice(0,end).replace(/\r$/,'');
          buffer=buffer.slice(end+1);
          if (line==='') {
            if (data.length) { const text=data.join('\n'); data=[]; yield strictJSON(text); }
          } else if (line==='data' || line.startsWith('data:')) data.push(line.slice(5).replace(/^ /,''));
        }
        if (buffer.length+data.reduce((size,line)=>size+line.length,0)>maximumBytes) throw new ProtocolError('Event exceeds limit');
      }
    } catch(error) {
      if(signal?.aborted) throw aborted();
      if(error instanceof ProtocolError || error instanceof TransportError) throw error;
      throw new ProtocolError('Invalid event stream');
    }
  } finally {
    clearTimeout(timer);
    if (reader) { await reader.cancel().catch(()=>{}); reader.releaseLock(); }
  }
}
