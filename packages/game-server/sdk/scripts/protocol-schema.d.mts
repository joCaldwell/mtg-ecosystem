// Types for the TypeScript callers of protocol-schema.mjs.
export const trackedSchema: { readonly protocol: string; readonly bootstrap: string };
export function schemaSha256(bytes: Uint8Array | string): string;
