/* Generated from Rust mtg-server schema; do not edit. */

/**
 * This interface was referenced by `PaymentAdviceRequest`'s JSON-Schema
 * via the `definition` "DecimalU64Counter".
 */
export type DecimalU64Counter = string;

export interface PaymentAdviceRequest {
  expected_revision: DecimalU64Counter;
  protocol_version: number;
  token: string;
}
