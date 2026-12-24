//! Derived capability tiers.
//!
//! A definition earns a tier only when all its capabilities and checked
//! execution paths have earned it. The three reviews above Executes are
//! independent. No card identity or profile participates in the decision.
//!
//! | Tier | Earned when | Admits to |
//! | --- | --- | --- |
//! | [`ExecutionTier::Executes`] | the operation has an interpreter arm and a rules test | headless pods |
//! | [`ExecutionTier::HeadlessQualified`] | it ran in the pod parity corpus with state validation and snapshot round trips | analytics and paired runs |
//! | [`ExecutionTier::Search`] | its hidden-information behavior is reviewed for the sampler | search |
//! | [`ExecutionTier::Hosting`] | every decision it raises has source labels and a client control | hosting |
use super::*;
use crate::{AcceptedArchive, Capability, Definition, FunctioningZone, Instruction, SpellProgram};

mod executes;
pub(crate) use executes::labels_fit;
#[doc(hidden)]
pub fn check_executes_program(
    p: &SpellProgram,
    context: Context,
    zone: FunctioningZone,
    event: Option<&EventPattern>,
    announced_x: bool,
) -> Result<(), String> {
    executes::program(p, context, zone, event, announced_x)
}
pub(in crate::kir) use executes::given_cost_admitted;
pub(super) use executes::{modal_shape, validate_resolution_targets};

/// CR 113.3: the `Executes` tier of a definition: its card shell and every
/// non-kernel surface has an executor ([`executes`]) and every kernel node
/// checks in its own context ([`check`](super::check)).
pub(crate) fn inspect_executable_source<T>(
    d: &Definition,
    archive: Option<&AcceptedArchive>,
    inspect: impl FnOnce(&serde_json::Value) -> T,
) -> Result<T, String> {
    executes::validate(d, archive, inspect)
}

/// CR 614.6, 615.5: a replacement's body is an ordinary instruction program
/// that reads its event as a trigger would. It announces nothing (CR 601.2c),
/// and no lasting effect, later trigger or cast takes it as its origin yet.
pub(crate) fn validate_body(
    replacement: &Replacement,
    source_zone: FunctioningZone,
) -> Result<(), String> {
    let Some(body) = &replacement.then else {
        return Ok(());
    };
    let lasting = body.any_node(&mut |node| match node {
        Node::Delayed { .. } | Node::Reflexive { .. } => true,
        Node::Do(verb) if verb.entry_changes().is_some() => true,
        Node::Do(verb) => matches!(
            verb,
            Verb::Continuous(_)
                | Verb::SetCombatRules { .. }
                | Verb::InstallReplacement { .. }
                | Verb::InstallRule { .. }
                | Verb::GrantPlay { .. }
                | Verb::AdditionalLandPlays { .. }
                | Verb::Play { .. }
                | Verb::CreateEmblem { .. }
                | Verb::ExchangeLife { .. }
                | Verb::ExchangeControl { .. }
        ),
        _ => false,
    });
    if lasting {
        return Err("lasting effect".into());
    }
    executes::program(
        &SpellProgram::body(Node::clone(body), 0),
        Context::Triggered,
        source_zone,
        replacement.body_event().as_ref(),
        false,
    )
}

/// [`inspect_executable_source`] for a definition detached from its source text.
pub(crate) fn validate_detached(d: &Definition) -> Result<(), String> {
    executes::validate_detached(d)
}

/// One admission tier (see the module table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionTier {
    Executes,
    HeadlessQualified,
    Search,
    Hosting,
}

/// The tiers an executor, capability or definition has earned. `Executes` is
/// implied by existence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tiers {
    headless_qualified: bool,
    search: bool,
    hosting: bool,
}

impl Tiers {
    /// Executes only: no review beyond the interpreter arm and rules test.
    pub const EXECUTES: Self = Self {
        headless_qualified: false,
        search: false,
        hosting: false,
    };
    /// Every review passed.
    pub const ALL: Self = Self {
        headless_qualified: true,
        search: true,
        hosting: true,
    };
    /// Reviewed for search and hosting, not yet run in the parity corpus.
    pub const SEARCH_HOSTING: Self = Self {
        headless_qualified: false,
        search: true,
        hosting: true,
    };
    /// Reviewed for hosting only.
    pub const HOSTING: Self = Self {
        headless_qualified: false,
        search: false,
        hosting: true,
    };

