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
  // Build 5df84813985f (release 1797288172), archive sha256 ab1deb7a53cd391fc91e4fb8b9f53dd5bd132f494252bb2af189a81ad21f78da.
  {
    profile: "commander-dynamic",
    catalog_sha256: "1e69ae8c1ca5a4f97e4c4d4bd7e93c71549b6b88b19ec1a20b5fe20fd8bf5674",
    engine_build_id: "bce9a0cad96f7c9820c692250dfb492cfd8c938d6045d60530fd0a6ec3a54d2e",
    server_build_id: "f18c8b518dbfcc248c736136f6c45e743da6d4e6295eaa42233a11a9be4e9c47",
    payload_sha256: "46e4e0760c4db5ec6df0ab7a9a0d01e7cade216b0029990140e65011917f696a",
    protocol_schema_sha256: "7ebfba11ff5690678d7dd5ec0e7b39a68f42bc2dee6e62a6e7870fe58298dec9",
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