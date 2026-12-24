use crate::{
    Capability, CardKind, CastZone, ChosenCostAction, CostTerm, Definition, FaceLayout,
    FunctioningZone, HandExiled, HybridPayment, Instruction, ObjectCost, OpeningHandAction,
    SpellProgram, StaticEffect, TargetRoute, TargetSpec, TriggeredAbility,
    activated_artifact_draw_ability, cast_subtype, fixed, kernel, kir, target_object,
};
use kir::{Atom, Context, Place, PlayerExpr, Pred, Verb};
use std::collections::BTreeSet;

impl Definition {
    pub fn requirements(&self) -> BTreeSet<Capability> {
        let mut set = BTreeSet::from([Capability::NormalLayoutV1, Capability::ComposedAbilityV1]);
        self.add_characteristic_requirements(&mut set);
        self.add_spell_requirements(&mut set);
        self.add_activated_requirements(&mut set);
        self.add_triggered_and_static_requirements(&mut set);
        self.add_face_requirements(&mut set);
        set
    }

    fn add_characteristic_requirements(&self, set: &mut BTreeSet<Capability>) {
        if self.attaches() {
            set.insert(Capability::AttachmentsV1);
        }
        if self.characteristics.is_aura()
            && self
                .spell
                .as_ref()
                .is_some_and(|spell| spell.targets.first().is_some_and(TargetSpec::is_player))
        {
            set.insert(Capability::PlayerAttachmentsV1);
        }
        match self.characteristics.kind {
            // CR 308.1: no independent cast capability. Admission rejects
            // Kindred as a primary type.
            CardKind::Kindred => {}
            CardKind::Land => {
                set.insert(Capability::LandPlayV1);
                if self.characteristics.basic {
                    set.insert(Capability::BasicLandManaV1);
                } else if !self.characteristics.subtypes.is_empty() {
                    set.insert(Capability::TypedNonbasicIntrinsicManaV1);
                }
            }
            CardKind::Creature => {
                set.extend([Capability::BaseCreatureV1, Capability::CastCreatureV1]);
                if self.characteristics.legendary {
                    set.insert(Capability::CommanderIdentityV1);
                }
            }
            CardKind::Artifact => {
                set.insert(Capability::CastArtifactV1);
            }
            CardKind::Planeswalker => {
                set.insert(Capability::PlaneswalkerV1);
            }
            CardKind::Enchantment => {
                set.insert(Capability::CastEnchantmentV1);
            }
            CardKind::Instant | CardKind::Sorcery => {
                set.insert(if self.characteristics.kind == CardKind::Instant {
                    Capability::CastInstantV1
                } else {
                    Capability::CastSorceryV1
                });
            }
        }
        for kind in &self.characteristics.additional_types {
            match kind {
                CardKind::Artifact if self.characteristics.kind != CardKind::Land => {
                    set.insert(Capability::CastArtifactV1);
                }
                CardKind::Enchantment => {
                    set.insert(Capability::CastEnchantmentV1);
                }
                _ => {}
            }
        }
        if self.characteristics.subtypes == ["Vehicle"] {
            set.insert(Capability::VehicleV1);
        }
    }