    pub fn admits(self, tier: ExecutionTier) -> bool {
        match tier {
            ExecutionTier::Executes => true,
            ExecutionTier::HeadlessQualified => self.headless_qualified,
            ExecutionTier::Search => self.search,
            ExecutionTier::Hosting => self.hosting,
        }
    }

    /// The tiers both sides have earned.
    pub fn meet(self, other: Self) -> Self {
        Self {
            headless_qualified: self.headless_qualified && other.headless_qualified,
            search: self.search && other.search,
            hosting: self.hosting && other.hosting,
        }
    }
}

/// The tiers reviewed for each capability. The combined requirements of a
/// definition also include the qualification of its checked executors.
pub fn surface_tiers(capability: Capability) -> Tiers {
    use Capability as C;
    match capability {
        C::TemporaryPowerToughnessV1
        | C::NormalLayoutV1
        | C::BasicLandManaV1
        | C::LandPlayV1
        | C::BaseCreatureV1
        | C::CommanderIdentityV1
        | C::CastInstantV1
        | C::CastCreatureV1
        | C::CreatureTargetV1
        | C::CastSorceryV1
        | C::ControllerDrawV1
        | C::OpponentTargetV1
        | C::TargetPlayerSacrificeCreatureV1
        | C::AnyPlayerTargetV1
        | C::LifeGainV1
        | C::LifeLossV1
        | C::TriggeredAbilityV1
        | C::SelfEntersBattlefieldV1
        | C::OtherCreatureEntersBattlefieldV1
        | C::CreatureDiesV1
        | C::DefenderV1
        | C::ComposedAbilityV1 => Tiers::ALL,
        C::PlaneswalkerV1 => Tiers::EXECUTES,
        C::CastEnchantmentV1
        | C::OwnerHandMoveV1
        | C::OwnerLibraryTopMoveV1
        | C::ActivatedAbilityV1
        | C::SacrificeSourceCostV1
        | C::ControllerDiscardV1
        | C::StackSpellTargetV1
        | C::StackAbilityTargetV1
        | C::CounterStackObjectV1
        | C::TapSourceCostV1
        | C::OrderCostsV1
        | C::ManaActivationCostV1
        | C::AnyDamageTargetV1
        | C::NoncombatDamageV1
        | C::SelfDiesV1 => Tiers::SEARCH_HOSTING,
        C::ModalChoiceV1
        | C::ModalDoubleFacedV1
        | C::TransformingDoubleFacedV1
        | C::SplitV1
        | C::AdventurerV1
        | C::PreparationV1
        | C::TransformSourceV1
        | C::PhaseOutV1
        | C::ClearStatusV1
        | C::FaceDownCastV1
        | C::GrantedManaAbilitiesV1
        | C::GrantedActivatedAbilitiesV1
        | C::DamagePreventionV1
        | C::DamageBudgetPreventionV1
        | C::StaticDamageReplacementV1
        | C::QuantityReplacementV1
        | C::UnpreventableDamageV1
        | C::ActivationProhibitionV1
        | C::PlayerRestrictionV1
        | C::PlayerKeywordsV1
        | C::EmblemsV1
        | C::RetargetStackObjectV1
        | C::CharacteristicPowerToughnessV1
        | C::MinusOneCountersV1
        | C::KeywordCountersV1
        | C::StunCountersV1
        | C::ShieldCountersV1
        | C::StaticDestructionReplacementV1
        | C::FinalityCountersV1
        | C::SagaV1
        | C::NamedCountersV1 => Tiers::EXECUTES,
        C::CastArtifactV1
        | C::PermanentManaV1
        | C::CompositeActivationCostV1
        | C::FlyingV1
        | C::ReachV1
        | C::VigilanceV1
        | C::HasteV1
        | C::LifelinkV1
        | C::DeathtouchV1
        | C::TrampleV1
        | C::FirstStrikeV1
        | C::DoubleStrikeV1
        | C::MenaceV1
        | C::CreatureTokensV1
        | C::PlusOneCountersV1
        | C::DestroyCreatureV1
        | C::GraveyardRecursionV1
        | C::CreatureAnthemV1
        | C::TargetPlayerDrawV1
        | C::AttachmentsV1 => Tiers::HOSTING,
        C::PredefinedArtifactTokensV1
        | C::PlayerGraveyardShuffleV1
        | C::ProtectionFromEverythingV1
        | C::BasicLandwalkV1
        | C::EvasionKeywordsV1
        | C::FixedColorProtectionV1
        | C::QualityProtectionV1
        | C::CastHistoryV1
        | C::CastManaValueSweepV1
        | C::CastTriggerV1
        | C::CastColorPredicateV1
        | C::CastSubtypePredicateV1
        | C::SourceTapTriggerV1
        | C::AttackTriggerV1
        | C::DamageTriggerV1
        | C::SourceDamageTriggerV2
        | C::EventPlayerDiscardV1
        | C::EventPlayerSacrificeV1
        | C::FilteredDamageTriggerV1
        | C::DamageControllerDiscardV1
        | C::EventPlayerRecipientV1
        | C::UntapControllerLandsV1
        | C::StepBeginningTriggerV1
        | C::ContinuousStaticsV1
        | C::RuleStaticsV1
        | C::TemporaryCombatProhibitionV1
        | C::ResolvedControlV1
        | C::ResolvedCharacteristicsV1
        | C::EntryChoiceV1
        | C::EntryCountersV1
        | C::ConditionalEntryTappedV1
        | C::EntryLifePaymentV1
        | C::EntryRevealV1
        | C::EntryGiftV1
        | C::EntersTappedV1
        | C::TypedNonbasicIntrinsicManaV1
        | C::FlashV1
        | C::EnterAsCopyV1
        | C::TappedPermanentTargetV1
        | C::PowerFilteredRemovalV1
        | C::UntapPermanentV1
        | C::OptionalObjectTargetV1
        | C::TapPermanentV1
        | C::ActivatedTapPermanentV1
        | C::ActivatedCreatureTapV1
        | C::TapSourceDestroyV1
        | C::TapSourceUntapCreatureV1
        | C::ActivatedPermanentOwnerHandV1
        | C::ActivatedArtifactDrawV1
        | C::PermanentOwnerHandMoveV1
        | C::FixedMillProgramV1
        | C::ControllerCountedDrawV1
        | C::ControlledCreatureSpellCopyV1
        | C::PayLifeCostV1
        | C::DiscardSourceCostV1
        | C::ExileSourceCostV1
        | C::VehicleV1
        | C::ChosenObjectCostV1
        | C::PlayerOrPlaneswalkerTargetV1
        | C::KernelControlV1
        | C::ResolutionObjectChoiceV1
        | C::TargetCharacteristicsV1
        | C::OptionalTargetGroupV1
        | C::CountedTargetGroupV1
        | C::EntryGraveyardExileV1
        | C::ControlledLandEntryV1
        | C::IndestructibleV1
        | C::ActivatedSourceKeywordGrantV1
        | C::FightV1
        | C::PopulateV1
        | C::PermanentCopyTokensV1
        | C::FlankingV1
        | C::DecayedV1
        | C::PlayerCountersV1
        | C::RegenerationShieldV1
        | C::ResolvedMoveReplacementV1
        | C::CoinFlipV1
        | C::DiceRollV1
        | C::RandomChoiceV1
        | C::VoteV1
        | C::ProliferateV1
        | C::MultiTypeCreatureTokensV1
        | C::GraveyardCardTargetV1
        | C::OwnGraveyardCardReturnV1
        | C::SearchLibraryTopV1
        | C::SearchSplitBasicLandsV1
        | C::OwnerLibraryBottomMoveV1
        | C::OwnerLibraryShuffleMoveV1
        | C::ResolutionCardChoiceV1
        | C::PermanentRemovalV1
        | C::SacrificeV1
        | C::FixedArtifactSacrificeCostV1
        | C::BoardWipesV1
        | C::SelfSpellProtectionV1
        | C::StackActionRestrictionV1
        | C::ExilePlayPermissionV1
        | C::ResolutionCastV1
        | C::GraveyardPlayPermissionV1
        | C::LibraryTopPermissionV1
        | C::PlayerAttachmentsV1
        | C::LinkedZoneReturnV1
        | C::PlayerDesignationV1
        | C::DayNightV1
        | C::LibraryExileUntilV1
        | C::AnnouncedXDrawV1
        | C::AnnouncedXEffectsV1
        | C::TargetPlayerDiscardV1
        | C::RandomPlayerDiscardV1
        // CR 603.4: opened with its executor and rules tests; no review yet.
        | C::InterveningIfV1
        | C::ResolutionTriggerV1
        | C::EventTriggerV1
        | C::StateTriggerV1
        | C::TriggerTurnHistoryV1
        | C::TriggerEventConditionV1
        | C::SacrificeSourceV1
        | C::OpeningHandActionV1
        | C::HandExileV1
        | C::SuspendV1
        | C::LevelCountersV1
        | C::TimeCountersV1 => Tiers::EXECUTES,
    }
}

