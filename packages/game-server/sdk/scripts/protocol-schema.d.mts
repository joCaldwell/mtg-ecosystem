// Types for the TypeScript callers of protocol-schema.mjs.
export const trackedSchema: { readonly protocol: string; readonly bootstrap: string };
export const protocolRootNames: readonly string[];
export function schemaSha256(bytes: Uint8Array | string): string;
export function protocolRootSchema(protocol: Record<string, unknown>, name: string): Record<string, unknown>;
