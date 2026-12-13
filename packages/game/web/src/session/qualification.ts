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
  // Build 3410dd68ddfb (release 1797132051), archive sha256 a9381d4dbbe4f090470d131508826fb241fd717aa6b08ab0a4c2165461ae4219.
  {
    profile: "commander-dynamic",
    catalog_sha256: "b8a585f90f37074fe7432adf5c3cc4ff5da2e7f9185d5f4e1233aaa1cc3241e1",
    engine_build_id: "d6b6fa8051c30df650d0c1898b51cd2de4bc2c3402da00d1681c15578d1ed603",
    server_build_id: "1d5e6ea8c9972822423f4ea98c9467162d8594e74b93b1a286f2c85694f336ce",
    payload_sha256: "5d62cc5f99ae24fa53ea71936684b692fc7b2faab422d95dbf907e918c606f79",
    protocol_schema_sha256: "ec09ab8ff9bcb54ecc9e9b0ac78ce96fb803c991f78c143e05fb2974dd681fd4",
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