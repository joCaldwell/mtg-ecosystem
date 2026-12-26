//! References: the objects, players and numbers an invocation can see, and
//! the player expressions built from them (CR 109.5, 608.2b-c).
use super::*;

// ---------------------------------------------------------------------------
// References
// ---------------------------------------------------------------------------

/// Whose "you" a controller reference means (CR 109.5). The role is fixed by
/// where the text is printed, so a reference states it instead of leaving the
/// reader to infer it from the surrounding ability.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ControllerRole {
    /// CR 112.2: the player who cast the resolving spell.
    SpellController,
    /// CR 113.8: the controller of the resolving activated or triggered ability.
    AbilityController,
    /// CR 113.6: the controller of the object a static ability is printed on.
    StaticController,
    /// CR 614.12: the player under whose control a permanent would enter.
    EnteringController,
    /// CR 601.2: the player who would cast the card a permission applies to.
    ProspectiveCaster,
    /// CR 116: the player taking a special action.
    SpecialActionPlayer,
    /// CR 108.3: the owner of the card.
    CardOwner,
    /// The player who holds an ability outside the battlefield and stack.
    AbilityHolder,
}

/// The object an event reference names (CR 603.2, 603.10).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EventObjectRole {
    Entered,
    Died,
    DealtDamage,
    Damaged,
    CastSpell,
    /// CR 106.12: the permanent whose own mana activation tapped it.
    ManaProducer,
    /// CR 702.122b: the source of the ability this tap paid for.
    AbilitySource,
    /// CR 508.1m, 509.3c, 509.3g: the attacker declared, blocked or unblocked.
    Attacked,
    /// CR 509.3b, 509.3d: the other creature of a declared blocking pair.
    CombatCounterpart,
    /// CR 701.54d: the optional object actually chosen by an action.
    Chosen,
    Sacrificed,
    LeftBattlefield,
    /// CR 400.7d: the event object's exact successor in the public zone it reached.
    ZoneChangeSuccessor,
    /// CR 708.8: the permanent turned face up, with its normal values.
    TurnedFaceUp,
    /// CR 701.27f: the permanent that turned over, as it was right after.
    Transformed,
    /// CR 614.6: the permanent an effect kept from being destroyed.
    Spared,
    /// CR 701.3a, d: the permanent something became attached to or
    /// unattached from.
    Host,
    /// CR 603.2: the permanent the event happened to, where no other role
    /// names it: it became tapped, untapped, a target or a blocker, got
    /// counters, or performed a keyword action.
    Subject,
}

impl EventObjectRole {
    /// CR 603.10a: the permanent the event moved off the battlefield, as it
    /// last existed there.
    pub fn departed(self) -> bool {
        matches!(self, Self::Died | Self::Sacrificed | Self::LeftBattlefield)
    }

    pub const ALL: [Self; 18] = [
        Self::Entered,
        Self::Died,
        Self::DealtDamage,
        Self::Damaged,
        Self::CastSpell,
        Self::ManaProducer,
        Self::AbilitySource,
        Self::Attacked,
        Self::CombatCounterpart,
        Self::Chosen,
        Self::Sacrificed,
        Self::LeftBattlefield,
        Self::ZoneChangeSuccessor,
        Self::TurnedFaceUp,
        Self::Transformed,
        Self::Spared,
        Self::Host,
        Self::Subject,
    ];
}

/// The player an event reference names.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EventPlayerRole {
    /// CR 601.2, 707.10: the player who cast the triggering spell, or who
    /// put the triggering copy of a spell onto the stack.
    Caster,
    /// CR 602.2, 605.1: the player who activated the triggering ability.
    ActivatingPlayer,
    DamagedPlayer,
    /// CR 121.1: the player who drew one card.
    DrawingPlayer,
    /// CR 509.3g: the player the unblocked creature is attacking.
    DefendingPlayer,
    /// CR 508.1: the player who declared the triggering attack.
    AttackingPlayer,
    ControllerOfEventObject,
    /// CR 102.1, 500: the player whose beginning step triggered the ability.
    ActivePlayer,
    /// CR 115.1, 603.2: the controller of the spell or ability that made the
    /// triggering object its target.
    TargetingPlayer,
    /// CR 603.2: the player who discarded, milled, sacrificed, gained or
    /// lost life, flipped the coin or performed the keyword action.
    ActingPlayer,
}

