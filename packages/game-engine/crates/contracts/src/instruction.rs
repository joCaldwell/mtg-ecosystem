use crate::{FunctioningZone, Quantity, StaticEffect, TriggeredAbility, fixed, kernel, kir};
use schemars::JsonSchema;
use serde::Serialize;

// Tagged operations are deliberate; unknown variants and fields reject.
// https://serde.rs/enum-representations.html
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Instruction {
    /// One Kernel IR node. `kir::check` is its whole admission decision and
    /// the core kernel interpreter its only executor.
    Kernel { node: kir::Node, source_block: u32 },
}

impl Instruction {
    /// CR 400.7j, 603.7c: the delayed body follows one battlefield
    /// move and any effects created on the way.
    pub fn captures_battlefield_move(range: &[Self], block: u32) -> bool {
        use kir::Verb;
        let Some((first, later)) = range.split_first() else {
            return false;
        };
        let Self::Kernel { node, .. } = first;
        first.source_block() == block
            && matches!(first.verb(), Some(Verb::Move { .. }))
            && kir::supplies(node, kir::Singles::NONE)
                .is_some_and(|supply| supply.one && supply.enters())
            && later.iter().all(|i| {
                i.source_block() == block
                    && matches!(
                        i.verb(),
                        Some(Verb::Continuous(_) | Verb::InstallReplacement { .. })
                    )
            })
    }

    /// The entry this instruction saves, when it is named.
    pub fn kept(&self) -> Option<u32> {
        let Self::Kernel { node, .. } = self;
        node.kept()
    }

    /// CR 500.7, 603.7c: this adds one turn, the controller's, so "that
    /// turn" in the next instruction can only mean it.
    pub fn adds_own_turn(&self) -> bool {
        matches!(self.verb(), Some(kir::Verb::AddTurns { player, count: 1 }) if player.is_you())
    }

    /// CR 111.1, 707.2: the recipes at the token's recorded node.
    /// Copies also carry the chosen original, so they may be nested
    /// under an object choice such as populate (CR 701.36a).
    pub fn token_parts_at(&self, path: &[u32]) -> Option<&[kir::TokenPart]> {
        let Self::Kernel { node, .. } = self;
        let kir::Verb::CreateTokens { parts, .. } = node.at(path)?.verb()? else {
            return None;
        };
        (kir::TokenPart::sole_copy(parts).is_some()
            || node.performed_once_at(path).is_some()
            || node.repeated_recipe_at(path).is_some())
        .then_some(parts)
    }

    /// One kernel verb as an instruction.
    pub fn act(verb: kir::Verb, source_block: u32) -> Self {
        Self::Kernel {
            node: kir::Node::Do(verb),
            source_block,
        }
    }

    /// CR 111.1: "you" in `context` create `count` tokens of `token`.
    pub fn create_tokens(
        context: kir::Context,
        count: u32,
        token: kir::TokenSpec,
        source_block: u32,
    ) -> Self {
        Self::act(
            kir::Verb::CreateTokens {
                controller: kir::PlayerExpr::you(context),
                parts: vec![kir::TokenPart {
                    count: kir::Amount::fixed(i64::from(count)),
                    token,
                }],
                tapped: false,
                attacking: None,
                counters: vec![],
                attached: None,
            },
            source_block,
        )
    }

    /// CR 611.2c, 613.4c, 514.2: `what` gets +`power`/+`toughness` until end
    /// of turn.
    pub fn pump(
        what: kir::SetExpr,
        power: Quantity,
        toughness: Quantity,
        source_block: u32,
    ) -> Self {
        Self::act(
            kir::Verb::continuous(
                what,
                kir::Until::EndOfTurn,
                vec![kir::Change::PowerToughness {
                    power: kir::Amount::Fixed { value: power },
                    toughness: kir::Amount::Fixed { value: toughness },
                }],
            ),
            source_block,
        )
    }

    /// The set, power and toughness of a kernel end-of-turn pump.
    pub fn pumped(&self) -> Option<(&kir::SetExpr, &Quantity, &Quantity, u32)> {
        match self.verb() {
            kernel!(Continuous(kir::Lasting {
                hold: kir::Fixed {
                    what,
                    until: kir::Until::EndOfTurn,
                },
                changes,
            })) => match changes.as_slice() {
                [
                    kir::Change::PowerToughness {
                        power: fixed!(power),
                        toughness: fixed!(toughness),
                    },
                ] => Some((what, power, toughness, self.source_block())),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 701.8: destroy the target of `slot` (CR 701.19c when
    /// `regeneration_forbidden`).
    pub fn destroy_target(slot: u32, regeneration_forbidden: bool, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Destroy {
                what: kir::SetExpr::target(slot),
                regeneration_forbidden,
            },
            source_block,
        )
    }

    /// The slot, optionality, regeneration prohibition and block of a destroy
    /// of one announced target.
    pub fn target_destroy(&self) -> Option<(u32, bool, bool, u32)> {
        let Self::Kernel { node, source_block } = self;
        let (body, optional) = match node.unnamed() {
            kir::Node::Optional {
                chooser,
                up_to: false,
                node,
            } if chooser.is_you() => (node.as_ref(), true),
            _ => (node, false),
        };
        let kir::Verb::Destroy {
            what:
                kir::SetExpr::One {
                    object: kir::Ref::Target { slot, .. },
                },
            regeneration_forbidden,
        } = body.verb()?
        else {
            return None;
        };
        Some((*slot, optional, *regeneration_forbidden, *source_block))
    }

    /// CR 400.3: move the target of `slot` to `to`.
    pub fn move_target(slot: u32, to: kir::Destination, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Move {
                what: kir::SetExpr::target(slot),
                to,
            },
            source_block,
        )
    }

    /// CR 701.26a: tap the target of `slot`.
    pub fn tap_target(slot: u32, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Tap {
                what: kir::SetExpr::target(slot),
            },
            source_block,
        )
    }

    /// CR 701.26b: untap the target of `slot`.
    pub fn untap_target(slot: u32, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Untap {
                what: kir::SetExpr::target(slot),
            },
            source_block,
        )
    }

