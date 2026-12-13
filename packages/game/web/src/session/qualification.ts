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
  // Build 34c9507bcd9e (release 1797137422), archive sha256 fe4f51a55c4b5ea81fb5a028e7e3eab9c4fd0b5dbef2872b5b5e977c478f32e7.
  {
    profile: "commander-dynamic",
    catalog_sha256: "b11250331a8bfcc9f3663dfdaa7ff6d237067e826010143afe2d39dc9126bcd3",
    engine_build_id: "bbac9001ac19caa0b3f56c4ef189a6366cccf55c3d7d9d9d8e619cdb5863c6c1",
    server_build_id: "991948c09fb65cf11e2a032b0b513a4d665facf616e419bdf851080d7bfc4d49",
    payload_sha256: "08ac32bc1f84647ee4fe81a8dad3a9e35cc4c05b12e602aad0231a975c00eaf4",
    protocol_schema_sha256: "7a069b390690e4557deb12f9fb943e3252700bdc0c1a64f5713eb7ca78f83207",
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