impl EventPlayerRole {
    pub const ALL: [Self; 10] = [
        Self::Caster,
        Self::ActivatingPlayer,
        Self::DamagedPlayer,
        Self::DrawingPlayer,
        Self::DefendingPlayer,
        Self::AttackingPlayer,
        Self::ControllerOfEventObject,
        Self::ActivePlayer,
        Self::TargetingPlayer,
        Self::ActingPlayer,
    ];
}

/// CR 603.2, 608.2c: the scalar quantity of the matched occurrence.
/// Ref::EventAmount names this role without a field in the public KIR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventAmountRole {
    Occurrence,
}

/// What an earlier step of the same node produced.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StepRole {
    /// The objects the step actually affected (CR 608.2c "this way").
    Objects,
    /// The player who acted in the step.
    Player,
    /// The number the step actually produced (cards drawn, damage dealt).
    Amount,
    /// CR 120.10: how much of the damage the step dealt was more than lethal.
    Excess,
    /// CR 120.10, 614.9: excess dealt to the step's named recipient alone.
    ExcessToNamed,
}

/// What an earlier step, event, target or ability left, by its one address
/// ([`Ref::Past`], [`SetExpr::Past`], [`Take::from`]).
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "past", rename_all = "snake_case", deny_unknown_fields)]
pub enum Past {
    /// CR 608.2c: the step this resolution performed under this name
    /// ([`Node::Keep`]).
    Step { id: u32 },
    /// CR 601.2h, 602.2b, 608.2h: the payment of the invocation's cost: the
    /// objects it moved (sacrificed, discarded, exiled or returned) or
    /// otherwise paid with, its payer, or the number paid. `term` says which,
    /// in order, of the terms that take chosen objects, and stands only
    /// where the cost has several (CR 118.10).
    Cost {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        term: Option<u8>,
    },
    /// CR 701.20a, 701.20e: the cards an enclosing [`Node::Inspect`] shows
    /// under `var`, each while it stays where it was shown, or a choice from
    /// them.
    Shown { var: u32 },
    /// CR 400.7, 607.2a, 607.3: the cards the abilities linked to the reader
    /// under `link` exiled with its source's present incarnation, each while
    /// it stays there.
    Linked { link: u32 },
    /// CR 603.2c, 608.2c: what the event did this to. A set: every member,
    /// while it is the same object ([`Ref::EventObject`] is one alone).
    Event { role: EventObjectRole },
    /// CR 115.1, 603.7c: the creator's announced target, in a [`Take`] only
    /// ([`Ref::Target`] elsewhere).
    Target {
        slot: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u32>,
    },
    /// CR 400.7: the object something became.
    Next { of: Next },
}

/// CR 400.7: whose next object.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    /// CR 400.7f, 603.6e, 704.5m: the card an Aura source became in its
    /// owner's graveyard when its host left, read by the Aura's
    /// host-departure trigger. CR 400.7j, 702.167a: also the card in exile
    /// a permanent became as the cost of the ability that reads it.
    Source,
    /// CR 400.7a, 608.3a: the object this resolving spell becomes, in a
    /// [`Take`] only.
    Resolving,
}

impl Past {
    /// CR 601.2h: the payment of a cost with one recorded term.
    pub const COST: Self = Self::Cost { term: None };

    pub fn kept_id(self) -> Option<u32> {
        match self {
            Self::Step { id } => Some(id),
            _ => None,
        }
    }
}

/// CR 608.2h: which object of an action a measure means.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The object before the action ("its power" of a destroyed creature):
    /// as it is now while it is still that object, else as it last was.
    Was,
    /// What the action made of it: a card where it went ("the exiled card"),
    /// or a permanent it put onto the battlefield.
    Became,
}