/// CR 601.2h, 118.8: only a printed additional cost of one chosen object
/// names a cost object.
pub(crate) fn spell_cost_object(d: &Definition) -> bool {
    d.printed_cost_object()
        .is_some_and(crate::kir::Things::single)
}

/// CR 602.2b, 118.8: an activation's cost records exactly one object when it
/// sacrifices, discards, exiles, reveals, taps or returns one chosen object.
pub(crate) fn activation_cost_object(a: &crate::ActivatedAbility) -> bool {
    let mut chosen = a.cost().terms.all_things();
    chosen.next().is_some_and(crate::kir::Things::single) && chosen.next().is_none()
}

/// Review of a definition’s checked execution paths, independent of its
/// declared capabilities. Every instruction still checks in its own context
/// when another program or cast path already limits the result to Executes.
fn definition_execution_tiers(d: &Definition) -> Result<Tiers, KirError> {
    let mut tiers = ability_execution_tiers(d)?;
    executes::surfaces(d).map_err(KirError::Unaudited)?;
    if !reviewed_cast_and_activation_paths(d) {
        tiers = Tiers::EXECUTES;
    }
    for face in d.back_face.iter().chain(&d.fused) {
        tiers = tiers.meet(definition_execution_tiers(face)?);
    }
    // CR 709.5: a Room's lock states execute as its halves do.
    for state in d
        .room
        .iter()
        .flat_map(|room| [&room.locked, &room.unlocked])
    {
        tiers = tiers.meet(definition_execution_tiers(state)?);
    }
    Ok(tiers)
}

