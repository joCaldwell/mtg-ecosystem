//! CR 400.7, 601.2h, 608.2c: what each printed instruction and each printed
//! cost says it does, before either is lowered: the words a later part of the
//! text names it by, what it acts on, where that goes, and what a pronoun
//! after it may mean. One row per instruction ([`effect`]) and per cost
//! ([`cost`]); the account keeps no list of its own. What the lowered verb
//! leaves is [`kir::Verb::row`](mtg_contracts::kir::Verb::row)'s, and
//! [`crate::compose`] refuses a mention the two disagree on.
use super::{AbilityPaths, ast};
use ast::ObjectRelationEventResultEvent as Event;
use ast::{Cost, Effect, ObjectRef, Trigger};

#[derive(Clone, Copy)]
pub(super) enum Reference<'a> {
    Source,
    Object(&'a ObjectRef),
    Recipient,
}

pub(super) fn reference<'a>(paths: &AbilityPaths<'a>, path: &str) -> Option<Reference<'a>> {
    use ast::{AbilityNode, HappenedThingObjectWhat as What};
    let object = |what: &'a ObjectRef| match what {
        ObjectRef::This(_) | ObjectRef::SelfObject(_) => Reference::Source,
        what => Reference::Object(what),
    };
    match paths.node(path)? {
        AbilityNode::Object(what) => Some(object(what)),
        AbilityNode::HappenedObject(What::ObjectRef(what)) => Some(object(what)),
        AbilityNode::CastRestrictionObject(_)
        | AbilityNode::PregameChoiceObject(_)
        | AbilityNode::PaymentRestrictionObject(_) => Some(Reference::Source),
        AbilityNode::AbilityRecipient(_) | AbilityNode::CastKeywordRecipient(_) => {
            Some(Reference::Recipient)
        }
        _ => None,
    }
}

pub(super) fn evaluated(what: &ObjectRef) -> bool {
    matches!(
        what,
        ObjectRef::All(_)
            | ObjectRef::CardExtractionGroup(_)
            | ObjectRef::Commander(_)
            | ObjectRef::Each(_)
            | ObjectRef::Filter(_)
            | ObjectRef::FromPool(_)
            | ObjectRef::LibraryCards(_)
            | ObjectRef::ZoneCards(_)
    )
}

/// Where a step puts what it acts on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum To {
    /// It stays where it is.
    Stays,
    /// CR 701.8b, 702.12b: its owner's graveyard, unless it is not destroyed.
    Destroyed,
    Zone(ast::Zone),
    /// CR 702.26b: treated as though it does not exist.
    PhasedOut,
}

/// What a step acts on, as its text names it.
#[derive(Clone, Copy)]
pub(super) enum On<'a> {
    /// Nothing the text named before: players, a library's top, new objects.
    Nothing,
    One(&'a ObjectRef),
    Several(&'a [ObjectRef]),
    /// Cards of a hand, by their number only.
    HandCards,
}

/// The objects a pronoun after the step may mean (CR 400.7, 608.2c).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Produced {
    Objects,
    Battlefield,
    /// Cards the step names where they are, moving nothing.
    InPlace,
    /// CR 402.3, 701.20a, e: every card of one hand, where they are.
    Hand,
}

/// CR 608.2c: an actual total, or the acting member's own total.
#[derive(Clone, Copy)]
pub(super) struct QuantitySource<'a> {
    pub actor: Option<&'a ast::PlayerRef>,
    pub conditional: bool,
}

/// One printed instruction or cost.
#[derive(Clone, Copy)]
pub(super) struct Step<'a> {
    /// The word a printed "the [event]ed card" or "[event]ed this way" names
    /// its objects by.
    pub(super) done: Option<Event>,
    pub(super) quantity: Option<QuantitySource<'a>>,
    pub(super) on: On<'a>,
    to: To,
    pub(super) makes: Option<Produced>,
    /// CR 701.9b, 701.21a: its player picks what it acts on.
    picks: bool,
    /// Its text prints the noun of what it makes, naming no other object
    /// ("create a token", "mill two cards"). A keyword action that only its
    /// reminder text describes does not (CR 207.2a).
    pub(super) introduces: bool,
    /// Its cards come from a library and no operand names them ("draw a card",
    /// "look at the top card").
    pub(super) finds: bool,
}

impl<'a> Step<'a> {
    /// A step that names no object of its own to a later word.
    const NONE: Self = Self {
        done: None,
        quantity: None,
        on: On::Nothing,
        to: To::Stays,
        makes: None,
        picks: false,
        introduces: false,
        finds: false,
    };