/// The closed reference vocabulary. Every operand that is not a literal is
/// built from these, and the reference binder emits exactly these.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "ref", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ref {
    /// CR 201.5, 400.7, 113.7a: the exact incarnation the ability is printed
    /// on, or its last known information once it has left.
    #[serde(deserialize_with = "no_operands")]
    Source,
    Controller {
        role: ControllerRole,
    },
    /// CR 102.1: the player whose turn it is when this reference is read.
    #[serde(deserialize_with = "no_operands")]
    ActivePlayer,
    /// CR 601.2c, 115.1: the pick announced for target group `slot`. A
    /// group that can hold several says which `member`, the first being zero;
    /// [`SetExpr::Targets`] names all of them.
    Target {
        slot: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u32>,
    },
    /// CR 301.5, 303.4: the permanent the source is attached to.
    #[serde(deserialize_with = "no_operands")]
    AttachedTo,
    /// CR 303.4m: the player the source enchants at the event or static read.
    #[serde(deserialize_with = "no_operands")]
    AttachedPlayer,
    EventObject {
        role: EventObjectRole,
    },
    EventPlayer {
        role: EventPlayerRole,
    },
    /// CR 608.2c, 608.2h: what an earlier action did. A read that measures
    /// one of its objects says which `side` of the action it means; a read
    /// that acts on or excludes the object has no side.
    Past {
        of: Past,
        role: StepRole,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<Side>,
    },
    /// CR 601.2b, 702.174a: the opponent the caster chose to pay an option of
    /// the card ([`crate::CastOption::opponent`]), for the spell and for the
    /// enters trigger of the permanent it became.
    #[serde(deserialize_with = "no_operands")]
    ChosenOpponent,
    /// A variable bound by an enclosing [`Node::ForEach`] or [`Node::Choose`]:
    /// a loop's member, or all that was picked.
    BoundVar {
        id: u32,
    },
    /// CR 607.2d, 608.2c-d: one answer to an earlier choice; `by` says whose,
    /// when it had several.
    Answer {
        of: Answered,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<By>,
    },
    /// CR 107.3, 601.2b: the value announced for X. In a cast trigger,
    /// the X announced for the cast spell (CR 107.3e).
    #[serde(deserialize_with = "no_operands")]
    AnnouncedX,
    /// CR 601.2d, 608.2d: the share of the program's divided amount
    /// announced for the pick of target group `slot` that this damage or
    /// placement acts on, as it was put on the stack.
    DividedShare {
        slot: u32,
    },
    /// CR 603.2, 608.2h: the number the triggering event carried, such as
    /// the damage dealt or the life gained ("that much", "that many").
    #[serde(deserialize_with = "no_operands")]
    EventAmount,
    /// CR 115.1, 603.2, 702.21a: the spell or ability whose announcement
    /// made a permanent a target, named by its "becomes the target" event
    /// ("that spell or ability"). A stack object, never a card.
    #[serde(deserialize_with = "no_operands")]
    EventStackObject,
    /// CR 201.5a, 113.10, 608.2h: inside an activated ability a static
    /// grants in quotes, the object whose static grants it, named by the
    /// card's name in the quotation: the incarnation the activation recorded,
    /// or its last known information once it has left.
    #[serde(deserialize_with = "no_operands")]
    Grantor,
    /// CR 611.2c, 613.4c: inside a continuous P/T change, the one member
    /// of its captured set the delta is being read for, as the effect
    /// begins ("double its power"); inside a control change, the member
    /// whose owner gains control of it (CR 108.3).
    #[serde(deserialize_with = "no_operands")]
    Recipient,
    /// CR 601.2c: inside a per-player target slot's filter, the player
    /// this pick was announced for ("for each opponent, ... target
    /// creature that player controls").
    #[serde(deserialize_with = "no_operands")]
    PickPlayer,
    /// Inside a description, the thing it describes, read for a comparison
    /// with itself ("with toughness greater than its power").
    #[serde(deserialize_with = "no_operands")]
    Described,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "player", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayerExpr {
    /// The player a reference denotes.
    Is { who: Ref },
    /// CR 109.4-109.5: the current or last known controller of an object.
    ControllerOf { object: Ref },
    /// CR 108.3: the owner of an object.
    OwnerOf { object: Ref },
    /// CR 102.2-102.3: the live opponents of one player.
    OpponentsOf {
        #[serde(rename = "of")]
        player: Box<PlayerExpr>,
    },
    /// Each player, in APNAP order.
    #[serde(deserialize_with = "no_operands")]
    EachPlayer,
    /// CR 601.2c, 608.2b: every player still legally picked for one target
    /// group, however many there are.
    Targets { slot: u32 },
    /// CR 608.2c, 608.2f: the distinct players named by a list of operands.
    Union { members: Vec<PlayerExpr> },
    /// CR 608.2h: the members for whom the condition holds, with `var`
    /// referring to the individual member during the test.
    Where {
        players: Box<PlayerExpr>,
        var: u32,
        condition: Box<Cond>,
    },
}

