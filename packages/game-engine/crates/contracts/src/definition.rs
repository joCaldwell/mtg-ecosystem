use crate::{
    AcceptedArchive, ActivatedAbility, Capability, CardFace, CardKind, Characteristics,
    ChosenCostAction, CostTerm, DISTURB_COST, ESCAPE_COST, EscapeCost, FaceDownCast, FaceLayout,
    FunctioningZone, HandExileAction, Instruction, KeywordAbility, ManaAbility, ManaCost,
    ModalSpell, OpeningHandAction, OptionalCostDeclaration, RoomStates, SourceLabels,
    SourceProvenance, SpellCostTerm, SpellProgram, StaticAbility, StepAbility, TriggeredAbility,
    grant_step_abilities, is_grant_step, kir, step_grants,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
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
    /// CR 702.34a: "Flashback [cost]": this instant or sorcery may be cast
    /// from its owner's graveyard for this mana instead of its mana cost,
    /// and is exiled whenever it would leave the stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flashback: Option<ManaCost>,
    /// CR 601.2h, 702.34a, 702.133a: nonmana costs of the printed graveyard route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graveyard_costs: Vec<CostTerm>,
    /// CR 702.37a-b, 702.168a: the morph, megamorph or disguise ability of this card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDownCast>,
    /// CR 702.81a: this instant or sorcery may also be cast from its owner's
    /// graveyard by discarding a land card as an additional cost.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retrace: bool,
    /// CR 702.127a: this split half may be cast from its owner's graveyard
    /// and only from a graveyard. A graveyard cast is exiled on stack departure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aftermath: bool,
    /// CR 702.138a: the escape cost of a cast from its owner's graveyard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escape: Option<EscapeCost>,
    /// CR 702.88a: rebound's stack-functioning static ability. When this
    /// spell, cast from its controller's hand, would go to the graveyard as
    /// it resolves, it is exiled instead and creates this delayed trigger,
    /// which captures the exiled card ([`kir::Node::rebound`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebound: Option<kir::Node>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delve: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convoke: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub improvise: bool,
    /// CR 118.9, 601.2b: a printed alternative cost (evoke, CR 702.74a) the
    /// caster may announce instead of the mana cost when casting from hand
    /// or the command zone, or under a normal exile-cast permission when the
    /// alternative changes the program. Its identity names the keyword.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_cost: Option<OptionalCostDeclaration>,
    /// Instructions and targets for the same spell when its alternative
    /// casting cost changes the rules text (CR 612, 702.96a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_spell: Option<SpellProgram>,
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
    pub keywords: Vec<KeywordAbility>,
    /// CR 702.16a,g: one predicate per non-color protection ability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protection_qualities: Vec<kir::Pred>,
    pub capabilities: BTreeSet<Capability>,
    pub provenance: SourceProvenance,
}

impl Definition {
    /// CR 702.33d, 702.137a, 702.138b: a paid-cost identity this card's own casts can record.
    pub fn declares_paid_cost(&self, id: &str) -> bool {
        self.spell
            .iter()
            .flat_map(|s| &s.optional_additional_costs)
            .chain(&self.alternative_cost)
            .any(|c| c.identity == id)
            || (id == ESCAPE_COST && self.escape.is_some())
    }

    /// CR 107.3, 601.2b: casting this card announces X: its mana cost has
    /// at least one `{X}`.
    pub fn announces_x(&self) -> bool {
        self.characteristics.mana_cost_x > 0
    }

    /// CR 107.3a, 601.2b: casting this card announces an X for any of its
    /// costs: its mana cost or a required additional cost.
    pub fn cost_announces_x(&self) -> bool {
        self.announces_x()
            || self.spell.as_ref().is_some_and(|spell| {
                spell
                    .additional_costs
                    .iter()
                    .any(SpellCostTerm::announces_x)
            })
    }

    /// CR 107.3a, 107.3e, 601.2b: a cast trigger reads the X announced for
    /// the spell it names: this spell's own, or any spell whose mana cost
    /// contains `{X}`. Only printed triggers are checked against this
    /// definition (CR 107.3j).
    pub(crate) fn trigger_reads_x(&self, ability: &TriggeredAbility) -> bool {
        let Some(pattern) = ability.condition.event() else {
            return false;
        };
        self.entry_trigger_reads_x(ability)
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
            && ability.condition.event() == Some(&kir::EventPattern::self_enters())
    }

    pub fn can_cast_from_graveyard(&self) -> bool {
        self.flashback.is_some()
            || self.retrace
            || self.aftermath
            || self.escape.is_some()
            || self.has_graveyard_discard()
    }

    /// CR 118.9, 601.2f-h: the cost a play permission of this face states
    /// (a face has at most one graveyard permission).
    pub fn play_permission_cost(&self) -> Option<&kir::PermissionCost> {
        self.static_abilities
            .iter()
            .find_map(|ability| match &ability.effect {
                kir::StaticEffect::Rule {
                    rule: kir::StaticRule::PlayPermission { cost, .. },
                    ..
                } => cost.as_ref(),
                _ => None,
            })
    }

