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
}
// Self-hosted builds qualify through the audited packaged run alone: add a
// download's exact build only with the receipt of
// `browser-checks/self-hosted-witness.ts --server <unpacked download>`
// (docs/self-hosted-server.md).
const approvedServerBuilds: readonly ServerBuildIdentity[] = [
  // Build 1b70122e40db (release 1796694168), archive sha256 2a0b6d34efee83ecd188eb89a04ef8f362e8854e7074db5c66b7e06e85da7c03;
  // witness.json sha256 85c12291cf40191325942f1a5bde03211427772401fb497c1172b07b355fcbed.
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "cc6ebd32b78a0ee457e0df532e957d8dffe1fcd1fc3e49811a32db02cf3bae0a",
    engine_build_id: "18f03e0a78e59d990bc9473f1ae5628af69c623fe097d628f0bed2603ab5723b",
    server_build_id: "3711cc77f4f7db22a96a3f5433053f4965486b7987f071f9eebb1eb3b1e8b18b",
    payload_sha256: "9b1eff54c2fc388a38d5308e038e1b6e8217e1606bc32fa27ef7f88fad213147",
  },
];

/** A self-hosted server's exact build; a checkout (no payload) never qualifies. */
export function isQualifiedServerBuild(identity: ProductSessionIdentity | undefined, payload_sha256: string | null): boolean {
  return !!identity && payload_sha256 !== null && approvedServerBuilds.some(value => same(value, identity) && value.payload_sha256 === payload_sha256);
}

function same(a: ProductSessionIdentity, b: ProductSessionIdentity): boolean {
  return a.profile === b.profile && a.catalog_sha256 === b.catalog_sha256 && a.engine_build_id === b.engine_build_id && a.server_build_id === b.server_build_id;
}