/// What of target group `slot` a step names: its sole pick, one `member` of a
/// group that can hold several, or, by [`SetExpr::Targets`], every pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TargetUse {
    pub slot: u32,
    pub member: Option<u32>,
}

impl TargetUse {
    /// The use a matched [`Ref::Target`] names.
    pub fn of(slot: &u32, member: &Option<u32>) -> Self {
        Self {
            slot: *slot,
            member: *member,
        }
    }
    pub fn reference(self) -> Ref {
        Ref::Target {
            slot: self.slot,
            member: self.member,
        }
    }
    pub fn set(self) -> SetExpr {
        SetExpr::One {
            object: self.reference(),
        }
    }
}

impl Ref {
    /// CR 400.7: the card the source became.
    pub const NEXT_OF_SOURCE: Self = Self::Past {
        of: Past::Next { of: Next::Source },
        role: StepRole::Objects,
        side: None,
    };

    /// The players or the number the step named `id` settled.
    pub fn kept(id: u32, role: StepRole) -> Self {
        Self::Past {
            of: Past::Step { id },
            role,
            side: None,
        }
    }

    /// The named step a reference reads.
    pub fn kept_id(&self) -> Option<u32> {
        match self {
            Self::Past { of, .. } => of.kept_id(),
            _ => None,
        }
    }

    /// The sole pick of target group `slot`.
    pub const fn target(slot: u32) -> Self {
        Self::Target { slot, member: None }
    }
    pub fn controller(context: Context) -> Self {
        Self::Controller {
            role: context.controller_role(),
        }
    }
}

impl PlayerExpr {
    pub fn opponents_of(player: Self) -> Self {
        Self::OpponentsOf {
            player: Box::new(player),
        }
    }

    pub fn opponents(context: Context) -> Self {
        Self::opponents_of(Self::you(context))
    }

    pub fn active() -> Self {
        Self::Is {
            who: Ref::ActivePlayer,
        }
    }

    /// CR 115.4, 608.2h: "that player or that planeswalker's controller": the
    /// target `slot` if it is a player, else its controller.
    pub fn target_or_controller(slot: u32) -> Self {
        let object = Ref::target(slot);
        Self::Union {
            members: vec![Self::Is { who: object }, Self::ControllerOf { object }],
        }
    }

    /// The slot of a [`Self::target_or_controller`]: one player.
    pub fn target_or_controller_slot(&self) -> Option<u32> {
        let Self::Union { members } = self else {
            return None;
        };
        match members.as_slice() {
            [
                Self::Is {
                    who: who @ Ref::Target { slot, .. },
                },
                Self::ControllerOf { object },
            ] if who == object && *who == Ref::target(*slot) => Some(*slot),
            _ => None,
        }
    }

