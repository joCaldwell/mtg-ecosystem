//! Catalog preparation, witness scenario setup, and scoped white-box harness hooks.

use super::FixtureCatalog;
use crate::engine::{
    Game, Object, ObjectBefore, ObjectId, Prepared, SampledWorldProjection, ScenarioConfig,
    capacities, history_query,
};
use mtg_contracts::{
    CURRENT_IR_VERSION, Catalog, Definition, RULES_EDITION, RULES_SHA256, Sha256Sink, canonical,
    digest,
};

thread_local! {
    static SACRIFICE_REPLACEMENT_SUBJECT: std::cell::Cell<Option<ObjectId>> =
        const { std::cell::Cell::new(None) };
}

/// Inject a quantity replacement request before this activation sacrifice.
/// The CR 616 engine handles the request, including suspend and replay.
pub fn with_sacrifice_replacement<T>(subject: ObjectId, witness: impl FnOnce() -> T) -> T {
    struct RestoreSubject(Option<ObjectId>);
    impl Drop for RestoreSubject {
        fn drop(&mut self) {
            SACRIFICE_REPLACEMENT_SUBJECT.set(self.0);
        }
    }
    let _restore = RestoreSubject(SACRIFICE_REPLACEMENT_SUBJECT.replace(Some(subject)));
    witness()
}

pub(crate) fn sacrifice_replacement_subject(object: ObjectId) -> bool {
    SACRIFICE_REPLACEMENT_SUBJECT.get() == Some(object)
}

/// Facts committed for one seat in the current turn, including facts for
/// seats that have left the game.
pub fn turn_history(
    game: &Game,
    player: usize,
) -> impl Iterator<Item = &history_query::HistoryFact> {
    game.state
        .rules
        .history
        .records
        .iter()
        .filter(move |row| {
            row.turn == game.state.rules.turn.number && usize::from(row.player.0) == player
        })
        .map(|row| &row.fact)
}

/// A definition validated once alongside its exact canonical JSON bytes.
#[derive(Clone)]
pub struct ValidatedDefinition {
    definition: Definition,
    canonical: std::sync::Arc<[u8]>,
}

impl ValidatedDefinition {
    /// Validate `definition` and precompute its canonical JSON bytes once.
    #[track_caller]
    pub fn new(definition: Definition) -> Self {
        definition.validate().expect("valid witness definition");
        let bytes = canonical(&definition)
            .expect("canonical witness definition")
            .into_bytes();
        Self {
            definition,
            canonical: std::sync::Arc::from(bytes),
        }
    }

    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    pub fn into_definition(self) -> Definition {
        self.definition
    }
}

/// A validated, digested catalog shared immutably across test scenarios.
/// Construction validates and hashes once; callers can only read or clone the
/// inner `Catalog`, so one test can never mutate a shared catalog.
#[derive(Clone)]
pub struct PreparedCatalog {
    catalog: std::sync::Arc<Catalog>,
    digest: String,
}

impl PreparedCatalog {
    pub fn new(catalog: Catalog) -> Self {
        catalog.validate().expect("valid witness catalog");
        let digest = digest(&catalog).unwrap();
        Self {
            catalog: std::sync::Arc::new(catalog),
            digest,
        }
    }

    fn from_validated_with_digest(catalog: Catalog, digest: String) -> Self {
        assert!(
            catalog.schema_version == CURRENT_IR_VERSION
                && catalog.rules_edition == RULES_EDITION
                && catalog.rules_sha256 == RULES_SHA256,
            "unsupported IR version or rules snapshot"
        );
        assert!(
            catalog
                .definitions
                .windows(2)
                .all(|w| w[0].oracle_id < w[1].oracle_id),
            "catalog is not canonically ordered"
        );
        Self {
            catalog: std::sync::Arc::new(catalog),
            digest,
        }
    }