/// CR 111.3, 602.2, 603.1, 605.3: a token recipe's abilities check as the
/// same abilities printed on a permanent: their programs, mana rows,
/// activation and trigger surfaces, and statics (CR 111.4). A token has no
/// printed card shell.
pub(super) fn token_ability_tiers(d: &Definition) -> Result<Tiers, KirError> {
    let tiers = ability_execution_tiers(d)?;
    executes::ability_surfaces(d).map_err(KirError::Unaudited)?;
    for a in &d.static_abilities {
        a.validate_static(d).map_err(KirError::Unaudited)?;
    }
    Ok(tiers)
}

/// The kernel programs and mana rows of a face's abilities, each checked in
/// its own context.
fn ability_execution_tiers(d: &Definition) -> Result<Tiers, KirError> {
    let mut tiers = Tiers::ALL;
    let mut add = |p: &SpellProgram,
                   context: Context,
                   source_zone: FunctioningZone,
                   event: Option<&EventPattern>,
                   announced_x: bool,
                   single_cost_object: bool,
                   exiles_source: bool,
                   chosen_counter_removal: bool,
                   granted: bool,
                   in_combat: bool,
                   links: Links|
     -> Result<(), KirError> {
        let env = Env {
            cast_options: &d.cast_options,
            given: granted.then(|| d.option_given_with(p)).flatten(),
            in_combat,
            links,
            aura: d.characteristics.subtypes.iter().any(|s| s == "Aura"),
            context,
            source_zone,
            targets: &p.targets,
            event,
            // CR 107.3a, 602.2b: a spell or an activated ability announces
            // its own X.
            announced_x,
            divided: p.division.is_some(),
            single_cost_object,
            exiles_source,
            chosen_counter_removal,
            granted,
        };
        let mut names = Names::default();
        for (index, Instruction::Kernel { node, .. }) in p.instructions.iter().enumerate() {
            let last = index + 1 == p.instructions.len();
            tiers = tiers.meet(check_next(node, &env, &mut names, last)?.tiers);
        }
        Ok(())
    };
    for p in d.spell_programs() {
        add(
            p,
            Context::Spell,
            FunctioningZone::Stack,
            None,
            d.cost_announces_x(),
            spell_cost_object(d),
            false,
            false,
            false,
            false,
            Links::default(),
        )?;
    }
    for a in &d.activated {
        for p in a.programs() {
            add(
                p,
                Context::Activated,
                a.functioning_zone,
                None,
                a.cost().announces_x(),
                activation_cost_object(a),
                a.cost().terms.source_act(crate::kir::Act::Exile),
                a.cost().terms.picked_removal().is_some(),
                false,
                a.only_in_combat(),
                Links::of(d).revealed_by(a.cost()),
            )?;
        }
    }
    for a in &d.triggered {
        for p in a.programs() {
            add(
                p,
                Context::Triggered,
                a.functioning_zone,
                a.condition.event(),
                d.trigger_reads_x(a),
                false,
                false,
                false,
                false,
                a.condition.only_in_combat(),
                Links::of(d),
            )?;
        }
    }
    for a in &d.mana_abilities {
        if let Some(p) = &a.then {
            add(
                p,
                Context::Activated,
                FunctioningZone::Battlefield,
                None,
                false,
                false,
                false,
                false,
                false,
                false,
                Links::of(d),
            )?;
        }
    }
    // CR 113.10a, 201.5a: a granted activated ability checks as its
    // recipient's activation, where `Ref::Grantor` names the grantor.
    let granted: Vec<_> = d.granted_activated().collect();
    for a in &granted {
        for p in a.programs() {
            add(
                p,
                Context::Activated,
                a.functioning_zone,
                None,
                a.cost().announces_x(),
                activation_cost_object(a),
                a.cost().terms.source_act(crate::kir::Act::Exile),
                false,
                true,
                a.only_in_combat(),
                Links::default(),
            )?;
        }
    }
    // CR 113.10a, 603.1: a granted triggered ability checks as its holder's
    // trigger.
    let triggers: Vec<_> = d.granted_triggered().collect();
    for a in &triggers {
        for p in a.programs() {
            add(
                p,
                Context::Triggered,
                a.functioning_zone,
                a.condition.event(),
                false,
                false,
                false,
                false,
                true,
                a.condition.only_in_combat(),
                Links::default(),
            )?;
        }
    }
    for s in &d.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::Replacement { replacement },
            ..
        } = &s.effect
            && let Some(body) = &replacement.then
        {
            add(
                &SpellProgram::body(Node::clone(body), 0),
                Context::Triggered,
                s.functioning_zone,
                replacement.body_event().as_ref(),
                false,
                false,
                false,
                false,
                false,
                false,
                Links::default(),
            )?;
        }
    }
    if !granted.is_empty() || !triggers.is_empty() {
        tiers = Tiers::EXECUTES;
    }
    // CR 602.5, 603.4: a sampled world keeps no row an unsampled history
    // event reads, so search never answers such a condition.
    let conditions = d
        .triggered
        .iter()
        .flat_map(|a| [a.condition.intervening_if(), a.condition.match_if()])
        .chain(
            d.activated
                .iter()
                .map(|a| a.restriction.as_ref().and_then(|r| r.condition.as_ref())),
        )
        .chain((d.cast_restriction.iter()).map(|r| r.condition.as_ref()))
        .flatten()
        .chain((d.mana_abilities.iter()).flat_map(|a| a.production.conditions()));
    let counted = (d.mana_abilities.iter()).flat_map(|a| a.production.outputs());
    if conditions.into_iter().any(reads_unsampled_history)
        || (counted.into_iter()).any(|output| counts_unsampled_history(&output.amount))
    {
        tiers = tiers.meet(Tiers {
            search: false,
            ..Tiers::ALL
        });
    }

    for a in &d.mana_abilities {
        tiers = tiers.meet(mana_ability_tiers(a)?);
    }
    // CR 113.10a, 605.3a: each granted mana ability is checked and the
    // activation executor may offer a selection on the recipient.
    for a in d.granted_mana() {
        mana_ability_tiers(a)?;
        tiers = Tiers::EXECUTES;
    }
    if d.static_abilities.iter().any(|s| {
        matches!(&s.effect, StaticEffect::Continuous(Lasting { changes, .. })
            if changes.iter().any(|c| matches!(c, Change::AbilitiesOf { .. })))
    }) {
        tiers = Tiers::EXECUTES;
    }
    Ok(tiers)
}