    /// CR 701.26b: untap every land "you" in `context` control.
    pub fn untap_lands_you_control(context: kir::Context, source_block: u32) -> Self {
        Self::act(
            kir::Verb::Untap {
                what: kir::SetExpr::lands_you_control(context),
            },
            source_block,
        )
    }

    /// The verb of a single-verb kernel instruction.
    pub fn verb(&self) -> Option<&kir::Verb> {
        match self {
            Self::Kernel { node, .. } => node.verb(),
        }
    }

    pub fn source_block(&self) -> u32 {
        let Self::Kernel { source_block, .. } = self;
        *source_block
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StaticAbility {
    pub functioning_zone: FunctioningZone,
    pub effect: StaticEffect,
}

impl StaticAbility {
    /// CR 611.3a: "During your turn, this creature has first strike": the
    /// keywords it gives its own holder, and while what is so.
    pub fn held_keywords(&self) -> Option<(&[crate::Keyword], &kir::Cond)> {
        match &self.effect {
            StaticEffect::Continuous(kir::Lasting {
                hold:
                    kir::Open {
                        scope: kir::Scope::Source,
                        condition: Some(condition),
                    },
                changes,
            }) if self.functioning_zone == FunctioningZone::Battlefield => {
                match changes.as_slice() {
                    [kir::Change::AddKeywords { keywords }] => Some((keywords, condition)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// CR 113.10a, 611.2a: an ability a resolving instruction grants: a quoted
/// one of a continuous change, or the cast trigger a spell rule gives.
#[derive(Clone, Copy, Debug)]
pub enum StepAbility<'a> {
    Granted(&'a kir::GrantedAbility),
    SpellTrigger(&'a TriggeredAbility),
    /// CR 114.4: a triggered ability of an emblem `Verb::CreateEmblem` makes.
    EmblemTrigger(&'a TriggeredAbility),
}

/// The abilities the instruction `verb` grants, in change order: none
/// unless it is a grant step (`Definition::grant_steps`).
pub fn grant_step_abilities(verb: &kir::Verb) -> impl Iterator<Item = StepAbility<'_>> {
    let triggers = match verb {
        kir::Verb::InstallRule {
            rule: kir::InstallableRule::SpellRule(kir::SpellRule { gives, .. }),
            ..
        } => (gives.trigger().map(StepAbility::SpellTrigger).into_iter()).collect(),
        kir::Verb::CreateEmblem { triggered, .. } => {
            triggered.iter().map(StepAbility::EmblemTrigger).collect()
        }
        _ => vec![],
    };
    step_grants(verb).map(StepAbility::Granted).chain(triggers)
}

/// Whether `verb` is a grant step (`Definition::grant_steps`): it grants
/// an ability, gives a spell a cast option or makes an emblem, whose abilities a
/// step index names.
pub(crate) fn is_grant_step(verb: &kir::Verb) -> bool {
    let option = |rule: &kir::InstallableRule| {
        matches!(
            rule,
            kir::InstallableRule::SpellRule(kir::SpellRule {
                gives: kir::SpellRuleGift::Option(_),
                ..
            })
        )
    };
    match verb {
        kir::Verb::CreateEmblem { .. } => true,
        kir::Verb::InstallRule { rule, .. } if option(rule) => true,
        _ => grant_step_abilities(verb).next().is_some(),
    }
}

/// CR 113.10a, 707.9a: the quoted abilities one resolving grant step gives, in
/// change order; those of a copy are in its list of exceptions.
pub fn step_grants(verb: &kir::Verb) -> impl Iterator<Item = &kir::GrantedAbility> {
    let changes = match verb {
        kir::Verb::Continuous(kir::Lasting { changes, .. }) => changes.as_slice(),
        _ => &[],
    };
    changes.iter().flat_map(|change| {
        let (granted, copied): (_, &[_]) = match change {
            kir::Change::GrantAbility { ability } => (Some(ability), &[]),
            kir::Change::Copy { exceptions, .. } => (None, exceptions),
            _ => (None, &[]),
        };
        (granted.into_iter()).chain(copied.iter().filter_map(|c| c.ability().map(|(a, _)| a)))
    })
}
