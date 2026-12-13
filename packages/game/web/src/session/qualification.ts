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
  // Build f3a0a43a05fa (release 1797205348), archive sha256 51890ce1f6a5f74f7668dff8c4e06b937b600d6c7a5ae9c6fd8e7b9836c74d6d.
  {
    profile: "commander-dynamic",
    catalog_sha256: "4b811eeb8ee04606ea362179c9ec3130b70a4e765aeb4144bdd6f23b77cb23ef",
    engine_build_id: "6c4506f72c0d760369d7583f574228eb76abd9f3be846e7c635fe37501ed9fec",
    server_build_id: "290d54263cdecfff9795702f94bd91673c140c82bc38f24189103e16194defb1",
    payload_sha256: "2be54977d4483947c4af2867a7dae4b2919345bbbaad0f5d7283826ec58cc5e0",
    protocol_schema_sha256: "ca34854e6427f6e62c3e130a698ebdddb4fbdfba8576840bd93c19fb6684aa70",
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