    fn add_spell_requirements(&self, set: &mut BTreeSet<Capability>) {
        if self.modal_spell.is_some()
            || self.activated.iter().any(|a| a.modal.is_some())
            || self.triggered.iter().any(|a| a.modal.is_some())
        {
            set.insert(Capability::ModalChoiceV1);
        }
        for delayed in self
            .cast_options
            .iter()
            .filter_map(|option| option.completion.as_ref()?.delayed.as_ref())
        {
            set.extend(kir::node_capabilities(delayed));
            // The delayed node announces no targets of its own.
            kir::copy_capabilities(&[], delayed, set);
        }
        if let Some(node) = &self.rebound {
            set.extend(kir::node_capabilities(node));
            kir::copy_capabilities(&[], node, set);
        }
        for program in self.spell_programs() {
            add_program_requirements(set, program);
        }
        // CR 601.2h: printed and permission-specific nonmana terms can
        // make the order of settlement a choice after mana is allocated.
        let phyrexian = self
            .characteristics
            .hybrid_mana
            .iter()
            .chain(self.cast_options.iter().flat_map(|option| &option.hybrid))
            .any(|symbol| symbol.colors.contains(&HybridPayment::PayTwoLife));
        let graveyard = self
            .opening(CastZone::Graveyard)
            .map_or(0, |(_, option)| option.terms.len());
        let announced = self
            .cast_options
            .iter()
            .filter(|option| option.announced() && !option.branch() && !option.terms.is_empty())
            .count()
            + usize::from(
                (self.cast_options.iter())
                    .any(|option| option.branch() && !option.terms.is_empty()),
            );
        let may_order = |mode: &[CostTerm]| {
            let count = self.required_terms().count()
                + announced
                + mode
                    .iter()
                    .filter(|term| !matches!(term, CostTerm::Mana { .. }))
                    .count();
            let route = (self.play_permission_costs())
                .map(|cost| cost.terms.len())
                .fold(graveyard, usize::max);
            count + route > 1 || phyrexian && (count != 0 || graveyard != 0)
        };
        let modal_terms = self.modal_spell.iter().flat_map(|modal| {
            modal
                .selections
                .keys()
                .filter_map(|&mask| modal.selected_cost_terms(mask, false).ok())
        });
        if self.spell_programs().next().is_some()
            && (may_order(&[]) || modal_terms.clone().any(|terms| may_order(&terms)))
        {
            set.insert(Capability::OrderCostsV1);
        }
        if modal_terms.flatten().any(|term| {
            term.chosen_object()
                .is_some_and(|cost| cost.action == ChosenCostAction::Tap)
        }) {
            set.insert(Capability::ChosenObjectCostV1);
        }
    }

    fn add_activated_requirements(&self, set: &mut BTreeSet<Capability>) {
        if !self.mana_abilities.is_empty() {
            set.insert(Capability::PermanentManaV1);
        }
        if self.mana_abilities.iter().any(|a| a.costs.can_order()) {
            set.insert(Capability::OrderCostsV1);
        }
        if self
            .mana_abilities
            .iter()
            .any(|a| a.costs.chosen().is_some())
        {
            set.insert(Capability::ChosenObjectCostV1);
        }
        for program in self.mana_abilities.iter().filter_map(|a| a.then.as_deref()) {
            add_program_requirements(set, program);
        }
        for ability in &self.activated {
            set.insert(Capability::ActivatedAbilityV1);
            if activated_artifact_draw_ability(ability) {
                set.insert(Capability::ActivatedArtifactDrawV1);
            }
            if ability.programs().any(has_untap) {
                set.insert(Capability::TapSourceUntapCreatureV1);
            }
            if ability.programs().any(has_tap) {
                set.insert(if self.characteristics.kind == CardKind::Creature {
                    Capability::ActivatedCreatureTapV1
                } else {
                    Capability::ActivatedTapPermanentV1
                });
            }
            if ability.programs().any(has_permanent_owner_hand) {
                set.insert(Capability::ActivatedPermanentOwnerHandV1);
            }
            if ability.cost.0.as_slice() == [CostTerm::TapSource]
                && ability.programs().any(has_destroy_permanent)
            {
                set.insert(Capability::TapSourceDestroyV1);
            }
            let terms = &ability.cost;
            if terms.can_order()
                || (terms
                    .0
                    .iter()
                    .any(|term| !matches!(term, CostTerm::Mana { .. }))
                    && ability
                        .hybrid_mana
                        .iter()
                        .any(|symbol| symbol.colors.contains(&HybridPayment::PayTwoLife)))
            {
                set.insert(Capability::OrderCostsV1);
            }
            // Keep the individual qualification claims as they were before
            // the carrier was unified. Each claim names an existing surface.
            let capability = if let Some(chosen) = terms.chosen() {
                if chosen.action == ChosenCostAction::Sacrifice {
                    if chosen.fixed_count() != Some(1) {
                        set.insert(Capability::FixedArtifactSacrificeCostV1);
                    }
                    Capability::SacrificeV1
                } else {
                    Capability::ChosenObjectCostV1
                }
            } else if terms.has_source_object_cost(ChosenCostAction::Discard) {
                Capability::DiscardSourceCostV1
            } else if terms.exiles_source() {
                if ability.functioning_zone == FunctioningZone::Battlefield {
                    if terms.taps_source() {
                        set.insert(Capability::TapSourceCostV1);
                    }
                    if terms.mana().is_some() {
                        set.insert(Capability::ManaActivationCostV1);
                    }
                }
                Capability::ExileSourceCostV1
            } else if terms.tap_life_sacrifice() {
                set.extend([
                    Capability::TapSourceCostV1,
                    Capability::SacrificeSourceCostV1,
                ]);
                Capability::PayLifeCostV1
            } else {
                match terms.0.as_slice() {
                    [CostTerm::Mana { .. }] => Capability::ManaActivationCostV1,
                    [CostTerm::TapSource] => Capability::TapSourceCostV1,
                    [CostTerm::Loyalty { .. }] => Capability::PlaneswalkerV1,
                    [
                        CostTerm::Object {
                            cost:
                                ObjectCost::Source {
                                    action: ChosenCostAction::Sacrifice,
                                },
                        },
                    ] if self.characteristics.kind == CardKind::Creature => {
                        Capability::SacrificeSourceCostV1
                    }
                    _ => Capability::CompositeActivationCostV1,
                }
            };
            set.insert(capability);
            for program in ability.programs() {
                add_program_requirements(set, program);
            }
        }
    }

