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
import { commandValidator, streamValidator, submissionValidator, executionValidator,
  manifestValidator, commandIdValidator, counterValidator, resumeValidator, bootstrapValidator,
  draft_check_requestValidator, draft_checkValidator, payment_advice_requestValidator, payment_adviceValidator, autopilot_requestValidator, autopilotValidator } from '../generated/validators.js';
import { PROTOCOL_VERSION } from '../generated/protocol.ts';
export { PROTOCOL_VERSION, PROTOCOL_SCHEMA_SHA256 } from '../generated/protocol.ts';
export class ProtocolError extends Error {
  constructor(message = 'Invalid server protocol data') { super(message); this.name = 'ProtocolError'; }
}
function exactNumbers(value: unknown, depth = 0): void {
  if (depth > 128) throw new ProtocolError('Protocol nesting exceeds limit');
  if (typeof value === 'number' && !Number.isSafeInteger(value)) throw new ProtocolError('Protocol integer exceeds exact JavaScript range');
  if (value && typeof value === 'object') for (const child of Object.values(value)) exactNumbers(child, depth + 1);
}
export function counter(value: string): string {
  if (!counterValidator(value)) throw new ProtocolError('Invalid canonical transport counter');
  return value;
}
export function commandIdentifier(value: string): string {
  if (!commandIdValidator(value)) throw new ProtocolError('Invalid command identifier');
  return value;
}
export function manifest(value: unknown): PublicManifest {
  exactNumbers(value);
  if (!manifestValidator(value) || value.protocol_version !== PROTOCOL_VERSION) throw new ProtocolError('Invalid public manifest');
  return value;
}
export function resume(value: unknown): SeatResume {
  exactNumbers(value);
  if (!resumeValidator(value) || value.protocol_version !== PROTOCOL_VERSION) throw new ProtocolError('Invalid seat resume');
  if (value.state.status === 'available' && value.state.observation.view.viewer !== value.viewer) throw new ProtocolError('Resume observation has a different viewer');
  return value;
}
export function draftCheckRequest(value: unknown): DraftCheckRequest {
  if (!draft_check_requestValidator(value)) throw new ProtocolError('Invalid draft check request');
  return value;
}
export function draftCheckResponse(value: unknown): DraftCheckResponse {
  if (!draft_checkValidator(value)) throw new ProtocolError('Invalid draft check response');
  return value;
}
export function paymentAdviceRequest(value: unknown): PaymentAdviceRequest {
  if (!payment_advice_requestValidator(value)) throw new ProtocolError('Invalid payment advice request');
  return value;
}
export function autopilotRequest(value: unknown): AutopilotRequest {
  if (!autopilot_requestValidator(value)) throw new ProtocolError('Invalid autopilot request');
  return value;
}
export function autopilotResult(value: unknown): AutopilotResult {
  if (!autopilotValidator(value)) throw new ProtocolError('Invalid autopilot result');
  return value;
}
export function paymentAdviceResponse(value: unknown): PaymentAdviceResponse {
  exactNumbers(value);
  if (!payment_adviceValidator(value) || value.protocol_version !== PROTOCOL_VERSION) throw new ProtocolError('Invalid payment advice response');
  if (value.advice.kind === 'answer') {
    const answer = value.advice.answer;
    if (answer.answer !== 'pay' || !(answer.pay.step === 'spend' ||
      answer.pay.step === 'spend_restricted' || (answer.pay.step === 'finish' && answer.pay.undo_on_failure))) {
      throw new ProtocolError('Invalid advised payment answer');
    }
  }
  return value;
}
export function bootstrap(value: unknown): SeatBootstrap {
  exactNumbers(value);
  if (!bootstrapValidator(value) || value.protocol_version !== PROTOCOL_VERSION || value.bootstrap_version !== 1) throw new ProtocolError('Invalid seat bootstrap');
  // URL parsing also rejects schema-valid but unusable ports and canonicalizes
  // spellings; do not allow the regex end anchor to accept a terminal newline.
  let origin: URL;
  try { origin = new URL(value.server_origin); } catch { throw new ProtocolError('Invalid bootstrap origin'); }
  if (`http://${origin.hostname}:${origin.port || '80'}` !== value.server_origin || origin.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(origin.hostname)) throw new ProtocolError('Invalid bootstrap origin');
  if (/[^0-9a-f]/.test(value.capability) || /[^0-9a-f]/.test(value.match_id)) throw new ProtocolError('Invalid seat bootstrap');
  return value;
}
export function execution(value: unknown): CommandExecution {
  exactNumbers(value);
  if (!executionValidator(value)) throw new ProtocolError('Invalid command execution status');
  return value;
}
export function command(value: unknown): CommandEnvelope {
  exactNumbers(value);
  if (!commandValidator(value) || value.protocol_version !== PROTOCOL_VERSION) throw new ProtocolError('Invalid command envelope');
  return value;
}
export function submission(value: unknown): SubmissionResult {
  exactNumbers(value);
  if (!submissionValidator(value)) throw new ProtocolError('Invalid submission result');
  return value;
}
export function stream(value: unknown, after: string): StreamPage {
  exactNumbers(value);
  if (!streamValidator(value) || value.protocol_version !== PROTOCOL_VERSION) throw new ProtocolError('Invalid private stream page');
  if (value.entries.length === 0 && value.has_more) throw new ProtocolError('Empty stream page claims more included work');
  let previous = BigInt(counter(after));
  for (const entry of value.entries) {
    const cursor = BigInt(counter(entry.cursor));
    if (cursor <= previous) throw new ProtocolError('Stream cursor did not advance');
    previous = cursor;
  }
  if (BigInt(counter(value.next)) !== previous) throw new ProtocolError('Stream next cursor disagrees with included entries');
  return value;
}
