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
  // Build fb86f076f78a (release 1796879873), archive sha256 c37f4cb3f5fe15b02fa9fdf79cdb1c9fc9086d5f508a1ec385b825ba13f1a851.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "7f3c93d8c70686cc88136b3b51ab13d0b2ad42d684d220204330062edde0c362",
    engine_build_id: "084aa4ebd49f9966aaf485d0b01aeb94be70e868928901a672410e1259fe4183",
    server_build_id: "ca4e17ed417d3a46138867a3f9c8809eda45709fd5c02a6039bd165de67bb4d8",
    payload_sha256: "0ed2544c7afe6f1063bf4d6357d9139f4d0e0a1539d226f8ec2be2fe1502fb11",
    protocol_schema_sha256: "1ae981741e38ce2d7d98a4baa500fa8328f39825c744de9d61a2d49b77c01d39",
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