    fn add_triggered_and_static_requirements(&self, set: &mut BTreeSet<Capability>) {
        for ability in &self.triggered {
            set.insert(Capability::TriggeredAbilityV1);
            set.extend(trigger_capabilities(ability));
            for program in ability.programs() {
                add_program_requirements(set, program);
            }
        }
        if !self.protection_qualities.is_empty() {
            set.insert(Capability::QualityProtectionV1);
        }
        for keyword in &self.keywords {
            set.extend(keyword.name.facts().capability);
        }
        for ability in self.static_abilities.iter().chain(self.emblem_statics()) {
            set.insert(ability.effect.capability(self.characteristics.kind));
            if matches!(&ability.effect, StaticEffect::Continuous(kir::Lasting { changes, .. })
                if changes.iter().any(|c| matches!(c, kir::Change::QualityProtection { .. } | kir::Change::PlayerProtection { .. })))
            {
                set.insert(Capability::QualityProtectionV1);
            }
        }
        for program in self.permission_gains() {
            add_program_requirements(set, program);
        }
        for ability in self.granted_activated() {
            set.insert(Capability::ActivatedAbilityV1);
            for program in ability.programs() {
                add_program_requirements(set, program);
            }
        }
        for ability in self.granted_triggered() {
            set.insert(Capability::TriggeredAbilityV1);
            set.extend(trigger_capabilities(ability));
            for program in ability.programs() {
                add_program_requirements(set, program);
            }
        }
    }

