import type { CommandEnvelope } from '../generated/command.js';
import type { StreamPage } from '../generated/stream.js';
import type { SubmissionResult } from '../generated/submission.js';
import type { CommandExecution } from '../generated/execution.js';
import type { PublicManifest } from '../generated/manifest.js';
import type { SeatResume } from '../generated/resume.js';
import type { DraftCheckRequest } from '../generated/draft_check_request.js';
import type { DraftCheckResponse } from '../generated/draft_check.js';
import type { PaymentAdviceRequest } from '../generated/payment_advice_request.js';
import type { PaymentAdviceResponse } from '../generated/payment_advice.js';
import type { SeatBootstrap } from '../generated/bootstrap.js';
import type { AutopilotRequest } from '../generated/autopilot_request.js';
import type { AutopilotResult } from '../generated/autopilot.js';
import { autopilotRequest, autopilotResult, command, commandIdentifier, counter, execution, manifest, stream, submission, resume, bootstrap, draftCheckRequest, draftCheckResponse, paymentAdviceRequest, paymentAdviceResponse, ProtocolError } from './validation.ts';
import { strictJSON } from './strict-json.ts';
import { requestJSON } from './transport.ts';
import { resolvePage, type ResolvedEntry } from './views.ts';
export type { ResolvedEntry, ResolvedPage } from './views.ts';
import type { Observation } from '../generated/stream.js';
export { ViewMismatch, resolvePage } from './views.ts';
import { presentationDescriptor, presentationArtifact } from './public.ts';
import type { PresentationDescriptor, PresentationArtifact } from './public.ts';
export { parseClientConfig, readClientConfig } from './public.ts';
export type { ClientConfig, PresentationDescriptor, PresentationArtifact } from './public.ts';
export { HttpError, TransportError } from './transport.ts';
import { ROUTES } from '../generated/routes.ts';
export { ProtocolError, counter, PROTOCOL_VERSION, PROTOCOL_SCHEMA_SHA256 } from './validation.ts';
export type { CommandEnvelope, Answer, PayAnswer, ExactQuantity } from '../generated/command.js';
export type { StreamPage, StreamEntry, ViewChanges, VisibleTableEvent, VisibleStackOutcome, VisiblePaidCosts, VisiblePaidCounters, VisiblePaidObject, PaidAction, Observation, DecisionContext, DecisionSource, Decision, Shape, Candidate, Action, Reason, Publication, ExecutionStatus, RulesResult, DecimalU64Counter } from '../generated/stream.js';
export type { SubmissionResult, RejectionReason } from '../generated/submission.js';
export type { CommandExecution, CommandExecutionStatus } from '../generated/execution.js';
export type { PublicManifest, Catalog, Decklist, DeckEntry } from '../generated/manifest.js';
export type { SeatResume, ResumeState } from '../generated/resume.js';
export type { DraftCheckRequest, DraftCheckResponse };
export type { PaymentAdviceRequest } from '../generated/payment_advice_request.js';
export type { PaymentAdviceResponse, PaymentActivation } from '../generated/payment_advice.js';
export type { SeatBootstrap } from '../generated/bootstrap.js';
export type { AutopilotRequest, PassStops } from '../generated/autopilot_request.js';
export type { AutopilotResult, PilotPass, PilotStatus, PilotWhy, StopWhy, Verdict } from '../generated/autopilot.js';


/** Parse only an explicitly imported single-seat file; never persist or log it. */
export function parseSeatBootstrap(text: string): SeatBootstrap {
  if (new TextEncoder().encode(text).byteLength > 4096) throw new ProtocolError('Seat bootstrap exceeds limit');
  return bootstrap(strictJSON(text));
}

/** Detached immutable journal input; exactBody is the authoritative wire string. */
export interface PreparedCommand { readonly envelope: CommandEnvelope; readonly exactBody: string }
function freezeCommand<T>(value:T):T {
  if (value && typeof value === 'object') { for (const child of Object.values(value)) freezeCommand(child); Object.freeze(value); }
  return value;
}
/** Recovery validates the original bytes without canonicalizing or reserializing. */
export function parsePreparedCommand(exactBody:string):PreparedCommand {
  if (typeof exactBody !== 'string' || new TextEncoder().encode(exactBody).byteLength > 65_536) throw new ProtocolError('Command body exceeds limit');
  return Object.freeze({ envelope:freezeCommand(command(strictJSON(exactBody))), exactBody });
}
/** Snapshot, validate and detach from mutable caller-owned input before journaling. */
export function prepareCommand(envelope:CommandEnvelope):PreparedCommand {
  command(envelope);
  return parsePreparedCommand(JSON.stringify(envelope));
}

