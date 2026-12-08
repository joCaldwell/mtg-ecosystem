export interface ProductSessionIdentity {
  readonly profile: string;
  readonly catalog_sha256: string;
  readonly engine_build_id: string;
  readonly server_build_id: string;
}
/** Exact native identities qualified through the real product browser route. */
export declare function isQualifiedProductSession(identity: ProductSessionIdentity | undefined): boolean;
export interface ServerBuildIdentity extends ProductSessionIdentity {
  readonly payload_sha256: string;
  readonly protocol_schema_sha256: string;
}
/** Exact self-hosted server builds qualified through the audited packaged run. */
export declare function isQualifiedServerBuild(identity: ProductSessionIdentity | undefined, payload_sha256: string | null): boolean;
