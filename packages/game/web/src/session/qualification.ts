import { protocolSchemaHash } from '../../../generated/sdk-identity.ts';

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
  // Build f10abf7cf4d2 (release 1796706517), archive sha256 55505e980bc16c9c6fd487a65c2af840f16c90ebb702e72d34d34552f3e0104d;
  // witness.json sha256 012ca127f44a207d0f6a517bf7b2d43b4538eb77c56b24f8a6ecc422fcaa5088.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "cc6ebd32b78a0ee457e0df532e957d8dffe1fcd1fc3e49811a32db02cf3bae0a",
    engine_build_id: "03dbb1180b026c8434b251aba4e21de5e55a2f256370f5a55c51451bc9a92cd0",
    server_build_id: "b98e4216e8c431d16fd3432bf44daf8c668ccaf942e6583e86141cf3c47e9ac1",
    payload_sha256: "9dbfab93abb643a61d5744a4be00cf04732ece3d72a7d8003bea73c05a20ee33",
    protocol_schema_sha256: "bfc3d421dd4995eafd2583d90ce85b8b65a6f4a241454e7f41f87fb0826fc452",
  },
];

/** A self-hosted server's exact build; a checkout (no payload) never qualifies.
 * A build whose protocol differs from this site's table client never qualifies,
 * so the server is told to update instead of opening a table that cannot read it. */
export function isQualifiedServerBuild(identity: ProductSessionIdentity | undefined, payload_sha256: string | null): boolean {
  return !!identity && payload_sha256 !== null && approvedServerBuilds.some(value => same(value, identity) && value.payload_sha256 === payload_sha256 && value.protocol_schema_sha256 === protocolSchemaHash);
}

function same(a: ProductSessionIdentity, b: ProductSessionIdentity): boolean {
  return a.profile === b.profile && a.catalog_sha256 === b.catalog_sha256 && a.engine_build_id === b.engine_build_id && a.server_build_id === b.server_build_id;
}