    /// Whether this expression can denote more than one player (CR 608.2h).
    pub fn is_group(&self) -> bool {
        match self {
            Self::EachPlayer | Self::OpponentsOf { .. } | Self::Targets { .. } => true,
            one if one.target_or_controller_slot().is_some() => false,
            Self::Union { members } => members.len() > 1 || members.iter().any(Self::is_group),
            Self::Where { players, .. } => players.is_group(),
            Self::Is {
                who:
                    Ref::Past {
                        of: Past::Step { .. },
                        ..
                    },
            } => true,
            Self::ControllerOf {
                object:
                    Ref::Past {
                        of: Past::Step { .. },
                        ..
                    },
            }
            | Self::OwnerOf {
                object:
                    Ref::Past {
                        of: Past::Step { .. },
                        ..
                    },
            } => true,
            _ => false,
        }
    }

    /// CR 608.2h: whether this denotes at most one player, whom a number can
    /// be of.
    pub fn names_one(&self) -> bool {
        match self {
            Self::EachPlayer | Self::OpponentsOf { .. } | Self::Targets { .. } => false,
            one if one.target_or_controller_slot().is_some() => true,
            Self::Where { players, .. } => players.names_one(),
            Self::Union { members } => {
                matches!(members.as_slice(), [player] if player.names_one())
            }
            Self::Is { who } => matches!(
                who,
                Ref::Controller { .. }
                    | Ref::Target { .. }
                    | Ref::EventPlayer { .. }
                    | Ref::BoundVar { .. }
                    | Ref::ChosenOpponent
                    | Ref::Answer { .. }
            ),
            Self::ControllerOf { object } | Self::OwnerOf { object } => matches!(
                object,
                Ref::Source
                    | Ref::Grantor
                    | Ref::EventObject { .. }
                    | Ref::BoundVar { .. }
                    | Ref::Target { .. }
                    | Ref::Past {
                        of: Past::Cost { .. },
                        ..
                    }
            ),
        }
    }

    /// CR 726.3: "the monarch", the one player with this mark, if any.
    pub fn the_marked(name: MarkName, var: u32) -> Self {
        Self::Where {
            players: Box::new(Self::EachPlayer),
            var,
            condition: Box::new(Cond::Marked {
                name,
                is: None,
                players: Self::Is {
                    who: Ref::BoundVar { id: var },
                },
            }),
        }
    }

    /// The mark a [`PlayerExpr::the_marked`] names.
    pub fn marked(&self) -> Option<MarkName> {
        match self {
            Self::Where {
                players,
                var,
                condition,
            } if **players == Self::EachPlayer => match &**condition {
                Cond::Marked {
                    name,
                    is: None,
                    players:
                        Self::Is {
                            who: Ref::BoundVar { id },
                        },
                } if id == var => Some(*name),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn is_opponents_of_you(&self) -> bool {
        matches!(self, Self::OpponentsOf { player } if player.is_you())
    }

    /// "You" in `context` (CR 109.5).
    pub fn you(context: Context) -> Self {
        Self::Is {
            who: Ref::controller(context),
        }
    }
    pub fn target(slot: u32) -> Self {
        Self::Is {
            who: Ref::target(slot),
        }
    }
    pub fn event(role: EventPlayerRole) -> Self {
        Self::Is {
            who: Ref::EventPlayer { role },
        }
    }
    /// True for "you" in any role.
    pub fn is_you(&self) -> bool {
        matches!(
            self,
            Self::Is {
                who: Ref::Controller { .. }
            }
        )
    }
    pub fn target_slot(&self) -> Option<u32> {
        match self {
            Self::Is {
                who: Ref::Target { slot, .. },
            } => Some(*slot),
            _ => None,
        }
    }
    pub fn is_target(&self) -> bool {
        self.target_slot().is_some()
    }
    pub fn is_event_player(&self) -> bool {
        matches!(
            self,
            Self::Is {
                who: Ref::EventPlayer { .. }
            }
        )
    }
}