    fn on(what: &'a ObjectRef) -> Self {
        Self {
            on: On::One(what),
            ..Self::NONE
        }
    }

    fn makes(produced: Produced) -> Self {
        Self::NONE.leaving(produced)
    }

    fn done(self, event: Event) -> Self {
        Self {
            done: Some(event),
            ..self
        }
    }

    fn to(self, to: To) -> Self {
        Self { to, ..self }
    }

    fn goes(self, zone: ast::Zone) -> Self {
        self.to(To::Zone(zone))
    }

    fn leaving(self, produced: Produced) -> Self {
        Self {
            makes: Some(produced),
            ..self
        }
    }

    /// CR 701.21a, 118.8: its player picks among the described objects.
    fn picked(self) -> Self {
        Self {
            picks: matches!(self.on, On::One(what) if evaluated(what)),
            ..self
        }
    }

    fn discard(what: &'a ast::CostDiscardWhat) -> Self {
        let on = match what {
            ast::CostDiscardWhat::ObjectRef(what) => On::One(what),
            _ => On::HandCards,
        };
        Self { on, ..Self::NONE }
            .done(Event::Discard)
            .goes(ast::Zone::Graveyard)
    }

    /// The event whose one picked object "the sacrificed creature", "the
    /// exiled card", "the revealed card", "the discarded card" or "the
    /// creature tapped this way" names.
    pub(super) fn picked_event(&self) -> Option<Event> {
        self.done.filter(|_| self.picks)
    }

    /// CR 400.7, 702.26b, d: whether an object it acts on is, after it, no
    /// longer what an earlier word named.
    pub(super) fn moves(&self) -> bool {
        !matches!(self.on, On::Nothing) && !matches!(self.to, To::Stays | To::Destroyed)
    }

    /// Whether what it acts on may be off the battlefield after it.
    pub(super) fn may_move(&self) -> bool {
        self.moves() || self.to == To::Destroyed
    }

    /// CR 400.2, 608.2h: whether what it acts on goes to a library, where a
    /// later word knows it only by its last known information.
    pub(super) fn hides(&self) -> bool {
        self.moves() && self.to == To::Zone(ast::Zone::Library)
    }

    /// Whether what it acts on is off the battlefield after it.
    pub(super) fn leaves_play(&self) -> bool {
        matches!(self.to, To::Zone(zone) if zone != ast::Zone::Battlefield)
    }

    /// CR 400.7j: whether what it acts on goes to a public zone, where a later
    /// word finds the card it became.
    pub(super) fn finds_again(&self) -> bool {
        use ast::Zone::{Battlefield, Exile, Graveyard};
        matches!(self.to, To::Zone(Battlefield | Exile | Graveyard))
    }

    /// CR 400.7: whether it moves the source.
    pub(super) fn moves_source(&self) -> bool {
        self.may_move()
            && match self.on {
                On::One(what) => is_source(what),
                On::Several(what) => what.iter().any(is_source),
                On::Nothing | On::HandCards => false,
            }
    }
}

