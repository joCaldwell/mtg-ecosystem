import type { PresentationDescriptor } from '../generated/protocol-types.js';
export declare function producePresentationFromCatalogBytes(catalogBytes: string, expectedCatalogSha256: string): Promise<{ descriptor: Readonly<PresentationDescriptor>; bytes: Uint8Array }>;
