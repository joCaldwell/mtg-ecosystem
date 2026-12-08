export interface ProductSessionIdentity {
  readonly profile: string;
  readonly catalog_sha256: string;
  readonly engine_build_id: string;
  readonly server_build_id: string;
}

// Add a build identity only after the current SDK and product browser have
// completed the hosted Foundations proof together.
const approved: readonly ProductSessionIdentity[] = [
  // multiverse-server 48ca17be1ae1: packaged witness --complete over the relay,
  // game won at turn 43 (agent-state self-hosted-server/qualify-e439e566,
  // witness.json sha256 dc339d31901323a1e3de0a89fd9516447524029ec4f5faf987b0e2e1a1ae63e5).
  {
    profile: "commander-foundations-v1",
    catalog_sha256: "cc6ebd32b78a0ee457e0df532e957d8dffe1fcd1fc3e49811a32db02cf3bae0a",
    engine_build_id: "e439e566f46de2880a8562e629e4f613087ada0d7ab5d44923702dd640f52dd9",
    server_build_id: "7403cc052816390eaf9d174038bd196540d35b0195544966efb85c4352c26d2d",
  },
];

/** Host composition only; configuration cannot grant browser qualification. */
export function isQualifiedProductSession(identity: ProductSessionIdentity | undefined): boolean {
  return !!identity && approved.some(value => value.profile === identity.profile
    && value.catalog_sha256 === identity.catalog_sha256
    && value.engine_build_id === identity.engine_build_id
    && value.server_build_id === identity.server_build_id);
}
