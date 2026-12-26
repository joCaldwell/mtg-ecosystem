use crate::{
    AcceptedArchive, ActivatedAbility, Capability, CardFace, CastForm, CastOption, CastOptionKey,
    CastRole, CastZone, Characteristics, FaceDownCast, FaceLayout, FunctioningZone,
    HandExileAction, Instruction, Keyword, ManaAbility, ModalSpell, OpeningHandAction, PaidOptions,
    RoomStates, SourceLabels, SourceProvenance, SpellProgram, SpendOnly, StaticAbility,
    StepAbility, TokenRecipe, TriggeredAbility, grant_step_abilities, is_grant_step, kir,
    step_grants,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// CR 100.2a, 113.6n: the printed rule replaces the format's default
/// for this English name. No maximum means any number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeckLimit {
    pub block: u32,
    pub maximum: Option<std::num::NonZeroU32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck_limit: Option<DeckLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prototype: Option<crate::PrototypeBox>,
    /// How `back_face` relates to this front face.
    #[serde(default, skip_serializing_if = "FaceLayout::is_single")]
    pub layout: FaceLayout,
    /// The other printed part of a two-part card: a double-faced card's back
    /// face, an adventurer's Adventure, or a split card's right half. Only the root
    /// definition owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_face: Option<Box<Definition>>,
    /// CR 702.102b-d: a split card with fuse cast as both halves: the
    /// combined characteristics and the left half's instructions then the
    /// right half's, lowered as one program. Only a split root owns it, and
    /// [`Definition::faces`] never offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fused: Option<Box<Definition>>,
    /// CR 709.5, 709.5c: a Room's battlefield values with neither or both
    /// halves unlocked; one unlocked half is this root or `back_face`. Only
    /// a split root with a shared type line owns it, and
    /// [`Definition::faces`] never offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Box<RoomStates>>,
    /// Offline compiler-owned labels; absent on historical IR and synthetic definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_labels: Option<SourceLabels>,
    /// CR 118.8-9, 601.2b: every way to cast this face besides its printed
    /// mana cost and every additional cost of its cast ([`CastOptionKey`]
    /// states the order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_options: Vec<CastOption>,
    /// CR 702.127a: this split half may be cast from its owner's graveyard
    /// and only from there. That cast is exiled as it leaves the stack.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub only_from_graveyard: bool,
    /// CR 601.3: when this face may be cast.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast_restriction: Option<crate::CastRestriction>,
    /// CR 702.37a-b, 702.168a: the morph, megamorph or disguise ability of this card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDownCast>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delve: bool,
    /// CR 607.2q: the permanent keeps the cards actually exiled to cast it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_link: Option<u32>,
    /// What mana may pay this spell, or its {X}.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_only: Option<SpendOnly>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convoke: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub improvise: bool,
    /// CR 103.6: the action this card lets its owner take with it from
    /// their opening hand once the mulligans are done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_hand_action: Option<OpeningHandAction>,
    /// CR 116.2h: the special action exiling this card from its owner's hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand_exile: Option<HandExileAction>,
    pub oracle_id: String,
    pub name: String,
    pub characteristics: Characteristics,
    pub intrinsic_zone: Option<FunctioningZone>,
    pub spell: Option<SpellProgram>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal_spell: Option<ModalSpell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activated: Vec<ActivatedAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_abilities: Vec<ManaAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggered: Vec<TriggeredAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub static_abilities: Vec<StaticAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<Keyword>,
    /// CR 702.16a,g: one predicate per non-color protection ability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protection_qualities: Vec<kir::Pred>,
    pub capabilities: BTreeSet<Capability>,
    pub provenance: SourceProvenance,
}

impl Definition {
    /// CR 719.2–5: reconstruct the prototype from the normal spell. Keep
    /// one program and source of truth even in a detached catalog.
    pub fn prototype_part(&self) -> Option<Self> {
        let printed = self.prototype.as_ref()?;
        let mut leaf = self.clone();
        leaf.layout = FaceLayout::Single;
        leaf.back_face = None;
        leaf.prototype = None;
        let c = &mut leaf.characteristics;
        c.no_mana_cost = false;
        c.mana_cost.clone_from(&printed.cost);
        c.mana_cost_x = 0;
        c.hybrid_mana.clear();
        c.colors = c.mana_cost.colors(&[]);
        c.power = Some(printed.power.into());
        c.toughness = Some(printed.toughness.into());
        leaf.capabilities = leaf.requirements();
        Some(leaf)
    }

