import type { PresentationDescriptor, PublicManifest } from '../generated/protocol-types.js';
export declare function producePresentation(nativePublicManifest: PublicManifest, expected: Pick<PublicManifest, 'match_id' | 'engine_build_id' | 'server_build_id' | 'catalog_sha256' | 'profile'>): Promise<{ descriptor: Readonly<PresentationDescriptor>; bytes: Uint8Array }>;
export declare function producePresentationFromCatalogBytes(catalogBytes: string, expectedCatalogSha256: string): Promise<{ descriptor: Readonly<PresentationDescriptor>; bytes: Uint8Array }>;
