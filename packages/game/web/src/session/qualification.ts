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
  // Build 89eac4441c93 (release 1797262851), archive sha256 df928a6285426c9422890296ddac93bc131fb01d117a31814c4e3e1c5e787ce9.
  {
    profile: "commander-dynamic",
    catalog_sha256: "3ac83e1c25bd0fa71ee92da96a4e9d158f74c1340ee47d5db0d387ce0a2106f1",
    engine_build_id: "a76d8fab3bf56279099307505f3ac6e21dc6d178ee315fa4251ec724d81cf67d",
    server_build_id: "ed6b0ac93e3a8089794fa1ee07de0c8c3f2d5e2336cfaa77ca0195cf545c5f1c",
    payload_sha256: "ecc9769e35e831b9fc7183bb8182a698c4e3d2f98d711e70fa4e6a79bd92b3fc",
    protocol_schema_sha256: "5653a5fa0c295181369b87ddc4d339804fe8fa6e73a39d5a05f6085b3e4af8be",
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