    fn add_face_requirements(&self, set: &mut BTreeSet<Capability>) {
        if self.face_down.is_some() {
            set.insert(Capability::FaceDownCastV1);
        }
        if let Some(action) = &self.hand_exile {
            set.insert(Capability::HandExileV1);
            if let HandExiled::WithCounters { counter, .. } = &action.exiled {
                kir::counter_capabilities(counter, set);
            }
        }
        if let Some(action) = &self.opening_hand_action {
            set.insert(Capability::OpeningHandActionV1);
            if let OpeningHandAction::Reveal { program } = action {
                add_program_requirements(set, program);
            }
        }
        if let Some(back) = &self.back_face {
            set.insert(match self.layout {
                FaceLayout::Transforming => Capability::TransformingDoubleFacedV1,
                FaceLayout::Adventurer => Capability::AdventurerV1,
                FaceLayout::Preparation => Capability::PreparationV1,
                FaceLayout::Split => Capability::SplitV1,
                FaceLayout::Single | FaceLayout::ModalDoubleFaced => Capability::ModalDoubleFacedV1,
            });
            set.extend(back.requirements());
        }
        if let Some(fused) = &self.fused {
            set.extend(fused.requirements());
        }
        if let Some(room) = &self.room {
            set.extend(room.locked.requirements());
            set.extend(room.unlocked.requirements());
        }
    }
}

