import { PROTOCOL_SCHEMA_SHA256 } from '@multiverse/game-server-sdk';

export interface ProductSessionIdentity {
  readonly profile: string;
  readonly catalog_sha256: string;
  readonly engine_build_id: string;
  readonly server_build_id: string;
}

// Add a build identity only after the current SDK and product browser have
// completed the hosted Foundations proof together.
const approved: readonly ProductSessionIdentity[] = [];

/** Host composition only; configuration cannot grant browser qualification. */
export function isQualifiedProductSession(identity: ProductSessionIdentity | undefined): boolean {
  return !!identity && approved.some(value => same(value, identity));
}

export interface ServerBuildIdentity extends ProductSessionIdentity {
  /** Digest of everything else the download runs (server/self-hosted-update.ts payloadDigest). */
  readonly payload_sha256: string;
  /** Native protocol schema the build speaks (the witness receipt's protocol_schema_sha256). */
  readonly protocol_schema_sha256: string;
}
// Self-hosted builds qualify through the audited packaged run alone: add a
// download's exact build only with the receipt of
// `browser-checks/self-hosted-witness.ts --server <unpacked download>`
// (docs/self-hosted-server.md).
const approvedServerBuilds: readonly ServerBuildIdentity[] = [
  // Build da072457f9e0 (release 1797279444), archive sha256 c89fabcb4dd69ee2b986ff36b364e0b3ccee9354ae2757a0e06c4f79303ecbb3.
  {
    profile: "commander-dynamic",
    catalog_sha256: "368c3ccc756d210a8b52fdaa667d64147da6c1e0f4e9a47dfd60b1f49f4ccaa6",
    engine_build_id: "e49b5133fd57fe2c0a1184deb0e3a6ee3a47d8312cb00538db6f4aff5eba73b7",
    server_build_id: "5fd76cc68d71e27cdbef4c2fb87d02a334851bf061da24a6a42ed69d1fae4325",
    payload_sha256: "27a8a254ec35ee90c4b53e8ceb1928090997111986e4c5b5713b08273c0e8a43",
    protocol_schema_sha256: "d979f5a7d7c4b30d24e898ec801d7a967cc55db171ad5e370e996e05b6c590be",
  },
];

/** A self-hosted server's exact build; a checkout (no payload) never qualifies.
 * A build whose protocol differs from this site's table client never qualifies,
 * so the server is told to update instead of opening a table that cannot read it. */
export function isQualifiedServerBuild(identity: ProductSessionIdentity | undefined, payload_sha256: string | null): boolean {
  return !!identity && payload_sha256 !== null && approvedServerBuilds.some(value => same(value, identity) && value.payload_sha256 === payload_sha256 && value.protocol_schema_sha256 === PROTOCOL_SCHEMA_SHA256);
}

function same(a: ProductSessionIdentity, b: ProductSessionIdentity): boolean {
  return a.profile === b.profile && a.catalog_sha256 === b.catalog_sha256 && a.engine_build_id === b.engine_build_id && a.server_build_id === b.server_build_id;
}