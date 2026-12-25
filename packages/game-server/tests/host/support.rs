//! Shared fixture catalog, pod config, seating and temp-directory helpers for host tests.

pub(crate) fn fixture_catalog() -> mtg_contracts::Catalog {
    static CATALOG: std::sync::OnceLock<mtg_contracts::Catalog> = std::sync::OnceLock::new();
    CATALOG
        .get_or_init(|| {
            mtg_contracts::Catalog::read(include_str!(
                "../../../game-engine/tests/fixtures/expected-match-ir.json"
            ))
            .unwrap()
        })
        .clone()
}

/// Seat 0's opening observation in the shared client fixture.
pub(crate) fn opening_observation() -> mtg_core::Observation {
    let opening = include_str!("../../../game/fixtures/foundations-opening/opening-seat0.json");
    let mut opening: serde_json::Value = serde_json::from_str(opening).unwrap();
    serde_json::from_value(opening["resume"]["state"]["observation"].take()).unwrap()
}

/// The standard four-deck match, seat 0 first.
pub(crate) fn pod_config() -> mtg_core::MatchConfig {
    let first = mtg_core::PlayerId(0);
    mtg_core::MatchConfig::for_profile("commander-foundations-v1", [3; 32], first).unwrap()
}

/// Seats played by `modes`, unpaced.
pub(crate) fn seats(modes: &str) -> mtg_server::policy::Seats {
    let automation = mtg_server::policy::Automation::parse(&format!("{modes}@0"));
    mtg_server::policy::Seats::scripted(automation.unwrap())
}

pub(crate) struct TempDir(pub(crate) std::path::PathBuf);
impl TempDir {
    pub(crate) fn new(prefix: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
