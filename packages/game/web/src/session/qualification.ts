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
  // Build f74159754245 (release 1797276315), archive sha256 f3248d50f6770c928fc43d93b5be9e1c8581e63d226d1a96e50efdaf70127c1f.
  {
    profile: "commander-dynamic",
    catalog_sha256: "ebd0085fbdb8b6b178b75a38f7ac1e28b67f9ff73d91cd4cfa36d2556add3b42",
    engine_build_id: "0ad1f511266b1f5c0ad5b7eaa45a5c5771d09be8b8d1cc3fed4eb45debd832bb",
    server_build_id: "49f3c0cf2d55a9ad0a517b32fc9bb5aa02e58670e3d600f232e30c64e8a5c675",
    payload_sha256: "933a667cf2ad801303d3bc7f0f745cd0c0e6797a0f7e04df0ac25ca72a91c9e2",
    protocol_schema_sha256: "4b7eb3d500a18e47f6c69ee49f0f24f703008aef3ed7905f758dc8a336f1db59",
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