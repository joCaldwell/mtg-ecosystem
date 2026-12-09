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
  // Build 77f58aad56a6 (release 1796780008), archive sha256 4630657bd31b2baedea6dca56e2195934926fef12e111a86c2e35155b9ee1300.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "cc6ebd32b78a0ee457e0df532e957d8dffe1fcd1fc3e49811a32db02cf3bae0a",
    engine_build_id: "5d69bd09c186601f4afb23e4fd5090fe5ac5cadf682d988c3845fb88e123e8e9",
    server_build_id: "6564417b38992faee242baf64dc3dd8edfd42d31dd8deaa987a8ae6369ccf276",
    payload_sha256: "0eefe1d43212a020d40a1580ecab126ff1f1684243812a630bcd13bfb5e77b5a",
    protocol_schema_sha256: "d43817bf3f3b111250ac97a49eba3c69c7e0dfcbbab696282a4b68e7b93264e0",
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