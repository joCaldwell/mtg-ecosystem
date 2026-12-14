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
  // Build 68a969ae2bab (release 1797277351), archive sha256 bb9097dfd795242ddb56aa9f97777ec685249ef619bb384ecea597277d01b6db.
  {
    profile: "commander-dynamic",
    catalog_sha256: "caffb21464fe1318c41b77a83ac89abb1fcc7d84c165ec1369ad6d5da5db5658",
    engine_build_id: "3590d9cdea4842dc2ca3f0631550ee987b7471c6b0d1d34ab37f9f000bdcf4f0",
    server_build_id: "e2e1926d3f7ed90dea16bab065bc7d1ea03c289d7284ccf82b2508cd60be8abb",
    payload_sha256: "2f6c2ef30222d6f515d3a527dd5d87390609dbea476a9556eb8b6bfd7bc9cb70",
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