/// Whether `condition` reads a history event the search projection drops,
/// at any depth.
fn reads_unsampled_history(condition: &Cond) -> bool {
    condition.any_cond(&mut |condition| match condition {
        Cond::Compare { left, right, .. } => {
            counts_unsampled_history(left) || counts_unsampled_history(right)
        }
        Cond::Exists {
            set: SetExpr::Matching { filter, .. },
        }
        | Cond::Satisfies { filter, .. } => filters_by_unsampled_history(filter),
        Cond::Among { player, players } => [player, players]
            .into_iter()
            .any(names_by_unsampled_history),
        Cond::Designated { players, .. } => names_by_unsampled_history(players),
        _ => false,
    })
}

fn counts_unsampled_history(amount: &Amount) -> bool {
    amount.any_ask(|ask| match ask {
        Ask::Past { query } => !query.event.sampled(),
        Ask::Things {
            set: SetExpr::Matching { filter, .. },
            ..
        } => filters_by_unsampled_history(filter),
        Ask::Player { who, .. } => names_by_unsampled_history(who),
        _ => false,
    })
}

fn filters_by_unsampled_history(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::History { query, .. } => !query.event.sampled(),
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => counts_unsampled_history(value),
        Atom::ControlledBy { player } | Atom::OwnedBy { player } => {
            names_by_unsampled_history(player)
        }
        Atom::AnyOf { alternatives } => alternatives.iter().any(filters_by_unsampled_history),
        _ => false,
    })
}

