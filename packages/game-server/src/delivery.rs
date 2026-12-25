//! Immutable public artifacts, loaded once before workers start. No request path
//! is ever joined to a filesystem root.
use crate::protocol::ClientConfig;
use axum::{
    body::Body,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use mtg_contracts::{sha256, strict_read};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Component, Path},
    sync::Arc,
};

const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
const MAX_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
// https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'none'; worker-src 'none'";
#[doc(hidden)]
pub const SPA_PATHS: [&str; 6] = [
    "/",
    "/join",
    "/table",
    "/about",
    "/fixtures/opening",
    "/fixtures/missing-metadata",
];
const INVALID: &str = "invalid public delivery artifact";
#[derive(Clone)]
#[doc(hidden)]
pub struct Asset {
    #[doc(hidden)]
    pub bytes: Arc<[u8]>,
    mime: &'static str,
}
#[derive(Clone, Default)]
pub struct Delivery {
    #[doc(hidden)]
    pub assets: BTreeMap<String, Asset>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePin {
    path: String,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    bundle_version: u32,
    files: Vec<FilePin>,
}
pub fn is_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// Reject symlinks in every component, special files, and unbounded reads. The
/// operator owns these paths; startup snapshots remove request-time file races.
fn read(path: &Path, maximum: usize) -> Result<Vec<u8>, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(INVALID.into());
    }
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor)
            .map_err(|_| INVALID)?
            .file_type()
            .is_symlink()
        {
            return Err(INVALID.into());
        }
    }
    // Check before open: opening a FIFO can block before descriptor metadata is
    // available. Operator-owned inputs must be regular files even on failure.
    let before = fs::symlink_metadata(path).map_err(|_| INVALID)?;
    if !before.is_file() || before.len() > maximum as u64 {
        return Err(INVALID.into());
    }
    let mut file = File::open(path).map_err(|_| INVALID)?;
    let metadata = file.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() || metadata.len() > maximum as u64 {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(maximum as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > maximum {
        return Err(INVALID.into());
    }
    Ok(bytes)
}
#[doc(hidden)]
pub fn pinned(path: &Path, digest: &str, maximum: usize) -> Result<Vec<u8>, String> {
    if !is_hash(digest) {
        return Err(INVALID.into());
    }
    let bytes = read(path, maximum)?;
    if sha256(&bytes) != digest {
        return Err(INVALID.into());
    }
    Ok(bytes)
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    strict_read(std::str::from_utf8(bytes).map_err(|_| INVALID)?).map_err(|_| INVALID.into())
}
#[doc(hidden)]
pub fn media(path: &str) -> Option<&'static str> {
    if path == "index.html" {
        return Some("text/html; charset=utf-8");
    }
    let name = path.strip_prefix("assets/")?;
    if name.is_empty()
        || name.len() > 160
        || name.starts_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return None;
    }
    match name.rsplit('.').next()? {
        "js" => Some("text/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "woff2" => Some("font/woff2"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}
impl Delivery {
    pub fn load_bundle(root: &Path, digest: &str, registry: &Path) -> Result<Self, String> {
        // Separate roots, including the inverse overlap. No registry or operator
        // file is a candidate public asset, even if a manifest is misconfigured.
        let registry = fs::canonicalize(registry).map_err(|_| INVALID)?;
        let resolved = fs::canonicalize(root).map_err(|_| INVALID)?;
        if resolved.starts_with(&registry) || registry.starts_with(&resolved) {
            return Err(INVALID.into());
        }
        let manifest: Bundle = decode(&pinned(&root.join("client-assets.json"), digest, 65_536)?)?;
        if manifest.bundle_version != 1 || manifest.files.is_empty() || manifest.files.len() > 128 {
            return Err(INVALID.into());
        }
        let mut result = Self::default();
        let mut total = 0;
        // Only the reviewed mana drawings may extend the passive asset list.
        let symbols: BTreeMap<String, String> =
            decode(include_bytes!("../tools/pool-symbols.json"))?;
        for file in manifest.files {
            let mime = if symbols.get(&file.path) == Some(&file.sha256) {
                "image/svg+xml"
            } else {
                media(&file.path).ok_or(INVALID)?
            };
            let bytes = pinned(&root.join(&file.path), &file.sha256, MAX_FILE_BYTES)?;
            total += bytes.len();
            if total > MAX_BUNDLE_BYTES {
                return Err(INVALID.into());
            }
            let asset = Asset {
                bytes: bytes.into(),
                mime,
            };
            if result
                .assets
                .insert(format!("/{}", file.path), asset)
                .is_some()
            {
                return Err(INVALID.into());
            }
        }
        let index = result.assets.get("/index.html").ok_or(INVALID)?.clone();
        for route in SPA_PATHS {
            result.assets.insert(route.into(), index.clone());
        }
        Ok(result)
    }
    pub fn response(&self, path: &str, method: &Method) -> Option<Response> {
        let asset = self.assets.get(path)?;
        let mut response = (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, asset.mime),
                // Asset names may be reused by another build: always ask again.
                (header::CACHE_CONTROL, "no-store"),
            ],
            Body::from(asset.bytes.to_vec()),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, asset.bytes.len().into());
        if method == Method::HEAD {
            *response.body_mut() = Body::empty();
        }
        Some(response)
    }
}
#[derive(Clone)]
pub struct OriginPolicy {
    pub config: ClientConfig,
    authority: String,
    browser_origin: String,
}
impl OriginPolicy {
    pub fn new(address: SocketAddr) -> Result<Self, String> {
        if address.port() == 0
            || ![
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V6(Ipv6Addr::LOCALHOST),
            ]
            .contains(&address.ip())
        {
            return Err("canonical numeric loopback address required".into());
        }
        let authority = address.to_string();
        // Browsers omit the default port in Host and Origin. Bootstrap/config
        // retain the explicit SocketAddr spelling, including :80.
        let browser_authority = if address.port() == 80 {
            match address.ip() {
                IpAddr::V4(_) => "127.0.0.1".into(),
                IpAddr::V6(_) => "[::1]".into(),
            }
        } else {
            authority.clone()
        };
        Ok(Self {
            config: ClientConfig {
                client_config_version: 1,
                server_origin: format!("http://{authority}"),
            },
            authority: browser_authority.clone(),
            browser_origin: format!("http://{browser_authority}"),
        })
    }
    pub fn permits(&self, headers: &HeaderMap) -> bool {
        fn one<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, ()> {
            let mut values = headers.get_all(name).iter();
            let first = values
                .next()
                .map(|v| v.to_str().map_err(|_| ()))
                .transpose()?;
            if values.next().is_some() {
                return Err(());
            }
            Ok(first)
        }
        one(headers, "host") == Ok(Some(self.authority.as_str()))
            && matches!(one(headers, "origin"), Ok(None) | Ok(Some(_)))
            && one(headers, "origin").is_ok_and(|v| v.is_none_or(|v| v == self.browser_origin))
            && one(headers, "sec-fetch-site")
                .is_ok_and(|v| v.is_none_or(|v| matches!(v, "same-origin" | "none")))
    }
}
