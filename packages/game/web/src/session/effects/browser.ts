import { GameClient, HttpError, ProtocolError, ViewMismatch, resolvePage, TransportError, parseClientConfig, parseSeatBootstrap, readClientConfig, prepareCommand, parsePreparedCommand, PROTOCOL_VERSION, type ClientConfig } from '@multiverse/game-server-sdk/browser';
import type { Observation, StreamPage } from '@multiverse/game-server-sdk';
/** The protocol schema this bundle was built against: an SDK build constant, never server-supplied. */
export { PROTOCOL_SCHEMA_SHA256 } from '@multiverse/game-server-sdk/browser';
import { ReadSession, type SessionEffects } from '../controller.ts';
import { immutable, SessionFailure, type FailureKind } from '../read-state.ts';
import { IndexedDBCommandJournal } from './command-journal.ts';
import { acquireSeat, wait } from './ownership.ts';
import { retryAfterMilliseconds } from '../retry.ts';

/** A page with its view changes applied to `base`, or null when they do not
 *  reach the host's digest (the session then reads a full view). */
export function resolved(base: Observation | null, page: StreamPage): Promise<StreamPage | null> {
  return resolvePage(base, page).catch((error: unknown) => { if (error instanceof ViewMismatch) return null; throw error; });
}

function classify(error: unknown): FailureKind {
  if (error instanceof SessionFailure) return error.kind;
  if (error instanceof HttpError) {
    if (error.status === 401 || error.status === 403) return 'unauthorized';
    if (error.status === 429) return 'rate-limited';
    if (error.status === 503) return 'unavailable';
    return 'incompatible';
  }
  if (error instanceof ProtocolError) return 'incompatible';
  if (error instanceof TransportError || (error instanceof Error && error.name === 'AbortError')) return 'disconnected';
  return 'disconnected';
}

/** Deadline covers headers and body decoding, not only the initial fetch. */
async function bounded<T>(signal: AbortSignal, operation: (signal: AbortSignal) => Promise<T>): Promise<T> {
  const deadline = new AbortController();
  const abort = () => deadline.abort();
  if (signal.aborted) deadline.abort();
  signal.addEventListener('abort', abort, { once: true });
  const timer = setTimeout(abort, 30_000);
  try { return await operation(deadline.signal); }
  finally { clearTimeout(timer); signal.removeEventListener('abort', abort); }
}

/** The manifest and presentation are fixed for one match build, so a
 * reconnect or a return to the same game reuses them (a relay round trip and
 * up to 183 KB each). Only the last game's reads are kept. */
let fixed = { game: '', reads: new Map<string, unknown>() };
async function fixedRead<T>(game: string, kind: string, read: () => Promise<T>): Promise<T> {
  if (fixed.game !== game) fixed = { game, reads: new Map() };
  const { reads } = fixed;
  if (reads.has(kind)) return reads.get(kind) as T;
  const value = await read();
  reads.set(kind, value);
  return value;
}

async function proxiedClientConfig(fetcher: typeof fetch, url: string, signal: AbortSignal): Promise<ClientConfig> {
  let response: Response;
  try { response = await fetcher(url, { method: 'GET', headers: { Accept: 'application/json' }, redirect: 'error', cache: 'no-store', signal }); }
  catch (error) { if (error instanceof SessionFailure) throw error; throw new TransportError(); }
  const reject = async (error: Error): Promise<never> => { await response.body?.cancel().catch(() => {}); throw error; };
  if (!response.ok) return reject(new HttpError(response.status));
  if (Number(response.headers.get('content-length')) > 4096) return reject(new ProtocolError('Client config exceeds limit'));
  return parseClientConfig(await response.text());
}

/** A same-origin read, through the host's request budget when it has one. */
export function sameOriginRead(url: string, requestFetch?: typeof fetch): Promise<Response> {
  return (requestFetch ?? fetch)(url, { credentials: 'same-origin' });
}

/** Command-enabled composition requires the explicitly qualified SDK build
 * identity. The app separately gates reviewed opening-hand interactions. */