    /// Merge already-validated definitions (with their precomputed canonical JSON
    /// bytes) into `FixtureCatalog::Witness` without re-validating or
    /// re-serializing the 58 base definitions.
    pub fn merge_witness_validated(defs: impl IntoIterator<Item = ValidatedDefinition>) -> Self {
        use std::sync::{Arc, OnceLock};
        struct WitnessBase {
            entries: Vec<(Definition, Arc<[u8]>)>,
            suffix: Box<[u8]>,
        }
        static BASE: OnceLock<WitnessBase> = OnceLock::new();
        let base = BASE.get_or_init(|| {
            let cat = FixtureCatalog::Witness.get();
            let entries: Vec<_> = cat
                .definitions
                .iter()
                .map(|d| {
                    (
                        d.clone(),
                        Arc::<[u8]>::from(canonical(d).unwrap().into_bytes()),
                    )
                })
                .collect();
            let suffix = format!(
                "],\"rules_edition\":{},\"rules_sha256\":{},\"schema_version\":{}}}",
                canonical(&cat.rules_edition).unwrap(),
                canonical(&cat.rules_sha256).unwrap(),
                cat.schema_version,
            )
            .into_bytes()
            .into_boxed_slice();
            let mut sink = Sha256Sink::new();
            sink.update(b"{\"definitions\":[");
            for (i, (_, bytes)) in entries.iter().enumerate() {
                if i != 0 {
                    sink.update(b",");
                }
                sink.update(bytes);
            }
            sink.update(&suffix);
            assert_eq!(sink.finalize_hex(), digest(cat).unwrap());
            WitnessBase { entries, suffix }
        });
        let mut entries = base.entries.clone();
        for validated in defs {
            entries.retain(|(existing, _)| existing.oracle_id != validated.definition.oracle_id);
            entries.push((validated.definition, validated.canonical));
        }
        entries.sort_by(|(a, _), (b, _)| a.oracle_id.cmp(&b.oracle_id));
        let mut sink = Sha256Sink::new();
        sink.update(b"{\"definitions\":[");
        for (i, (_, bytes)) in entries.iter().enumerate() {
            if i != 0 {
                sink.update(b",");
            }
            sink.update(bytes);
        }
        sink.update(&base.suffix);
        let template = FixtureCatalog::Witness.get();
        let catalog = Catalog {
            schema_version: template.schema_version,
            rules_edition: template.rules_edition.clone(),
            rules_sha256: template.rules_sha256.clone(),
            definitions: entries.into_iter().map(|(d, _)| d).collect(),
        };
        Self::from_validated_with_digest(catalog, sink.finalize_hex())
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

impl From<Catalog> for PreparedCatalog {
    fn from(catalog: Catalog) -> Self {
        Self::new(catalog)
    }
}

/// Construct a private rules witness from validated definitions and an explicit board.
pub fn witness_scenario(catalog: impl Into<PreparedCatalog>, config: ScenarioConfig) -> Prepared {
    let PreparedCatalog {
        catalog,
        digest: catalog_digest,
    } = catalog.into();
    for card in &config.cards {
        assert!(
            catalog.definition_by_oracle_id(&card.oracle_id).is_some(),
            "missing witness definition {}",
            card.oracle_id
        );
    }
    Prepared {
        listings: Default::default(),
        catalog_digest,
        profile_digest: digest(&config).unwrap(),
        catalog,
        config,
        match_source: None,
        names: None,
        stack_limit: None,
    }
}

/// Exercise the same stack-capacity boundary with a small replayable board.
pub fn limit_stack(mut prepared: Prepared, limit: usize) -> Prepared {
    assert!(limit > 0 && limit <= capacities::STACK_LIMIT);
    prepared.stack_limit = Some(limit);
    prepared.profile_digest = digest(&(&prepared.profile_digest, limit)).unwrap();
    prepared
}

/// A copy of `prepared` whose `oracle_id` definition `edit` changes, with
/// its catalog digest recomputed and no admission: reader tests of a saved
/// row that no admitted definition can produce yet (a restored game must
/// carry the copy's `catalog_digest`). Test-only; production never admits
/// a catalog this way.
pub fn unadmitted_definition(
    prepared: &Prepared,
    oracle_id: &str,
    edit: impl FnOnce(&mut Definition),
) -> Prepared {
    let mut prepared = prepared.clone();
    let catalog = std::sync::Arc::make_mut(&mut prepared.catalog);
    edit(
        catalog
            .definitions
            .iter_mut()
            .find(|d| d.oracle_id == oracle_id)
            .unwrap_or_else(|| panic!("missing definition {oracle_id}")),
    );
    prepared.catalog_digest = digest(&*prepared.catalog).unwrap();
    prepared
}

pub fn restored_object(before: &ObjectBefore) -> Object {
    before.restored_object()
}

pub fn with_fixture_entry_allowed<R>(f: impl FnOnce() -> R) -> R {
    crate::engine::battlefield_entry::with_fixture_entry_allowed(f)
}

pub fn projection_timestamps(
    projection: &SampledWorldProjection,
) -> crate::projection::ProjectionTimestamps {
    projection.projection_timestamps()
}