/// The row of a printed instruction.
pub(super) fn effect(effect: &Effect) -> Step<'_> {
    use ast::Zone;
    // A fixed printed amount can itself be the antecedent. Do not guess
    // between that number and the actual result after replacement.
    macro_rules! reported {
        ($row:expr, $step:ident, $actor:expr, $admit:expr) => {{
            let mut row = $row;
            if $admit
                && $step.starting_with.is_none()
                && $step.for_each_beyond.is_none()
                && $step.for_each_vote.is_none()
                && $step.decided_by.is_none()
                && $step.duration.is_none()
            {
                row.quantity = Some(QuantitySource {
                    actor: $actor,
                    conditional: $step.optional.is_some(),
                });
            }
            row
        }};
    }
    match effect {
        Effect::Number(step) => reported!(Step::NONE, step, Some(&step.who), true),
        // CR 107.3f, 608.2h: the payer's number is 0 for no payment, so "that
        // much" has a value either way; a measured one was paid or wasn't.
        Effect::PayCost(step) => {
            let amount = match step.costs.as_slice() {
                [cost] => crate::compose::costs::paid_amount(cost),
                _ => None,
            }
            .filter(|amount| !matches!(amount, ast::Amount::Fixed(_) | ast::Amount::X(_)));
            let mut row = reported!(Step::NONE, step, Some(&step.who), amount.is_some());
            if let Some(total) = &mut row.quantity
                && matches!(amount, Some(ast::Amount::Chosen(_)))
            {
                total.conditional = false;
            }
            row
        }
        Effect::RemoveCounters(step) => reported!(Step::NONE, step, None, step.for_each.is_none()),
        Effect::Variant98(step) => reported!(
            Step::NONE,
            step,
            Some(&step.who),
            step.for_each.is_some() || !matches!(*step.amount, ast::Amount::Fixed(_))
        ),
        Effect::Exile(step) => reported!(
            Step::on(&step.what)
                .done(Event::Exile)
                .goes(Zone::Exile)
                .leaving(Produced::Objects),
            step,
            step.who.as_deref(),
            step.for_each.is_none()
        ),
        Effect::ExileUntil(step) => Step {
            on: On::Several(&step.what),
            ..Step::makes(Produced::Objects)
        }
        .done(Event::Exile)
        .goes(Zone::Exile),
        Effect::MoveZone(step) => reported!(
            {
                let row = Step::on(&step.what)
                    .goes(step.to.zone)
                    .leaving(match step.to.zone {
                        Zone::Battlefield => Produced::Battlefield,
                        _ => Produced::Objects,
                    });
                match step.to.zone {
                    Zone::Exile => row.done(Event::Exile),
                    Zone::Hand | Zone::Battlefield => row.done(Event::Return),
                    _ => row,
                }
            },
            step,
            step.who.as_deref(),
            step.for_each.is_none()
        ),
        Effect::ReturnToHand(step) => reported!(
            Step::on(&step.what).done(Event::Return).goes(Zone::Hand),
            step,
            step.who.as_deref(),
            step.for_each.is_none()
        ),
        Effect::Sacrifice(step) => reported!(
            Step::on(&step.what)
                .done(Event::Sacrifice)
                .goes(Zone::Graveyard)
                .picked(),
            step,
            Some(&step.who),
            step.for_each.is_none()
        ),
        Effect::Discard(step) => {
            let mut row = reported!(
                {
                    let row = Step::discard(&step.what);
                    // CR 701.9b: it selects only when its player chooses the card and
                    // it is done once.
                    let once = step.optional.is_none()
                        && step.for_each.is_none()
                        && step.for_each_beyond.is_none()
                        && step.for_each_vote.is_none();
                    if once && step.random != Some(true) {
                        row.picked()
                    } else {
                        row
                    }
                },
                step,
                Some(&step.who),
                step.for_each.is_none()
            );
            if let Some(total) = &mut row.quantity
                && let ast::CostDiscardWhat::ObjectRef(what) = &*step.what
                && let ast::ObjectRef::Filter(selection) = &**what
                && matches!(&*selection.count, ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none())
            {
                total.conditional = false;
            }
            row
        }
        Effect::Destroy(step) => reported!(
            Step::on(&step.what).done(Event::Destroy).to(To::Destroyed),
            step,
            None,
            step.for_each.is_none()
        ),
        Effect::ShuffleIntoLibrary(step) => reported!(
            Step {
                on: On::Several(&step.what),
                ..Step::NONE
            }
            .goes(Zone::Library),
            step,
            Some(&step.who),
            step.for_each.is_none()
        ),
        // CR 701.65a: exiled, and castable from there.
        Effect::Airbend(step) => Step::on(&step.what)
            .goes(Zone::Exile)
            .leaving(Produced::Objects),
        Effect::Variant37(step) => Step::on(&step.what).to(match step.effect {
            ast::EffectVariant37Effect::PhaseOut => To::PhasedOut,
            ast::EffectVariant37Effect::PhaseIn => To::Stays,
        }),
        Effect::Mill(step) => reported!(
            Step {
                introduces: true,
                finds: true,
                ..Step::makes(Produced::Objects)
            }
            .done(Event::Mill),
            step,
            Some(&step.who),
            step.for_each.is_some() || !matches!(*step.amount, ast::Amount::Fixed(_))
        ),
        Effect::Draw(step) => reported!(
            Step {
                finds: true,
                ..Step::makes(Produced::Objects)
            }
            .done(Event::Draw),
            step,
            Some(&step.who),
            step.for_each.is_some() || !matches!(*step.amount, ast::Amount::Fixed(_))
        ),
        Effect::ScanLibrary(step) => Step {
            finds: true,
            done: match step.operation {
                ast::EffectScanLibraryOperation::Exile => Some(Event::Exile),
                ast::EffectScanLibraryOperation::Reveal => Some(Event::Reveal),
            },
            ..Step::makes(Produced::Objects)
        },
        Effect::LookAt(step) => Step {
            finds: true,
            ..Step::makes(match step.what.as_ref() {
                ast::EffectLookAtWhat::LookTop(_) => Produced::InPlace,
                ast::EffectLookAtWhat::ObjectRef(what)
                    if matches!(what.as_ref(), ObjectRef::ZoneCards(cards)
                        if cards.zone == ast::ObjectRefZoneCardsZone::Hand) =>
                {
                    Produced::Hand
                }
                _ => Produced::Objects,
            })
        },
        // CR 701.20a-b: a library's top or a hand is shown where it is; a
        // later "from it" chooses among those cards.
        Effect::Reveal(step) => Step {
            makes: match step.what.as_ref() {
                ObjectRef::LibraryCards(_) => Some(Produced::InPlace),
                what if whole_hand(what) => Some(Produced::Hand),
                _ => None,
            },
            ..Step::on(&step.what).done(Event::Reveal)
        },
        Effect::CreateToken(_) => Step {
            introduces: true,
            ..Step::makes(Produced::Objects)
        }
        .done(Event::Create),
        // CR 303.4i: a Role's words name what it is attached to.
        Effect::CreateRole(step) => Step {
            makes: Some(Produced::Objects),
            ..Step::on(&step.attached_to).done(Event::Create)
        },
        // CR 701.36a: "the token created this way" is the copy.
        Effect::Variant52(action) => match action.action {
            ast::EffectVariant52Action::Populate => {
                Step::makes(Produced::Objects).done(Event::Create)
            }
            _ => Step::NONE,
        },
        Effect::CopyCard(step) => Step::on(&step.what).leaving(Produced::Objects),
        // CR 701.40a, 701.62a: a manifested card is a new face-down creature.
        Effect::Variant27(_) | Effect::ManifestDread(_) => Step::makes(Produced::Battlefield),
        // CR 608.2c: "those tokens" are what every pass of a loop made.
        Effect::ForEach(each) => Step {
            makes: match each.effects.as_slice() {
                [sentence] => match sentence.steps.as_slice() {
                    [step] => self::effect(step)
                        .makes
                        .filter(|made| !matches!(made, Produced::InPlace | Produced::Hand)),
                    _ => None,
                },
                _ => None,
            },
            ..Step::NONE
        },
        // CR 608.2d: a choice among cards or permanents leaves them in place.
        Effect::ChooseObject(step) => match step.what.as_ref() {
            ast::ConditionTargetsTarget::ObjectRef(what) => Step::on(what)
                .done(Event::Choose)
                .leaving(Produced::InPlace),
            _ => Step::NONE.done(Event::Choose),
        },
        Effect::Variant25(step) => Step::on(&step.what),
        Effect::TurnFace(step) => Step::on(&step.what),
        Effect::BecomeStatus(step) => Step::on(&step.what),
        Effect::Attach(step) => Step::on(&step.what),
        Effect::Unattach(step) => Step::on(&step.what),
        Effect::Endure(step) => Step::on(&step.what),
        Effect::Earthbend(step) => Step::on(&step.what),
        Effect::Explore(step) => Step::on(&step.what),
        Effect::Connive(step) => Step::on(&step.what),
        Effect::SeparatePiles(step) => Step::on(&step.what),
        Effect::Counter(step) => Step::on(&step.what),
        Effect::Pump(step) => Step::on(&step.what),
        Effect::MultiplyPt(step) => Step::on(&step.what),
        Effect::SetPt(step) => Step::on(&step.what),
        Effect::LoseAbilities(step) => Step::on(&step.what),
        Effect::CantHaveAbilities(step) => Step::on(&step.what),
        Effect::Variant104(step) => Step::on(&step.what),
        Effect::UntapStepSuppression(step) => Step::on(&step.what),
        Effect::CopyStackObject(step) => Step::on(&step.what),
        Effect::ChooseNewTargets(step) => Step::on(&step.what),
        Effect::ChangeTargets(step) => Step::on(&step.what),
        Effect::ChangeText(step) => Step::on(&step.what),
        Effect::Become(step) => Step::on(&step.what),
        Effect::ModifyCharacteristics(step) => Step::on(&step.what),
        Effect::Cant(step) => Step::on(&step.what),
        Effect::CombatRule(step) => Step::on(&step.what),
        Effect::PutCounters(step) => Step::on(&step.on),
        Effect::DoubleCounters(step) => match step.on.as_ref() {
            ast::ConditionTargetsTarget::ObjectRef(on) => Step::on(on),
            _ => Step::NONE,
        },
        Effect::PutCountersOf(step) => Step::on(&step.on),
        Effect::SkipTime(_)
        | Effect::AddTurns(_)
        | Effect::AddSteps(_)
        | Effect::AddPhases(_)
        | Effect::Variant4(_)
        | Effect::RollDice(_)
        | Effect::RollAgain(_)
        | Effect::FlipCoin(_)
        | Effect::ChooseRandom(_)
        | Effect::GetCounters(_)
        | Effect::LoseCounters(_)
        | Effect::GetEmblem(_)
        | Effect::DeclareTarget(_)
        | Effect::ChooseFriendOrFoe(_)
        | Effect::Color(_)
        | Effect::CardType(_)
        | Effect::CreatureType(_)
        | Effect::Variant20(_)
        | Effect::Parity(_)
        | Effect::CardName(_)
        | Effect::Type(_)
        | Effect::Flip(_)
        | Effect::Detain(_)
        | Effect::Variant31(_)
        | Effect::Variant32(_)
        | Effect::SetDayNight(_)
        | Effect::CreateDelayedTrigger(_)
        | Effect::CreateReflexiveTrigger(_)
        | Effect::CreateReplacement(_)
        | Effect::SelfReplacement(_)
        | Effect::OptionalGroup(_)
        | Effect::RepeatProcess(_)
        | Effect::Choice(_)
        | Effect::VillainousChoice(_)
        | Effect::Simultaneous(_)
        | Effect::PlayCard(_)
        | Effect::GrantPlayPermission(_)
        | Effect::GrantLookPermission(_)
        | Effect::AdditionalLandPlays(_)
        | Effect::Variant53(_)
        | Effect::TimeTravel(_)
        | Effect::AssembleContraption(_)
        | Effect::ChaosEnsues(_)
        | Effect::Behold(_)
        | Effect::CollectEvidence(_)
        | Effect::Venture(_)
        | Effect::Incubate(_)
        | Effect::Goad(_)
        | Effect::UnlockDoor(_)
        | Effect::LockOrUnlockDoor(_)
        | Effect::EmpowerJace(_)
        | Effect::Clash(_)
        | Effect::Vote(_)
        | Effect::Recruit(_)
        | Effect::Blight(_)
        | Effect::Discover(_)
        | Effect::Amass(_)
        | Effect::Variant75(_)
        | Effect::Damage(_)
        | Effect::ShufflePile(_)
        | Effect::ChoosePile(_)
        | Effect::SwitchPt(_)
        | Effect::GainAbilities(_)
        | Effect::GrantCastKeyword(_)
        | Effect::PlayerGainAbilities(_)
        | Effect::LoseUnspentMana(_)
        | Effect::SetLifeTotal(_)
        | Effect::DoubleLifeTotal(_)
        | Effect::DoubleManaPool(_)
        | Effect::Variant103(_)
        | Effect::RemoveFromCombat(_)
        | Effect::Variant110(_)
        | Effect::Fateseal(_)
        | Effect::PutSticker(_)
        | Effect::MoveCounters(_)
        | Effect::DistributeCounters(_)
        | Effect::AddMana(_)
        | Effect::Search(_)
        | Effect::Shuffle(_)
        | Effect::GainControl(_)
        | Effect::ExchangeControl(_)
        | Effect::ExchangeLifeTotals(_)
        | Effect::ExchangeValues(_)
        | Effect::ExchangeZones(_)
        | Effect::LookTopMayRevealForMana(_)
        | Effect::Fight(_)
        | Effect::FightEachOther(_)
        | Effect::Modal(_)
        | Effect::Regenerate(_)
        | Effect::PreventDamage(_)
        | Effect::RedirectDamage(_)
        | Effect::Prohibit(_)
        | Effect::CastLimit(_)
        | Effect::TargetingAsThough(_)
        | Effect::LoyaltyActivationLimit(_)
        | Effect::EndEffectAction(_)
        | Effect::PlayerRule(_)
        | Effect::ControlPlayer(_)
        | Effect::LegendRuleExemption(_)
        | Effect::CostModification(_)
        | Effect::ModifySpellsCast(_)
        | Effect::BecomeBlocked(_)
        | Effect::PlayerCombatRule(_)
        | Effect::ChooseOption(_)
        | Effect::ChooseDirection(_) => Step::NONE,
    }
}

