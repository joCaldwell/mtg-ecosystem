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
  // Build e3f279d5ab79 (release 1796875279), archive sha256 c689296d9a10af911fd5cd239978d4dcfc8a51e341532b3d64e40066cfe06d5d.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "7f3c93d8c70686cc88136b3b51ab13d0b2ad42d684d220204330062edde0c362",
    engine_build_id: "dc3f282867563a9668c3ca42ba99b28753a5491212e28116e4a79434b5586c90",
    server_build_id: "01f26412fc4fd6f4a5e2e00297195ef4b4a9934ef599096ba3d090b033a056a0",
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