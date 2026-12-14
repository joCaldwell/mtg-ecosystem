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
  // Build c685408041bb (release 1797274289), archive sha256 e4fe92738983f3feb608f534c8472dc27a3773de637e69b7dd46b7f2110d8f8d.
  {
    profile: "commander-dynamic",
    catalog_sha256: "f59dc8ff5a7b5311b5bb609f17788f4efa00e7d0d85dc569488de2a19f3573b5",
    engine_build_id: "0519cd96e3c2c9597216716f667947a8ec76056559c175968d79fbfd5a21ef93",
    server_build_id: "e17aacd500788c9cb395516bd23668557243ff5c34f29d395972af5eca5cf7ab",
    payload_sha256: "9f847bce77fd44aac7f9f29ec75431828a16206be10bc7e3b5e2f8181abe600b",
    protocol_schema_sha256: "0f6b64aa9d51a898a6f3cdeb0487473d225831b824e379059f12a9e778147869",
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