export function browserCommandSession(protocolSchemaHash: string, options?: { readonly endpoint: string; readonly requestFetch?: typeof fetch }): ReadSession<File> {
  if (!/^[0-9a-f]{64}$/.test(protocolSchemaHash)) throw new SessionFailure('incompatible');
  if (options && !/^\/api\/games\/[a-f0-9]{1,64}\/native$/.test(options.endpoint)) throw new SessionFailure('incompatible');
  return makeBrowserSession(protocolSchemaHash, options?.endpoint, options?.requestFetch);
}
export function browserReadSession(): ReadSession<File> { return makeBrowserSession(); }
function makeBrowserSession(protocolSchemaHash?: string, endpoint?: string, requestFetch?: typeof fetch): ReadSession<File> {
  const effects: SessionEffects<File> = {
    cancellation() { const abort = new AbortController(); return { signal: abort.signal, abort: () => abort.abort() }; },
    acquire: acquireSeat, wait, classify,
    async authorize(file, signal) {
      // Never retain a File, filename, serialized bootstrap or capability in a
      // snapshot. File I/O and SDK construction belong exclusively to this adapter.
      if (file.size > 4096 || file.size < 1) throw new SessionFailure('invalid-file');
      let bootstrap;
      try { bootstrap = parseSeatBootstrap(await file.text()); }
      catch { throw new SessionFailure('invalid-file'); }
      if (signal.aborted) throw new SessionFailure('disconnected');
      if (endpoint && (bootstrap.match_id !== endpoint.split('/')[3] || bootstrap.viewer !== 0)) throw new SessionFailure('invalid-file');
      const origin = window.location.origin;
      const baseURL = `${origin}${endpoint ?? ''}`;
      let retryNotBefore = 0;
      // Only the app-selected same-origin proxy needs account cookies as well as
      // native seat authorization. Keep the standalone SDK's omit policy intact.
      const sessionFetch: typeof fetch = async (input, init) => {
        const url = new URL(typeof input === 'string' ? input : input instanceof URL ? input.href : input.url);
        if (endpoint && (url.origin !== origin || !url.pathname.startsWith(`${endpoint}/`))) throw new SessionFailure('incompatible');
        const response = await (requestFetch ?? fetch)(input, endpoint ? { ...init, credentials: 'same-origin' } : init);
        if (response.status === 429) {
          const delay = retryAfterMilliseconds(response.headers.get('Retry-After'));
          if (delay !== null) retryNotBefore = Math.max(retryNotBefore, performance.now() + delay);
        }
        return response;
      };
      // A direct session reads its numeric-loopback host through the SDK. The
      // app-selected same-origin proxy is the site's own (HTTPS) origin, which
      // the SDK's loopback base check refuses, so it reads the same document
      // through sessionFetch. parseClientConfig still bounds the body and
      // requires a numeric-loopback server_origin; no bootstrap or config value
      // can select a fetch target.
      const config = await bounded(signal, deadline => endpoint
        ? proxiedClientConfig(sessionFetch, `${baseURL}/client-config.json`, deadline)
        : readClientConfig(origin, { signal: deadline }));
      if (signal.aborted) throw new SessionFailure('disconnected');
      // Both producer/parser contracts require the explicit SocketAddr spelling,
      // including :80. URL.origin alone would lose the default port distinction.
      if (bootstrap.server_origin !== config.server_origin) throw new SessionFailure('invalid-file');
      const { capability, bootstrap_version: _version, ...identity } = bootstrap;
      const binding = immutable(identity);
      const sdk = new GameClient({ baseURL, matchId: binding.match_id, capability, fetch: sessionFetch });
      const fixedKey = [baseURL, binding.match_id, binding.engine_build_id, binding.server_build_id, binding.catalog_sha256].join('|');
      const codec = { prepare: prepareCommand, parse: parsePreparedCommand };
      return { binding, ...(protocolSchemaHash ? { commands: {
        protocol: protocolSchemaHash, protocolVersion: PROTOCOL_VERSION, codec,
        journal: new IndexedDBCommandJournal(codec),
        newId: () => Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join(''),
        transport: {
          submitExact: (body: string, commandSignal: AbortSignal) => bounded(commandSignal, deadline => sdk.submitExact(body, { signal: deadline })),
          async execution(id: string, commandSignal: AbortSignal) {
            try { return await bounded(commandSignal, deadline => sdk.execution(id, { signal: deadline })); }
            catch (error) { if (error instanceof HttpError && error.status === 404) return null; throw error; }
          },
          cancelQueued: (id: string, commandSignal: AbortSignal) => bounded(commandSignal, deadline => sdk.cancel(id, { signal: deadline })),
        },
      } } : {}), transport: {
        retryAfter: () => Math.max(0, retryNotBefore - performance.now()),
        manifest: readSignal => fixedRead(fixedKey, 'manifest', () => bounded(readSignal, deadline => sdk.manifest({ signal: deadline }))),
        resume: readSignal => bounded(readSignal, deadline => sdk.resume({ signal: deadline })),
        poll: async (after, readSignal, base) => {
          const page = await bounded(readSignal, deadline => sdk.poll({ after, limit: 32, waitMs: 20_000, signal: deadline }));
          return resolved(base, page);
        },
        async checkDraft(request, readSignal) {
          for (let attempt = 0; ; attempt++) {
            try {
              return await bounded(readSignal, deadline =>
                sdk.checkDraft({ ...request, protocol_version: PROTOCOL_VERSION }, { signal: deadline }));
            } catch (error) {
              // The next observation replaces a stale decision. Superseded reads
              // can briefly occupy both host slots, so retry a busy read once.
              if (readSignal.aborted || (error instanceof HttpError && error.status === 409)) return null;
              if (attempt || !(error instanceof HttpError) || error.status !== 429) throw error;
              await wait(Math.max(150, retryNotBefore - performance.now()), readSignal);
            }
          }
        },
        paymentAdvice: ({ revision, token, staged }, readSignal) => bounded(readSignal, deadline =>
          sdk.paymentAdvice({ protocol_version: PROTOCOL_VERSION, expected_revision: revision, token,
            ...(staged.length && { staged: [...staged] }) }, { signal: deadline })),
        autopilot: ({ stops, pay }, readSignal) => bounded(readSignal, deadline => sdk.autopilot({ protocol_version: PROTOCOL_VERSION,
          ...(stops ? { stops: { ...stops, own: [...stops.own], others: [...stops.others] } } : {}),
          ...(pay ? { pay: { expected_revision: pay.revision, token: pay.token, ...(pay.plan && { plan: pay.plan }) } } : {}) }, { signal: deadline })).then(result => result.paying),
        async presentation(readSignal) {
          try {
            const { descriptor, artifact } = await fixedRead(fixedKey, 'presentation', () => bounded(readSignal, deadline => sdk.presentation({ signal: deadline })));
            if (descriptor.catalog_sha256 !== binding.catalog_sha256 || artifact.catalog_sha256 !== binding.catalog_sha256) throw new SessionFailure('incompatible');
            return artifact;
          } catch (error) {
            if (error instanceof HttpError && error.status === 404) return null;
            throw error;
          }
        },
      } };
    },
  };
  return new ReadSession(effects);
}
