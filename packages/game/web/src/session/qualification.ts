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
  // Build 25cd96fdfe9f (release 1797272598), archive sha256 fce7eb105ce8839a7c5ef069298a64b37b1ab61c3a7a2557ca08d32117115192.
  {
    profile: "commander-dynamic",
    catalog_sha256: "c46b4b082b9eee3d41ad4b942dc50aac51123966ecaa81fc2ffdf7dc88617a18",
    engine_build_id: "41e237bc9bd3eb1dbde7259117eae3ce582fb339fa851d56a906092c2aa95be5",
    server_build_id: "e4f67dea7dfab8c056b9af85ebfea9fe45092134ed19a491fb009ad73a4373b3",
    payload_sha256: "ef13a043570c1ac71b5e68a17d41333225b7fc070efe14f325495f39c1e7b936",
    protocol_schema_sha256: "2c47de3b632649780c61a042dd33fca15d34cd5cd6d70568486a7b7367a64a78",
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