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
  // Build 4d2f98707ad5 (release 1796783910), archive sha256 4daac25ca5d1bcb99b3d56cd6f0e4d3cf48648d96e50b0184a49ec910fe51934.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "581eb2e43c5df5a507037824cc1795a4c5c89a2f859642aaa02f86c4169ce110",
    engine_build_id: "0106237a73f3c2a2f37cf4c7ac884316df2f576e28759a57d40ef5514bfd324a",
    server_build_id: "b0764ae126ce8b7bf7d7acbdc0a12cd1b72c396b40c1f303a3fed5fb8610ccc6",
    payload_sha256: "bc9accf816e5ce2fec537ce42a606a45091749b6d17a77dae8c96df2cac22b4d",
    protocol_schema_sha256: "eb19ea03615c2f6ade9a32fd85e36560a9ebcf5b5d8f1f808afef1222ee97fe6",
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