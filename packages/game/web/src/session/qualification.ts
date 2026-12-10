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
  // Build d45b933437ec (release 1796845491), archive sha256 dd9322ea69ae3cf0f2dd0831f770dff152fed4f2def64e3e15d081492d1ecea9.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "7f3c93d8c70686cc88136b3b51ab13d0b2ad42d684d220204330062edde0c362",
    engine_build_id: "506969d14496a721d7f715ce4a11bd5551b9a836aafe50767c5ee5d96c13e5e4",
    server_build_id: "ac41913c023d83993813fce28e6109d19f8549ada3889176c47397b4adae4d4c",
    payload_sha256: "d2ce161561cf7f5716f8bb33cdce084c1cc02e468f944df718088db297b32c68",
    protocol_schema_sha256: "a556660319d63314153c90f8179be5698df3e590f5d0de7351bb7cef0bb16a97",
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