/// The row of a printed cost.
pub(super) fn cost(cost: &Cost) -> Step<'_> {
    use ast::Zone;
    match cost {
        Cost::Sacrifice(cost) => Step::on(&cost.what)
            .done(Event::Sacrifice)
            .goes(Zone::Graveyard)
            .picked(),
        Cost::Exile(cost) => Step::on(&cost.what)
            .done(Event::Exile)
            .goes(Zone::Exile)
            .picked(),
        Cost::Reveal(cost) => Step::on(&cost.what).done(Event::Reveal).picked(),
        Cost::TapObjects(cost) => Step::on(&cost.what).done(Event::Tap).picked(),
        Cost::Return(cost) => Step::on(&cost.what)
            .done(Event::Return)
            .goes(Zone::Hand)
            .picked(),
        Cost::Discard(cost) => Step::discard(&cost.what).picked(),
        Cost::MoveZone(cost) => Step::on(&cost.what).goes(cost.to.zone),
        Cost::Mill(_) => Step::NONE.done(Event::Mill),
        Cost::Mana(_)
        | Cost::ManaAmount(_)
        | Cost::ManaCostOf(_)
        | Cost::TapSelf(_)
        | Cost::UntapSelf(_)
        | Cost::Energy(_)
        | Cost::PayLife(_)
        | Cost::HaveGainLife(_)
        | Cost::Choice(_)
        | Cost::UntapObjects(_)
        | Cost::Unattach(_)
        | Cost::Exert(_)
        | Cost::RemoveCounters(_)
        | Cost::PutCounters(_)
        | Cost::CollectEvidence(_)
        | Cost::Waterbend(_)
        | Cost::Forage(_)
        | Cost::Behold(_)
        | Cost::Blight(_)
        | Cost::GetCounters(_)
        | Cost::RevealChosenPlayer(_) => Step::NONE,
    }
}