    /// Each option with the key a stored choice or a condition names it by.
    pub fn keyed_cast_options(&self) -> impl Iterator<Item = (CastOptionKey, &CastOption)> {
        (0u8..).map(CastOptionKey::Printed).zip(&self.cast_options)
    }

    pub fn cast_option(&self, key: CastOptionKey) -> Option<&CastOption> {
        key.of(&self.cast_options)
    }

    /// The option with the one cost `key` names.
    pub fn priced_option(&self, key: CastOptionKey) -> Option<Cow<'_, CastOption>> {
        let option = self.cast_option(key)?;
        match key {
            CastOptionKey::OneOf { cost, .. } => {
                option.each_cost().nth(cost.into()).map(Cow::Owned)
            }
            _ => Some(Cow::Borrowed(option)),
        }
    }

    /// CR 601.2b: the costs of the required choices, one of each of which is
    /// announced.
    pub fn choices_of_cost(&self) -> impl Iterator<Item = (CastOptionKey, CastOption)> + '_ {
        (0u8..)
            .zip(&self.cast_options)
            .filter(|(_, option)| option.choice())
            .flat_map(|(index, option)| {
                (0u8..).zip(option.each_cost()).map(move |(cost, one)| {
                    let option = index;
                    (CastOptionKey::OneOf { option, cost }, one)
                })
            })
    }

    /// CR 601.2f-h: the terms every cast of this face pays beside its mana.
    pub fn required_terms(&self) -> impl Iterator<Item = &kir::CostTerm> {
        self.cast_options
            .iter()
            .filter(|option| option.required())
            .flat_map(|option| option.cost().terms.iter())
    }

    /// CR 601.2h: the chosen objects of [`Self::required_terms`].
    pub fn required_objects(&self) -> impl Iterator<Item = &kir::Things> {
        self.required_terms().filter_map(kir::CostTerm::things)
    }

    /// CR 607.2q, 702.66a: whether casting this can exile cards that its
    /// linked abilities name.
    pub fn exiles_as_paid(&self) -> bool {
        self.delve
            || (self.cast_options.iter())
                .filter(|option| option.required() || option.optional())
                .flat_map(|option| option.cost().terms.iter())
                .filter_map(kir::CostTerm::things)
                .any(|term| term.act == kir::Act::Exile)
    }

    /// The only one of them, whose object the card's rules can name.
    pub fn printed_cost_object(&self) -> Option<&kir::Things> {
        let mut costs = self.required_objects();
        costs.next().filter(|_| costs.next().is_none())
    }

    pub fn printed_sacrifice(&self) -> Option<&kir::Things> {
        self.printed_cost_object()
            .filter(|cost| cost.act == kir::Act::Sacrifice)
    }

    /// CR 118.9, 601.2b: the alternative cost the caster may announce where
    /// this card can already be cast (a face has at most one).
    pub fn alternative(&self) -> Option<(CastOptionKey, &CastOption)> {
        self.keyed_cast_options()
            .find(|(_, option)| option.alternative())
    }

    /// CR 601.3b: the option that lets this face be cast from `zone` (a face
    /// has at most one a zone). One that casts another face is
    /// [`Self::transformed_cast`].
    pub fn opening(&self, zone: CastZone) -> Option<(CastOptionKey, &CastOption)> {
        self.keyed_cast_options().find(|(_, option)| {
            option.opens.contains(&zone) && !matches!(option.becomes, Some(CastForm::Face(_)))
        })
    }

    /// CR 607.2i, 702.33d, 702.137a, 702.138b: whether these are options of
    /// this face that its own cast records as paid.
    pub fn declares_paid(&self, paid: &PaidOptions) -> bool {
        matches!(paid, PaidOptions::Own(keys) if !keys.is_empty()
        && keys.windows(2).all(|pair| pair[0] < pair[1])
        && keys.iter().all(|key| self.cast_option(*key).is_some_and(|option| {
            option.optional() || option.role == CastRole::Instead
        })))
    }

    /// CR 107.3, 601.2b: casting this card announces X: its mana cost has
    /// at least one `{X}`.
    pub fn announces_x(&self) -> bool {
        self.characteristics.mana_cost_x > 0
    }

    /// CR 107.3a, 601.2b: casting this card can announce an X for one of its
    /// costs: its mana cost, an option's or a required additional cost.
    pub fn cost_announces_x(&self) -> bool {
        self.announces_x()
            || self
                .cast_options
                .iter()
                .any(|option| option.cost().xs() > 0)
            || self.required_terms_announce_x()
    }

    /// CR 107.3a: every cast announces an X for a required additional cost.
    pub fn required_costs_announce_x(&self) -> bool {
        self.required_terms_announce_x() || self.required_mana_x()
    }

    /// CR 107.3a: the mana of a required additional cost has an `{X}`.
    pub fn required_mana_x(&self) -> bool {
        self.cast_options
            .iter()
            .any(|option| option.required() && option.cost().xs() > 0)
    }

    /// CR 107.3a: a required additional cost has an X beside its mana.
    pub fn required_terms_announce_x(&self) -> bool {
        self.required_terms().any(kir::CostTerm::announces_x)
    }

    /// CR 107.3a, 107.3e, 601.2b: a cast trigger reads the X announced for
    /// the spell it names: this spell's own, or any spell whose mana cost
    /// contains `{X}`. Only printed triggers are checked against this
    /// definition (CR 107.3j).
    pub(crate) fn trigger_reads_x(&self, ability: &TriggeredAbility) -> bool {
        let Some(pattern) = ability.condition.event() else {
            return false;
        };
        // CR 107.3a: "when this is turned face up" or "when you cycle this"
        // reads the X announced for that cost.
        let paid_x = if pattern.is_own(kir::EventAct::Discards) {
            pattern.happening().is_some_and(kir::Happening::cycled)
                && (self.activated.iter())
                    .any(|a| a.counts_as(crate::KeywordAbility::Cycling) && a.cost().announces_x())
        } else {
            pattern.is_own(kir::EventAct::TurnedFaceUp)
                && (self.face_down.as_ref()).is_some_and(|cast| cast.cost.xs() > 0)
        };
        paid_x
            || self.entry_trigger_reads_x(ability)
            || (self.cost_announces_x()
                && ability.functioning_zone == FunctioningZone::Stack
                && pattern.casts_source())
            || pattern.casts_x_spell()
    }

    /// CR 107.3m: an ability that triggers when this permanent enters reads
    /// the X of the spell that became it as it resolved.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    pub fn entry_trigger_reads_x(&self, ability: &TriggeredAbility) -> bool {
        self.cost_announces_x()
            && ability.functioning_zone == FunctioningZone::Battlefield
            && (ability.condition.event()).is_some_and(kir::EventPattern::enters_itself)
    }

    pub fn can_cast_from_graveyard(&self) -> bool {
        self.only_from_graveyard || self.opening(CastZone::Graveyard).is_some()
    }

    fn permits(&self) -> impl Iterator<Item = &kir::Permit> {
        (self.static_abilities.iter()).filter_map(|ability| match &ability.effect {
            kir::StaticEffect::Rule {
                rule: kir::Rule::Permit(permit),
                ..
            } => Some(permit),
            _ => None,
        })
    }

    /// CR 118.9, 601.2f-h: the costs this face's play permissions state.
    pub fn permit_prices(&self) -> impl Iterator<Item = &kir::PlayPrice> {
        self.permits().filter_map(|permit| permit.price.as_ref())
    }

    /// CR 611.2a: what this face's play permissions give the cards played
    /// under them, in static order.
    pub fn permit_gains(&self) -> impl Iterator<Item = &SpellProgram> {
        self.permits().flat_map(kir::Permit::gains)
    }

    #[inline]
    pub fn face(&self, face: CardFace) -> Option<&Self> {
        match face {
            CardFace::Front => Some(self),
            CardFace::Back => self.back_face.as_deref(),
            CardFace::Fused => self.fused.as_deref(),
        }
    }

    /// The parts a player may choose to cast or play from a zone other than
    /// the battlefield (CR 702.146a, 709.3a, 712.8b, 712.9, 716.3).
    /// The permission check establishes the origin for the chosen face.
    #[inline]
    pub fn faces(&self) -> impl Iterator<Item = CardFace> {
        let back = self.layout.selectable_back() && self.back_face.is_some()
            || self.transformed_cast().is_some();
        std::iter::once(CardFace::Front).chain(back.then_some(CardFace::Back))
    }

    /// Printed characteristics of the card outside the stack (CR 709.4,
    /// 712.6a, 716.4). Spell proposals always look up the chosen face.
    pub fn card_characteristics(&self) -> std::borrow::Cow<'_, Characteristics> {
        let Some(right) = self
            .back_face
            .as_deref()
            .filter(|_| self.layout == FaceLayout::Split)
        else {
            return std::borrow::Cow::Borrowed(&self.characteristics);
        };
        let right = &right.characteristics;
        let mut both = self.characteristics.clone();
        both.no_mana_cost &= right.no_mana_cost;
        both.mana_cost.add(&right.mana_cost);
        both.hybrid_mana.extend_from_slice(&right.hybrid_mana);
        both.mana_cost_x += right.mana_cost_x;
        both.colors.extend(&right.colors);
        both.colors.sort();
        both.colors.dedup();
        for kind in std::iter::once(&right.kind).chain(&right.additional_types) {
            if !both.has_type(*kind) {
                both.additional_types.push(*kind);
            }
        }
        for subtype in &right.subtypes {
            if !both.subtypes.contains(subtype) {
                both.subtypes.push(subtype.clone());
            }
        }
        both.legendary |= right.legendary;
        both.snow |= right.snow;
        std::borrow::Cow::Owned(both)
    }

    /// CR 702.103a: whether an option of the card casts it as an Aura.
    pub fn bestows(&self) -> bool {
        self.cast_options.iter().any(CastOption::makes_aura)
    }

    /// CR 303.4, 702.103b: an Aura, or a card one of whose casts is one.
    pub fn becomes_aura(&self) -> bool {
        self.characteristics.subtypes.iter().any(|s| s == "Aura") || self.bestows()
    }

    /// CR 301.5, 303.4: whether this permanent can be attached to an object.
    pub fn attaches(&self) -> bool {
        self.characteristics.is_attachment() || self.becomes_aura()
    }

    /// CR 701.27a, 712.1, 712.7: a double-faced card, modal or not; only its
    /// permanent can turn over.
    pub fn transforms(&self) -> bool {
        self.back_face.is_some()
            && matches!(
                self.layout,
                FaceLayout::Transforming | FaceLayout::ModalDoubleFaced
            )
    }

    /// CR 702.146a: the option that casts this transforming card as its back
    /// face. It pays only mana.
    pub fn transformed_cast(&self) -> Option<(CastOptionKey, &CastOption)> {
        self.keyed_cast_options().find(|(_, option)| {
            self.transforms()
                && option.becomes == Some(CastForm::Face(CardFace::Back))
                && option.cost().mana_only().is_some()
        })
    }

    /// Executable versions of the spell program. For a modal spell the base
    /// program carries timing and resolution; effects belong to selections.
    pub fn spell_programs(&self) -> impl Iterator<Item = &SpellProgram> {
        self.spell
            .iter()
            .filter(|_| self.modal_spell.is_none())
            .chain(
                self.modal_spell
                    .iter()
                    .flat_map(|modal| modal.selections.values()),
            )
            .chain(self.cast_options.iter().filter_map(CastOption::program))
    }

    /// CR 113.10a, 611.2a: every resolving instruction of this face that
    /// grants an ability (`grant_step_abilities`), in one fixed order: the
    /// face's own programs, then its statics' quoted grants, spell grants
    /// and play permissions, then the abilities these instructions grant, each with its
    /// instruction's source block. A resolved grant names its instruction
    /// by position here (`ResolvedChange::GrantAbility`, a spell rule's
    /// trigger).
    pub fn grant_steps(&self) -> Vec<(u32, &kir::Verb)> {
        self.walk_programs().1
    }

    /// CR 722.2b, 903.3: whether a station symbol of this card has a
    /// power/toughness box, which its creature keeps in the symbol's static.
    pub fn has_station_box(&self) -> bool {
        self.static_abilities.iter().any(|a| {
            matches!(&a.effect, kir::StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open {
                    scope: kir::Scope::Source,
                    condition: Some(kir::Cond::Compare {
                        left: kir::Amount::CountersOn { on: kir::SetExpr::One { object: kir::Ref::Source }, .. },
                        ..
                    }),
                },
                changes,
            }) if changes.iter().any(|c| matches!(c, kir::Change::SetPowerToughness { .. })))
        })
    }

    /// Every program of this face, those its grant steps give included,
    /// in `grant_steps`' order; the programs of delayed and reflexive
    /// triggers are within them.
    pub fn face_programs(&self) -> Vec<&SpellProgram> {
        self.walk_programs().0
    }

    /// CR 702.88a: the same delayed ability whether printed on a spell
    /// or given to it by continuous text.
    pub fn rebound(&self) -> Option<&'static kir::Node> {
        let has = |keywords: &[crate::Keyword]| {
            keywords
                .iter()
                .any(|k| k.name == crate::KeywordAbility::Rebound)
        };
        let given = self.static_abilities.iter().any(|a| {
            let kir::StaticEffect::Continuous(lasting) = &a.effect else {
                return false;
            };
            lasting
                .changes
                .iter()
                .any(|c| matches!(c,kir::Change::AddKeywords{keywords} if has(keywords)))
        });
        (has(&self.keywords) || given).then(kir::Node::rebound)
    }

    /// Visits every node this face's text performs: its programs, those of
    /// the triggers they create, its opening-hand reveal, rebound and the
    /// replacement bodies.
    pub fn each_text_node<'a>(&'a self, visit: &mut impl FnMut(&'a kir::Node)) {
        let mut programs = self.face_programs();
        if let Some(OpeningHandAction::Reveal { program }) = &self.opening_hand_action {
            programs.push(program);
        }
        let steps = (programs.into_iter()).flat_map(|program| &program.instructions);
        let nodes = steps.map(|Instruction::Kernel { node, .. }| node);
        for node in nodes.chain(self.rebound()).chain(self.replacement_bodies()) {
            node.each_node(visit);
        }
    }

    /// CR 400.11: include alternate parts and the text a card can grant or create.
    pub fn inspects_outside(&self) -> bool {
        [Some(self), self.back_face.as_deref(), self.fused.as_deref()]
            .into_iter()
            .flatten()
            .any(|part| {
                let mut outside = false;
                part.each_text_node(&mut |node| {
                    outside |= matches!(
                        node,
                        kir::Node::Inspect {
                            source: kir::InspectSource::Outside { .. },
                            ..
                        }
                    );
                });
                outside
            })
    }

    /// Every token recipe in the text of this card's faces: what it creates
    /// and what it makes other creations into, not what those tokens create.
    pub fn token_recipes(&self) -> Vec<&TokenRecipe> {
        let faces = [Some(self), self.back_face.as_deref(), self.fused.as_deref()];
        let mut found = vec![];
        for face in faces.into_iter().flatten() {
            face.each_text_node(&mut |node| {
                if let kir::Node::Do(kir::Verb::CreateTokens { parts, .. }) = node {
                    found.extend(parts.iter().filter_map(|part| match &part.token {
                        kir::TokenSpec::Recipe(recipe) => Some(recipe),
                        kir::TokenSpec::Copy { .. } => None,
                    }));
                }
            });
            for ability in face.every_static() {
                if let crate::StaticEffect::Rule {
                    rule: kir::Rule::Replacement { replacement },
                    ..
                } = &ability.effect
                    && let kir::EventChange::Tokens { change } = &replacement.change
                {
                    found.extend(change.recipes());
                }
            }
        }
        found
    }

    /// CR 614.6, 615.5: the instructions that go with this face's replacement
    /// effects, of its statics and then of its resolving instructions.
    pub fn replacement_bodies(&self) -> Vec<&kir::Node> {
        let mut bodies: Vec<_> = self
            .every_static()
            .filter_map(|ability| match &ability.effect {
                crate::StaticEffect::Rule {
                    rule: kir::Rule::Replacement { replacement },
                    ..
                } => replacement.then.as_deref(),
                _ => None,
            })
            .collect();
        for program in self.face_programs() {
            for Instruction::Kernel { node, .. } in &program.instructions {
                node.each_node(&mut |node| {
                    if let kir::Node::Do(kir::Verb::InstallReplacement { replacement, .. }) = node {
                        bodies.extend(replacement.then.as_deref());
                    }
                });
            }
        }
        bodies
    }

    fn walk_programs(&self) -> (Vec<&SpellProgram>, Vec<(u32, &kir::Verb)>) {
        let mut programs: Vec<&SpellProgram> = self
            .spell_programs()
            .chain(self.activated.iter().flat_map(ActivatedAbility::programs))
            .chain(self.triggered.iter().flat_map(TriggeredAbility::programs))
            .chain(self.static_granted().flat_map(|ability| match ability {
                kir::GrantedAbility::Activated(a) => a.programs().collect(),
                kir::GrantedAbility::Triggered(a) => a.programs().collect(),
                kir::GrantedAbility::Mana(a) => a.then.as_deref().into_iter().collect(),
                kir::GrantedAbility::Static(_) => vec![],
            }))
            .chain(self.spell_granted().flat_map(TriggeredAbility::programs))
            .chain(self.permit_gains())
            .chain((self.mana_abilities.iter()).filter_map(|a| a.then.as_deref()))
            .collect();
        programs.reverse();
        let (mut walked, mut steps) = (vec![], vec![]);
        while let Some(program) = programs.pop() {
            walked.push(program);
            let mut found = vec![];
            for Instruction::Kernel { node, source_block } in &program.instructions {
                node.each_node(&mut |node| {
                    if let kir::Node::Do(verb) = node
                        && is_grant_step(verb)
                    {
                        found.push((*source_block, verb));
                    }
                });
            }
            for (block, verb) in found {
                steps.push((block, verb));
                for ability in grant_step_abilities(verb) {
                    match ability {
                        StepAbility::Granted(kir::GrantedAbility::Activated(a)) => {
                            programs.extend(a.programs())
                        }
                        StepAbility::Granted(kir::GrantedAbility::Triggered(a))
                        | StepAbility::SpellTrigger(a)
                        | StepAbility::EmblemTrigger(a) => programs.extend(a.programs()),
                        StepAbility::Granted(
                            kir::GrantedAbility::Mana(_) | kir::GrantedAbility::Static(_),
                        ) => {}
                    }
                }
            }
        }
        (walked, steps)
    }

    /// CR 114.4: the static abilities this face's emblem steps give, in
    /// grant-step order.
    pub fn emblem_statics(&self) -> impl Iterator<Item = &StaticAbility> {
        self.grant_steps()
            .into_iter()
            .flat_map(|(_, verb)| match verb {
                kir::Verb::CreateEmblem { statics, .. } => statics.as_slice(),
                _ => &[],
            })
    }

    /// Every static ability this face says: its own, those of its emblems
    /// and those it gives in quotes (CR 113.10a, 114.4).
    pub fn every_static(&self) -> impl Iterator<Item = &StaticAbility> {
        let given = self.granted().filter_map(|ability| match ability {
            kir::GrantedAbility::Static(a) => Some(a),
            _ => None,
        });
        (self.static_abilities.iter())
            .chain(self.emblem_statics())
            .chain(given)
    }

    /// CR 113.10a: the quoted abilities this face's statics grant, in
    /// static and change order.
    fn static_granted(&self) -> impl Iterator<Item = &kir::GrantedAbility> {
        self.static_abilities.iter().flat_map(|s| {
            let exceptions: &[_] = match &s.effect {
                kir::StaticEffect::EnterAsCopy { exceptions, .. } => exceptions,
                _ => &[],
            };
            (s.quotes().into_iter())
                .chain((exceptions.iter()).filter_map(|c| c.ability().map(|(a, _)| a)))
        })
    }

    /// CR 113.10a: the abilities this face grants in quotes, by its statics
    /// and then its resolving instructions (`grant_steps`).
    fn granted(&self) -> impl Iterator<Item = &kir::GrantedAbility> {
        self.static_granted().chain(
            self.grant_steps()
                .into_iter()
                .flat_map(|(_, verb)| step_grants(verb)),
        )
    }

    /// The activated ones of [`Self::granted`].
    pub fn granted_activated(&self) -> impl Iterator<Item = &ActivatedAbility> {
        self.granted().filter_map(|ability| match ability {
            kir::GrantedAbility::Activated(a) => Some(a),
            _ => None,
        })
    }

    /// The mana abilities of [`Self::granted`] (CR 605.1a).
    pub fn granted_mana(&self) -> impl Iterator<Item = &ManaAbility> {
        self.granted().filter_map(|ability| match ability {
            kir::GrantedAbility::Mana(a) => Some(a),
            _ => None,
        })
    }

    /// CR 113.10, 611.2a: the triggered abilities this face grants: in
    /// quotes or as a spell's cast keyword from its statics, in static and
    /// change order, then the spells' cast triggers its resolving
    /// instructions install (`Rule::SpellAbility`).
    pub fn granted_triggered(&self) -> impl Iterator<Item = &TriggeredAbility> {
        let mut granted: Vec<&TriggeredAbility> = self
            .static_granted()
            .filter_map(|ability| match ability {
                kir::GrantedAbility::Triggered(a) => Some(a),
                _ => None,
            })
            .chain(self.spell_granted())
            .collect();
        // CR 611.2a: the triggered abilities resolving instructions grant.
        granted.extend(
            self.grant_steps()
                .into_iter()
                .flat_map(|(_, verb)| grant_step_abilities(verb))
                .filter_map(|ability| match ability {
                    StepAbility::Granted(kir::GrantedAbility::Triggered(a))
                    | StepAbility::SpellTrigger(a)
                    | StepAbility::EmblemTrigger(a) => Some(a),
                    _ => None,
                }),
        );
        granted.into_iter()
    }

    /// CR 702.85a: the cast keywords this face's statics give spells, in
    /// static order (`Rule::SpellAbility`).
    fn spell_granted(&self) -> impl Iterator<Item = &TriggeredAbility> {
        self.spell_gifts().filter_map(kir::SpellRuleGift::trigger)
    }

    fn spell_gifts(&self) -> impl Iterator<Item = &kir::SpellRuleGift> {
        self.static_abilities
            .iter()
            .filter_map(|s| match &s.effect {
                kir::StaticEffect::Rule {
                    rule: kir::Rule::SpellAbility(grant),
                    ..
                } => Some(&grant.gives),
                _ => None,
            })
    }

    /// CR 607.2i, 702.56a: the option given with the trigger that runs
    /// `program`.
    pub(crate) fn option_given_with(&self, program: &SpellProgram) -> Option<&CastOption> {
        self.spell_gifts().find_map(|gift| {
            let kir::SpellRuleGift::Option(given) = gift else {
                return None;
            };
            let mut own = given.trigger.iter().flat_map(TriggeredAbility::programs);
            own.any(|own| std::ptr::eq(own, program))
                .then_some(&*given.option)
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        self.inspect_source(|_| ())
    }

    /// Validate a bulk catalog definition whose source text is in the
    /// bulk sidecar: every check except agreement with that text.
    pub fn validate_detached(&self) -> Result<(), String> {
        kir::validate_detached(self)
    }

    /// Validate a definition while compiling a verified archive, including
    /// offline promotion before the archive becomes available to IR readers.
    pub fn validate_for_archive(&self, archive: &AcceptedArchive) -> Result<(), String> {
        kir::inspect_executable_source(self, Some(archive), |_| ())
    }

    fn inspect_source<T>(
        &self,
        inspect: impl FnOnce(&serde_json::Value) -> T,
    ) -> Result<T, String> {
        kir::inspect_executable_source(self, None, inspect)
    }
}
