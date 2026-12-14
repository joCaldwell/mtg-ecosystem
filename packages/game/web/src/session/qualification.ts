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
  // Build b0b70051c651 (release 1797275369), archive sha256 0a1f58fab08243bca67ce3957290ecb313f3f815a1c394a00e5fee5aba3a40f1.
  {
    profile: "commander-dynamic",
    catalog_sha256: "8f6731a3979e8d393b48eb6bf25c7063dbaa3e73714b755ee316522d88017dc4",
    engine_build_id: "d600b27ba5ccc6cef5c4811b3453948fd17639801f34b8d35a2c1b6ae2efd08f",
    server_build_id: "d1cb399724fef8a49624b2b0397ec7dcb5a55fb0fd5c8f84b1a19bdcff8163d3",
    payload_sha256: "c0bcd3fcf64eaec76b4f1af9f4064c654b6558429be166df0889a3e6487f9dc2",
    protocol_schema_sha256: "01b149a3dd0a836a861bcf48920719b7fa5fbf7d6c178bf6e9ed509fedcc8382",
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