export interface ClientOptions {
  baseURL: string;
  matchId: string;
  capability: string;
  fetch?: typeof globalThis.fetch;
  maximumResponseBytes?: number;
}
export interface PollOptions { after: string; limit?: number; waitMs?: number; signal?: AbortSignal }
/** One seat capability; no administrative or raw-state endpoints. */
export class GameClient {
  #base: string;
  #capability: string;
  #matchId: string;
  #fetch: typeof globalThis.fetch;
  #maximumResponseBytes: number;
  constructor(options: ClientOptions) {
    let url: URL;
    try { url = new URL(options.baseURL); } catch { throw new Error('Invalid base URL'); }
    const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
    if ((url.protocol !== 'https:' && !(url.protocol === 'http:' && loopback)) || url.username || url.password || url.search || url.hash) {
      throw new Error('Expected HTTPS or local loopback base URL without credentials, query or fragment');
    }
    if (typeof options.matchId !== 'string' || options.matchId.length < 1 || options.matchId.length > 64 || /[^0-9a-f]/.test(options.matchId)) throw new Error('Invalid match identifier');
    if (typeof options.capability !== 'string' || options.capability.length < 1 || options.capability.length > 4096 || /[^\x21-\x7e]/.test(options.capability)) throw new Error('Invalid capability');
    const maximum = options.maximumResponseBytes ?? 8 * 1024 * 1024;
    if (!Number.isSafeInteger(maximum) || maximum < 1 || maximum > 32 * 1024 * 1024) throw new Error('Invalid response byte limit');
    this.#base = url.href.replace(/\/$/, '');
    this.#matchId = options.matchId;
    this.#capability = options.capability;
    // Window.fetch requires its browser-global receiver. Calling an unbound
    // default as a private instance method fails in browsers (Node permits it).
    this.#fetch = (options.fetch ?? globalThis.fetch).bind(globalThis);
    this.#maximumResponseBytes = maximum;
  }
  async #request(operation: keyof typeof ROUTES, body: string | undefined, signal?: AbortSignal, parameters: { query?: URLSearchParams; commandId?: string; maximumBytes?: number } = {}): Promise<unknown> {
    const maximumBytes = Math.min(this.#maximumResponseBytes, parameters.maximumBytes ?? this.#maximumResponseBytes);
    const route = ROUTES[operation];
    let path = route.path.replace('{match_id}', this.#matchId);
    if (parameters.commandId !== undefined) path = path.replace('{command_id}', parameters.commandId);
    const suffix = parameters.query === undefined ? '' : `?${parameters.query}`;
    return (await requestJSON(this.#fetch, `${this.#base}${path}${suffix}`, {
      method: route.method, headers: { Authorization: `Bearer ${this.#capability}`, Accept: 'application/json', ...(body === undefined ? {} : {'Content-Type':'application/json'}) },
      ...(body === undefined ? {} : {body}),
    }, maximumBytes, signal)).value;
  }
  /** Public immutable metadata only. 404 is explicit; invalid data fails closed. */
  async presentation(options:{signal?:AbortSignal}={}):Promise<{descriptor:PresentationDescriptor;artifact:PresentationArtifact}> {
    const descriptor=presentationDescriptor(await this.#request('get_presentation',undefined,options.signal,{maximumBytes:4096}));
    const {value,bytes}=await requestJSON(this.#fetch, `${this.#base}${descriptor.path}`, {method:'GET',headers:{Accept:'application/json'}},Math.min(this.#maximumResponseBytes,4*1024*1024),options.signal);
    return {descriptor,artifact:await presentationArtifact(value,bytes,descriptor)};
  }
  /** No retries: after an ambiguous transport error, caller reuses the exact envelope/id. */
  async submit(envelope: CommandEnvelope, options: { signal?: AbortSignal } = {}): Promise<SubmissionResult> {
    return this.submitExact(prepareCommand(envelope).exactBody, options);
  }
  /** Send one validated journal body verbatim. Caller owns every retry/recovery decision. */
  async submitExact(exactBody:string, options:{signal?:AbortSignal}={}):Promise<SubmissionResult> {
    const {envelope, exactBody:body}=parsePreparedCommand(exactBody);
    const commandId=envelope.command_id;
    const result = submission(await this.#request('submit_command', body, options.signal));
    if (result.command_id !== commandId) throw new ProtocolError('Submission result has a different command identifier');
    return result;
  }
  /** Public catalog/open decklists, without actual seed or private state. */
  async manifest(options: { signal?: AbortSignal } = {}): Promise<PublicManifest> {
    const result = manifest(await this.#request('get_manifest', undefined, options.signal));
    if (result.match_id !== this.#matchId) throw new ProtocolError('Public manifest has a different match identifier');
    return result;
  }
  /** One committed boundary; caller binds viewer/build/catalog and polls after next.
   * With `after`, the host answers once this seat's stream passes it, or after `waitMs`. */
  async resume(options: { after?: string; waitMs?: number; signal?: AbortSignal } = {}): Promise<SeatResume> {
    let query: URLSearchParams | undefined;
    if (options.after !== undefined) {
      const waitMs = options.waitMs ?? 20_000;
      if (!Number.isSafeInteger(waitMs) || waitMs < 0 || waitMs > 20_000) throw new Error('Invalid long-poll bounds');
      query = new URLSearchParams({ after: counter(options.after), wait_ms: String(waitMs) });
    } else if (options.waitMs !== undefined) throw new Error('Invalid long-poll bounds');
    const result = resume(await this.#request('get_resume', undefined, options.signal, { maximumBytes: 131_072, ...(query ? { query } : {}) }));
    if (result.match_id !== this.#matchId) throw new ProtocolError('Seat resume has a different match identifier');
    return result;
  }
  async #decisionRead<T extends PaymentAdviceRequest | DraftCheckRequest, R extends PaymentAdviceResponse | DraftCheckResponse>(
    operation: 'get_payment_advice' | 'check_draft', request: T, limit: number,
    decode: (value: unknown) => T, validate: (value: unknown) => R, signal?: AbortSignal,
  ): Promise<R> {
    const body = JSON.stringify(request);
    if (new TextEncoder().encode(body).byteLength > limit) throw new ProtocolError('Decision read exceeds limit');
    const sent = decode(strictJSON(body));
    const result = validate(await this.#request(operation, body, signal));
    if (result.revision !== sent.expected_revision || result.token !== sent.token) {
      throw new ProtocolError('Decision read has a different revision or token');
    }
    return result;
  }
  /** Check the current draft against the acting seat's committed decision. */
  checkDraft(request: DraftCheckRequest, options: { signal?: AbortSignal } = {}): Promise<DraftCheckResponse> {
    return this.#decisionRead('check_draft', request, 65_536, draftCheckRequest, draftCheckResponse, options.signal);
  }
  /** Read a preview or exact next answer for the authenticated committed
   * decision, and core's judgement of the `staged` plan. */
  paymentAdvice(request: PaymentAdviceRequest, options: { signal?: AbortSignal } = {}): Promise<PaymentAdviceResponse> {
    return this.#decisionRead('get_payment_advice', request, 8192, paymentAdviceRequest, paymentAdviceResponse, options.signal);
  }
  /** Replace the seat's priority stops the host passes with, and start
   * auto-pay of the named payment decision (game-server/src/autopilot.rs). */
  async autopilot(request: AutopilotRequest, options: { signal?: AbortSignal } = {}): Promise<AutopilotResult> {
    const body = JSON.stringify(request);
    if (new TextEncoder().encode(body).byteLength > 4096) throw new ProtocolError('Autopilot request exceeds limit');
    autopilotRequest(strictJSON(body));
    return autopilotResult(await this.#request('set_autopilot', body, options.signal));
  }
  /** Durable execution disposition for this authenticated seat's command ID. */
  async execution(id: string, options: { signal?: AbortSignal } = {}): Promise<CommandExecution> {
    const commandId = commandIdentifier(id);
    const result = execution(await this.#request('command_execution', undefined, options.signal, { commandId }));
    if (result.command_id !== commandId) throw new ProtocolError('Execution status has a different command identifier');
    return result;
  }
  /** Only cancels a still-queued command; accepted rules input is never undone. */
  async cancel(id: string, options: { signal?: AbortSignal } = {}): Promise<SubmissionResult> {
    const commandId = commandIdentifier(id);
    const result = submission(await this.#request('cancel_command', undefined, options.signal, { commandId }));
    if (result.command_id !== commandId) throw new ProtocolError('Cancellation result has a different command identifier');
    return result;
  }
  async poll(options: PollOptions): Promise<StreamPage> {
    const after = counter(options.after), limit = options.limit ?? 32, waitMs = options.waitMs ?? 20_000;
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > 64 || !Number.isSafeInteger(waitMs) || waitMs < 0 || waitMs > 20_000) throw new Error('Invalid long-poll bounds');
    const query = new URLSearchParams({ after, limit: String(limit), wait_ms: String(waitMs) });
    const page = stream(await this.#request('poll_events', undefined, options.signal, { query }), after);
    if (page.entries.length > limit) throw new ProtocolError('Server exceeded requested page limit');
    return page;
  }
  /** Reconnect from the last entry the consumer processed; no hidden acknowledgment.
   * Views arrive full (`resolvePage`) from `base`, the view at `after`. On
   * ViewMismatch, resume and continue from its cursor and observation. */
  async *events(options: PollOptions & { base?: Observation | null }): AsyncGenerator<ResolvedEntry, void, void> {
    let after = counter(options.after), view = options.base ?? null;
    for (;;) {
      const page = await resolvePage(view, await this.poll({ ...options, after }));
      for (const entry of page.entries) {
        if (entry.publication.kind === 'view_replaced') view = entry.publication.observation;
        yield entry; after = entry.cursor;
      }
    }
  }
}