/// "[Player] reveals their hand": every card of one hand.
fn whole_hand(what: &ObjectRef) -> bool {
    let ObjectRef::All(all) = what else {
        return false;
    };
    all.filter.zone.as_deref().is_some_and(|zone| {
        zone.zone == ast::Zone::Hand && zone.position.is_none() && zone.depth.is_none()
    })
}

fn is_source(what: &ObjectRef) -> bool {
    matches!(what, ObjectRef::This(_) | ObjectRef::SelfObject(_))
}

/// CR 603.6e, 603.10a: the trigger is the enchanted permanent dying or
/// leaving the battlefield, which an Aura's own trigger looks back on.
pub(super) fn host_departure(trigger: &Trigger) -> bool {
    let what = match trigger {
        Trigger::Dies(trigger) => &trigger.what,
        Trigger::Leaves(trigger) => &trigger.what,
        _ => return false,
    };
    matches!(
        &**what,
        ast::ObjectRef::Variant28(host) if host.r#ref == ast::ObjectRefVariant28Ref::Enchanted
    )
}

pub(super) fn departure(trigger: &Trigger) -> bool {
    let what = match trigger {
        Trigger::AnyOf(trigger) => return trigger.events.iter().any(departure),
        Trigger::Dies(trigger) => &trigger.what,
        Trigger::Leaves(trigger) => &trigger.what,
        Trigger::LeavesZone(trigger) => &trigger.what,
        // CR 113.6k: put there from anywhere, the source is the card in the
        // graveyard.
        Trigger::PutIntoGraveyard(trigger)
            if matches!(
                *trigger.from,
                ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
            ) =>
        {
            &trigger.what
        }
        Trigger::PutIntoZone(trigger) => &trigger.what,
        _ => return false,
    };
    is_source(what)
}

/// The root trigger describes the event. Only instructions, costs (when
/// `costs`) and other triggers move the source during resolution. A quoted
/// ability's "this" is its holder (CR 113.10), so its moves are its own.
pub(super) fn moves_source(paths: &AbilityPaths<'_>, costs: bool) -> bool {
    paths.nodes().any(|(path, node)| {
        if path == "/trigger" || path.starts_with("/trigger/") || path.contains("/abilities/") {
            return false;
        }
        match node {
            ast::AbilityNode::Cost(cost) => costs && self::cost(cost).moves_source(),
            ast::AbilityNode::Effect(effect) => self::effect(effect).moves_source(),
            ast::AbilityNode::Trigger(trigger) => departure(trigger),
            _ => false,
        }
    })
}
