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
  // Build d2c933ba5eac (release 1796702794), archive sha256 f77860b44fdbfab078d0e5374756c06116a6d79b6c3eb2c625d19a12dad31406;
  // witness.json sha256 d1d5e365e947df5db56e3eb85409b4a7d7720ca6152454aeca22a45231c18286.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "cc6ebd32b78a0ee457e0df532e957d8dffe1fcd1fc3e49811a32db02cf3bae0a",
    engine_build_id: "59f5da07beddecd9b3bafc1de9bdc1007746f49c5b1b032acce1dbf82cdeffda",
    server_build_id: "413e893e30aafc0b41bbb7e465bfd5565d420f047eeeec5ad3c5d3deda340c2a",
    payload_sha256: "0d8adb09077631ba364458281bf27ab71448c5bb78cac6e6d38b1ed6090b56d8",
    protocol_schema_sha256: "738a790718d1468a625a612e7448a6f8df1ffa6e1bd454b2359ef9a2c3a6514c",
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
