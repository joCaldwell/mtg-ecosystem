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
  // Build 3cdb1efcdcb5 (release 1797260799), archive sha256 a7d431b99dbe5c1e80a11b74c5503371ff2410a922812b0d80cabe1e6b236e3b.
  {
    profile: "commander-dynamic",
    catalog_sha256: "2c07dbea1e6ef1a8da514f15321957bacc2c1c59181ef5fd0b29330e518f562d",
    engine_build_id: "0b3eca072143fe65ed77a5daea33f2cad9cd5678db055bb655aa8fa08e7239a8",
    server_build_id: "f8a6841fc0d8c83eba6ff11d95356d74705a2d2f6e9b2b89156ab4c0492f068b",
    payload_sha256: "4695191b4f063edd638f4cecafba6c039b2e63cccbdd7c3c5819119dd2f2908b",
    protocol_schema_sha256: "7a30ddd9b497cfa06138fb9f6d9417356c24acf4d758d13b5dc117ff7e1af18e",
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