/// The reviewed event rows a triggered ability uses. Each capability names
/// one row of patterns whose detection a review covered; any other admitted
/// pattern uses the `Executes` row [`Capability::EventTriggerV1`].
fn trigger_capabilities(ability: &TriggeredAbility) -> Vec<Capability> {
    use kir::{Atom, EventPattern as E, Pred};
    let you = || PlayerExpr::you(Context::Triggered);
    let creature = Atom::Type {
        kind: CardKind::Creature,
    };
    // CR 603.8: a state trigger reads its state, not an event row.
    let Some(pattern) = ability.condition.event() else {
        return vec![Capability::StateTriggerV1];
    };
    let mut caps = vec![];
    if ability.condition.intervening_if().is_some() {
        caps.push(Capability::InterveningIfV1);
    }
    let gate = ability
        .condition
        .match_if()
        .filter(|condition| kir::HistoryQuery::compared(condition).is_none());
    if ability.condition.once_each_turn()
        || ability.condition.turn().is_some()
        || (ability.condition.match_if().is_some() && gate.is_none())
    {
        caps.push(Capability::TriggerTurnHistoryV1);
    }
    if gate.is_some() {
        caps.push(Capability::TriggerEventConditionV1);
    }
    // CR 700.4: a creature you control (optionally another, nontoken or
    // non-Spirit) dying, any creature dying, or the host of this Aura or
    // Equipment dying (CR 301.5, 303.4), keyed on the host identity atom
    // whatever card types the host is printed with.
    let host_dies = |p: &Pred| match p.0.split_first() {
        Some((
            Atom::Is {
                object: kir::Ref::AttachedTo,
            },
            types,
        )) => types.iter().all(|atom| matches!(atom, Atom::Type { .. })),
        _ => false,
    };
    let creature_dies = |p: &Pred| {
        host_dies(p) || *p == Pred(vec![creature.clone()]) || {
            let mut rest = p.0.as_slice();
            let mut take = |atom: &Atom, required: bool| match rest.split_first() {
                Some((first, tail)) if first == atom => {
                    rest = tail;
                    true
                }
                _ => !required,
            };
            take(&creature, true)
                && take(
                    &Atom::NotSubtype {
                        subtype: "Spirit".into(),
                    },
                    false,
                )
                && take(&Atom::ControlledBy { player: you() }, true)
                && take(&Atom::NotToken, false)
                && take(
                    &Atom::IsNot {
                        object: kir::Ref::Source,
                    },
                    false,
                )
                && rest.is_empty()
        }
    };
    let creates_creatures = || {
        ability.programs().flat_map(|p| &p.instructions).any(
            |Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(
                        verb,
                        kir::Verb::CreateTokens { parts, .. } if parts.iter().any(|part| matches!(&part.token, kir::TokenSpec::Recipe(recipe) if recipe.is_creature()))
                    )
                })
            },
        )
    };
    // "This or another creature" leaves "another" in the creature alternative.
    let another_creature = Pred(vec![
        creature.clone(),
        Atom::IsNot {
            object: kir::Ref::Source,
        },
    ]);
    let self_or_creature_dies = |p: &Pred| match p.0.as_slice() {
        [Atom::AnyOf { alternatives }] => match alternatives.as_slice() {
            [this, other]
                if *this == Pred::source()
                    && (creature_dies(other) || *other == another_creature) =>
            {
                Some(other.clone())
            }
            _ => None,
        },
        _ => None,
    };
    let event = match pattern {
        E::CounterThreshold { .. } if ability.chapter.is_some() => Capability::SagaV1,
        E::Enters { .. } if *pattern == E::self_enters() => Capability::SelfEntersBattlefieldV1,
        E::Enters { .. } if *pattern == E::other_creature_enters() => {
            Capability::OtherCreatureEntersBattlefieldV1
        }
        E::Enters { .. } if *pattern == E::controlled_land_enters() => {
            Capability::ControlledLandEntryV1
        }
        E::Dies { .. } if *pattern == E::self_dies() => {
            if creates_creatures() {
                caps.push(Capability::SacrificeV1);
            }
            Capability::SelfDiesV1
        }
        E::Dies { .. } if *pattern == E::opponent_creature_dies() => Capability::BoardWipesV1,
        E::Dies { object } if creature_dies(object) => {
            if object.names_you() {
                caps.push(Capability::SacrificeV1);
            }
            Capability::CreatureDiesV1
        }
        // CR 603.2c, 603.10a: "this or another creature [you control] dies" is
        // one death event matched by either reviewed row, so it carries both.
        // Only exactly [this, <creature row>]; any other union is unreviewed.
        E::Dies { object } if self_or_creature_dies(object).is_some() => {
            let other = self_or_creature_dies(object).unwrap();
            if creates_creatures() || other.names_you() {
                caps.push(Capability::SacrificeV1);
            }
            caps.push(Capability::SelfDiesV1);
            Capability::CreatureDiesV1
        }
        E::BecomesTapped {
            object,
            activator: None,
            untapped: false,
            ..
        } if *object == Pred::source() => Capability::SourceTapTriggerV1,
        E::Attacks { .. }
        | E::AttackDeclaration { .. }
        | E::AttacksAlone { .. }
        | E::AttacksWithGreaterPower { .. } => Capability::AttackTriggerV1,
        E::Cast { spell, .. } => {
            if matches!(spell.0.as_slice(), [Atom::Color { .. }]) {
                caps.push(Capability::CastColorPredicateV1);
            } else if cast_subtype::restricted(spell) {
                caps.push(Capability::CastSubtypePredicateV1);
            }
            Capability::CastTriggerV1
        }
        E::StepBegins { .. } => Capability::StepBeginningTriggerV1,
        E::DealsDamage {
            source,
            kind,
            recipient,
            permanent_recipient: None,
            ..
        } => {
            if ability.programs().any(has_controller_discard) {
                caps.push(Capability::DamageControllerDiscardV1);
            }
            if !source.0.iter().any(|a| matches!(a, Atom::Is { .. })) {
                caps.push(Capability::FilteredDamageTriggerV1);
            }
            if *kind == crate::kir::DamageKindFilter::Combat
                && *recipient == Some(PlayerExpr::EachPlayer)
            {
                Capability::DamageTriggerV1
            } else {
                Capability::SourceDamageTriggerV2
            }
        }
        _ => Capability::EventTriggerV1,
    };
    caps.push(event);
    caps
}

/// CR 701.8: a destroy of one announced permanent (the permanent-removal
/// surface), as distinct from a destroy of one announced creature.
fn target_destroy_capability(
    target: &TargetSpec,
    regeneration_forbidden: bool,
) -> Option<Capability> {
    let is = target.permanent().filter(|is| !controlled(is))?;
    Some(if !regeneration_forbidden && *is == Pred::creatures() {
        Capability::DestroyCreatureV1
    } else {
        Capability::PermanentRemovalV1
    })
}

