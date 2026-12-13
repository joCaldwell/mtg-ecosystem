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
  // Build e5532615f3ca (release 1797141413), archive sha256 41b94fde64215bc3c86c2e9fd2ae974dca0eae3a269dfc78039851a57f9feeef.
  {
    profile: "commander-dynamic",
    catalog_sha256: "4906af6c96e1eeb44098c1c4f82f811f0cc0660397ce320acf781ac704dcfbe7",
    engine_build_id: "87e4ba65dde77d9e045bae0f7dd2d08fdfde98e3c77875a124f9a7dc8462dec1",
    server_build_id: "302facf1ac41466e6ab5042f9e90f2812497a5482d734558ee7f630e47eea43b",
    payload_sha256: "30773dc61fe18e6039bb19da81db4bd0309881c7659611fcea2d096230b92335",
    protocol_schema_sha256: "f5b81a704dc72d1e898da23ec94354c330af0deba2cd409ff3893a7370f21495",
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