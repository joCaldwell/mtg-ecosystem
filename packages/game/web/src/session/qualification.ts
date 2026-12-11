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
  // Build c13ed5ec9888 (release 1797023011), archive sha256 7b0d8e6a9035be5ffc6a1317edbe1e5e4edce14b60c1ff28ff7c29833ab54fa9.
  {
    profile: "commander-dynamic",
    catalog_sha256: "f9b7b4d914debc5268cdce0bd313bc2d07e832417cadc5bfb098c89de18542d2",
    engine_build_id: "d5cbbf969ea64f8c970a7da3585affb74b4263d887844d47abd3a7a88e819f07",
    server_build_id: "d26a26abfaa1ea6786b01d7dd4cf9e7bb27f061a9a54f73a08d409592d1d98d5",
    payload_sha256: "e56c0adaec0269285dcaa9876e8cfe4731fcc6eccb04d46eae47b321a80d6ad5",
    protocol_schema_sha256: "599455c9252f6c976dd49c4dea30617fc3a57649324d7dfcd697386837e2bb1e",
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