fn has_destroy_permanent(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|instruction| {
        instruction
            .target_destroy()
            .is_some_and(|(slot, _, regeneration_forbidden, _)| {
                program.targets.get(slot as usize).is_some_and(|target| {
                    target_destroy_capability(target, regeneration_forbidden)
                        == Some(Capability::PermanentRemovalV1)
                })
            })
    })
}

/// CR 109.5: "you control" is one of the conjuncts.
fn controlled(is: &Pred) -> bool {
    (is.0.iter()).any(|atom| matches!(atom, Atom::ControlledBy { player } if player.is_you()))
}

/// What a group's kinds need of the build (CR 115.1).
fn add_target_kinds(set: &mut BTreeSet<Capability>, target: &TargetSpec) {
    if target.route() == Some(TargetRoute::Entity) {
        let creatures = (target.things.iter().flat_map(|kind| &kind.is.0)).any(|atom| match atom {
            Atom::Type { kind } => *kind == CardKind::Creature,
            Atom::AnyType { kinds } => kinds.contains(&CardKind::Creature),
            _ => false,
        });
        set.insert(if creatures {
            Capability::AnyDamageTargetV1
        } else {
            Capability::PlayerOrPlaneswalkerTargetV1
        });
        return;
    }
    for kind in &target.things {
        let is = &kind.is;
        let described = |plain: fn(&Atom) -> bool| {
            is.0.iter().any(|atom| !plain(atom) || *atom == Atom::permanent_card())
                // "Colorless".
                || (is.0.iter())
                    .filter(|atom| matches!(atom, Atom::NotColor { .. }))
                    .count()
                    == 5
                || (is.0.iter())
                    .filter(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. }))
                    .count()
                    > 1
        };
        let creature =
            is.0.iter()
                .any(|atom| matches!(atom, Atom::Type { kind } if *kind == CardKind::Creature));
        let (characteristics, capability) = match &kind.place {
            Place::Battlefield => {
                let bare = Pred::creatures();
                if is
                    .0
                    .iter()
                    .filter(
                        |atom| !matches!(atom, Atom::ControlledBy { player } if player.is_you()),
                    )
                    .ne(&bare.0)
                {
                    set.insert(Capability::PermanentRemovalV1);
                }
                if is.0.contains(&Atom::Tapped) {
                    set.insert(Capability::TappedPermanentTargetV1);
                }
                let described = described(|atom| match atom {
                    Atom::Type { .. }
                    | Atom::AnyType { .. }
                    | Atom::NotType { .. }
                    | Atom::NotColor { .. }
                    | Atom::Tapped => true,
                    Atom::ControlledBy { player } => {
                        player.is_you() || player.is_opponents_of_you()
                    }
                    _ => false,
                });
                let capability = if creature {
                    Capability::CreatureTargetV1
                } else {
                    Capability::PermanentRemovalV1
                };
                (described, capability)
            }
            Place::Cards { .. } => {
                if !is.is_empty() && *is != Pred::creatures() {
                    set.insert(Capability::PermanentRemovalV1);
                }
                let described =
                    described(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. }));
                let capability = if !target.is_own_graveyard() {
                    Capability::GraveyardCardTargetV1
                } else if is.only_creatures() {
                    Capability::GraveyardRecursionV1
                } else {
                    Capability::OwnGraveyardCardReturnV1
                };
                (described, capability)
            }
            Place::Stack { holds } => {
                if holds.abilities() {
                    set.insert(Capability::StackAbilityTargetV1);
                }
                if holds.spells {
                    set.insert(Capability::StackSpellTargetV1);
                }
                if is
                    .0
                    .iter()
                    .any(|atom| matches!(atom, Atom::ManaValue { .. }))
                {
                    set.insert(Capability::TargetCharacteristicsV1);
                }
                continue;
            }
            Place::Players { who } => (
                false,
                if *who == PlayerExpr::EachPlayer {
                    Capability::AnyPlayerTargetV1
                } else {
                    Capability::OpponentTargetV1
                },
            ),
        };
        if characteristics {
            set.insert(Capability::TargetCharacteristicsV1);
        }
        set.insert(capability);
    }
}