fn names_by_unsampled_history(who: &PlayerExpr) -> bool {
    match who {
        PlayerExpr::Where {
            players, condition, ..
        } => names_by_unsampled_history(players) || reads_unsampled_history(condition),
        PlayerExpr::OpponentsOf { player } => names_by_unsampled_history(player),
        PlayerExpr::Union { members } => members.iter().any(names_by_unsampled_history),
        _ => false,
    }
}

/// Qualification of the casting, payment and activation executors. The
/// ordinary paths have been reviewed. Alternative announcements, optional
/// payments and mana ability selection have only been qualified to execute.
fn reviewed_cast_and_activation_paths(d: &Definition) -> bool {
    !d.characteristics.is_attachment()
        && !d.cost_announces_x()
        && d.characteristics.hybrid_mana.is_empty()
        && !d.improvise
        && !d.convoke
        && !d.delve
        && d.cast_options.is_empty()
        && d.play_permission_costs().next().is_none()
        && d.face_down.is_none()
        && !d.triggered.iter().any(|t| {
            matches!(
                t.condition.intervening_if(),
                Some(Cond::Compare {
                    left: Amount::UpkeepsInControl { .. },
                    ..
                })
            )
        })
        && d.mana_abilities.len() <= 1
        && d.mana_abilities.iter().all(|a| {
            a.condition.is_none()
                && a.cost().terms.removed_counters().is_none()
                && a.cost().terms.things().is_none()
        })
        && d.activated.iter().all(reviewed_stack_activation)
}

fn reviewed_stack_activation(a: &crate::ActivatedAbility) -> bool {
    !a.cost().announces_x()
        && a.cost().hybrid().is_empty()
        && a.restriction.is_none()
        && !a.counts_as(crate::KeywordAbility::Cycling)
        && !a.cost().terms.source_act(crate::kir::Act::Exile)
        && a.cost().terms.energy().is_none()
        && a.cost().terms.removed_counters().is_none()
        && (a.cost().terms.life().is_none() || a.cost().tap_life_sacrifice())
        && a.cost().terms.things().is_none_or(|cost| {
            cost.act == crate::kir::Act::Sacrifice
                && cost.count() == Some(1)
                && cost.filters().flat_map(|filter| &filter.0).any(|atom| {
                    matches!(
                        atom,
                        Atom::Type { .. } | Atom::AnyType { .. } | Atom::Subtype { .. }
                    )
                })
                && !a.cost().terms.taps_source()
                && !cost.excludes_source()
        })
}

/// Surfaces that have yet to earn `tier` and whether a checked execution
/// path also limits the definition. Invalid definitions return their error.
pub fn unqualified(
    d: &Definition,
    tier: ExecutionTier,
) -> Result<(Vec<Capability>, bool), KirError> {
    Ok((
        d.requirements()
            .into_iter()
            .filter(|c| !surface_tiers(*c).admits(tier))
            .collect(),
        !definition_execution_tiers(d)?.admits(tier),
    ))
}

/// The tiers a definition has earned, limited by all its capabilities and
/// checked execution paths. An invalid definition earns no tier.
pub fn definition_tiers(d: &Definition) -> Result<Tiers, KirError> {
    Ok(d.requirements()
        .into_iter()
        .map(surface_tiers)
        .fold(definition_execution_tiers(d)?, Tiers::meet))
}
