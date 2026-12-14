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
  // Build 7d6e76661ece (release 1797220654), archive sha256 2d2b039660d00c56d36b46a883a0e5ac3ef104fbab95fe0a27f288e1af2807ae.
  {
    profile: "commander-dynamic",
    catalog_sha256: "2c3a043007f0c7f655c0044ea46449405f3bb09eccb2e553c48af630287d7d76",
    engine_build_id: "987dcfa6ac9987fae7a2b0e91adcd65c2372253b2c0ec0fd7291b4b1f8efb2b4",
    server_build_id: "7d22bd600d6d1fee28dd63df138d2c7bd4d6361b0d4e110d6aabefab2d3bba5c",
    payload_sha256: "3d3de57a0558185c3f2f7e85d6f0642579d6ce08d1350b67e3de4f2b903801d2",
    protocol_schema_sha256: "87ef2cf7871af7116cfb43e157012eb2c8a6f246b433d816cf5cd097af2ca84d",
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