    /// CR 702.133a: this route uses printed mana and one unrestricted discard.
    pub fn has_graveyard_discard(&self) -> bool {
        self.flashback.is_none()
            && matches!(self.graveyard_costs.as_slice(), [term]
                if term.chosen_object().is_some_and(|cost| cost.action == ChosenCostAction::Discard))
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
        let back = matches!(
            self.layout,
            FaceLayout::ModalDoubleFaced | FaceLayout::Adventurer | FaceLayout::Split
        ) && self.back_face.is_some()
            || self.transformed_cast_cost().is_some();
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
        both.mana_cost.generic.add(&right.mana_cost.generic);
        both.mana_cost.colored.extend(&right.mana_cost.colored);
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

    /// CR 712.7: only a nonmodal double-faced card's permanent transforms.
    pub fn transforms(&self) -> bool {
        self.layout == FaceLayout::Transforming && self.back_face.is_some()
    }

    /// CR 506.4, 701.27: the in-place transform executor supports faces
    /// that agree on creature status. A cast can change the face and type
    /// together because it creates a new incarnation.
    pub fn supports_permanent_face_change(&self) -> bool {
        self.transforms()
            && self.back_face.as_ref().is_some_and(|back| {
                self.characteristics.has_type(CardKind::Creature)
                    == back.characteristics.has_type(CardKind::Creature)
            })
    }

    pub fn transformed_cast_cost(&self) -> Option<&ManaCost> {
        self.alternative_cost
            .as_ref()
            .filter(|cost| cost.identity == DISTURB_COST && self.transforms())
            .and_then(OptionalCostDeclaration::mana_only)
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
            .chain(&self.alternative_spell)
    }

    /// CR 113.10a, 611.2a: every resolving instruction of this face that
    /// grants an ability (`grant_step_abilities`), in one fixed order: the
    /// face's own programs, then its statics' quoted grants and spell
    /// grants, then the abilities these instructions grant, each with its
    /// instruction's source block. A resolved grant names its instruction
    /// by position here (`ResolvedChange::GrantAbility`, a spell rule's
    /// trigger).
    pub fn grant_steps(&self) -> Vec<(u32, &kir::Verb)> {
        self.walk_programs().1
    }

    /// Every program of this face, those its grant steps give included,
    /// in `grant_steps`' order; the programs of delayed and reflexive
    /// triggers are within them.
    pub fn face_programs(&self) -> Vec<&SpellProgram> {
        self.walk_programs().0
    }

    /// CR 614.6, 615.5: the instructions that go with this face's replacement
    /// effects, of its statics and then of its resolving instructions.
    pub fn replacement_bodies(&self) -> Vec<&kir::Node> {
        let mut bodies: Vec<_> = self
            .static_abilities
            .iter()
            .chain(self.emblem_statics())
            .filter_map(|ability| match &ability.effect {
                crate::StaticEffect::Rule {
                    rule: kir::StaticRule::Replacement { replacement },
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
                kir::GrantedAbility::Mana(_) => vec![],
            }))
            .chain(self.spell_granted().flat_map(TriggeredAbility::programs))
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
                        StepAbility::Granted(kir::GrantedAbility::Mana(_)) => {}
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

    /// CR 113.10a: the quoted abilities this face's statics grant, in
    /// static and change order.
    fn static_granted(&self) -> impl Iterator<Item = &kir::GrantedAbility> {
        self.static_abilities.iter().flat_map(|s| {
            let (changes, exceptions): (&[_], &[_]) = match &s.effect {
                kir::StaticEffect::Continuous { changes, .. } => (changes, &[]),
                kir::StaticEffect::EnterAsCopy { exceptions, .. } => (&[], exceptions),
                _ => (&[], &[]),
            };
            changes
                .iter()
                .filter_map(|change| match change {
                    kir::Change::GrantAbility { ability } => Some(ability),
                    _ => None,
                })
                .chain(exceptions.iter().filter_map(|exception| match exception {
                    kir::CopyException::Ability { ability } => Some(ability.as_ref()),
                    _ => None,
                }))
        })
    }

    /// CR 113.10a: the activated abilities this face grants in quotes, by
    /// its statics and then its resolving instructions (`grant_steps`).
    pub fn granted_activated(&self) -> impl Iterator<Item = &ActivatedAbility> {
        self.static_granted()
            .chain(
                self.grant_steps()
                    .into_iter()
                    .flat_map(|(_, verb)| step_grants(verb)),
            )
            .filter_map(|ability| match ability {
                kir::GrantedAbility::Activated(a) => Some(a),
                _ => None,
            })
    }

    /// CR 113.10, 611.2a: the triggered abilities this face grants: in
    /// quotes or as a spell's cast keyword from its statics, in static and
    /// change order, then the spells' cast triggers its resolving
    /// instructions install (`InstallableRule::SpellRule`).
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
    /// static order (`StaticRule::SpellAbility`).
    fn spell_granted(&self) -> impl Iterator<Item = &TriggeredAbility> {
        self.static_abilities
            .iter()
            .filter_map(|s| match &s.effect {
                kir::StaticEffect::Rule {
                    rule:
                        kir::StaticRule::SpellAbility(kir::SpellAbilityGrant {
                            gives: kir::SpellRuleGift::Trigger { ability },
                            ..
                        }),
                    ..
                } => Some(ability),
                _ => None,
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