fn permanent_owner_hand_target(target: &TargetSpec) -> bool {
    (target.things.iter()).any(|kind| {
        kind.place == Place::Battlefield && !controlled(&kind.is) && !kind.is.only_creatures()
    })
}

fn has_permanent_owner_hand(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|instruction| match instruction.verb() {
            kernel!(Move {
                what: target_object!(target_slot),
                to: kir::Destination::OwnerHand
            }) => program
                .targets
                .get(*target_slot as usize)
                .is_some_and(permanent_owner_hand_target),
            _ => false,
        })
}

fn has_tap(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|i| {
        matches!(
            i.verb(),
            kernel!(Tap {
                what: target_object!()
            })
        )
    })
}

fn has_untap(program: &SpellProgram) -> bool {
    program.instructions.iter().any(|i| {
        matches!(
            i.verb(),
            kernel!(Untap {
                what: target_object!()
            })
        )
    })
}

fn has_controller_discard(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|i| matches!(i.verb(), Some(Verb::Discard { player, amount: Some(amount), up_to: false, random: false, what: None }) if player.is_you() && amount.as_fixed().is_some()))
}

// One primitive mapping for targeted and set grants, including schema closure.
fn add_program_requirements(set: &mut BTreeSet<Capability>, program: &SpellProgram) {
    for target in &program.targets {
        let number = &target.number;
        let least_of_more = number.fixed().is_some_and(|(least, most)| least < most);
        if least_of_more {
            set.insert(Capability::OptionalObjectTargetV1);
        }
        if number.is_several() {
            let open = number.fixed().is_none() && (number.is_optional() || number.max.is_none());
            set.insert(if least_of_more || open {
                Capability::OptionalTargetGroupV1
            } else {
                Capability::CountedTargetGroupV1
            });
        }
        add_target_kinds(set, target);
    }
    for instruction in &program.instructions {
        let Instruction::Kernel { node, .. } = instruction;
        set.extend(kir::node_capabilities(node));
        kir::copy_capabilities(&program.targets, node, set);
        add_kernel_leaf_requirements(set, &program.targets, node);
        for program in
            (node.resolution_followup().into_iter()).flat_map(kir::Node::created_programs)
        {
            add_program_requirements(set, program);
        }
    }
}

fn add_kernel_leaf_requirements(
    set: &mut BTreeSet<Capability>,
    targets: &[TargetSpec],
    node: &kir::Node,
) {
    let target = |slot: u32| targets.get(slot as usize);
    kir::visit_verbs(node, &mut |verb| {
        let capability = match verb {
            Verb::Draw {
                player: player @ kir::PlayerExpr::Is { .. },
                amount: amount @ fixed!(_),
            } => {
                if !player.is_you() {
                    Capability::TargetPlayerDrawV1
                } else if amount.is_reviewed_fixed_draw() {
                    Capability::ControllerDrawV1
                } else {
                    Capability::ControllerCountedDrawV1
                }
            }
            Verb::Discard { player, .. } if player.is_you() => Capability::ControllerDiscardV1,
            Verb::Destroy {
                what: target_object!(slot),
                regeneration_forbidden,
            } => match target(*slot)
                .and_then(|target| target_destroy_capability(target, *regeneration_forbidden))
            {
                Some(capability) => capability,
                None => return,
            },
            Verb::Move {
                what: target_object!(slot),
                to: kir::Destination::OwnerHand,
            } if target(*slot).is_some_and(permanent_owner_hand_target) => {
                Capability::PermanentOwnerHandMoveV1
            }
            Verb::GainLife { player, amount } | Verb::LoseLife { player, amount }
                if player.is_target() && amount.is_announced_x() =>
            {
                Capability::AnnouncedXEffectsV1
            }
            _ => return,
        };
        set.insert(capability);
    });
}
