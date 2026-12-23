use super::*;
use crate::SpellProgram;

/// CR 601.2, 611.3: what playing a card under a [`StaticRule::PlayPermission`]
/// does to that spell or land and to the permanent it becomes. A copy and a
/// card that left and returned have none of it (CR 400.7, 707.10).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rider", rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionRider {
    /// CR 614.1a: "If a spell cast this way would be put into your graveyard,
    /// exile it instead."
    ExileInstead,
    /// CR 614.1c: "it enters with [count] [counter] counters on it", when the
    /// spell matches `spell`.
    EntryCounters {
        counter: CounterKind,
        count: u32,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        spell: Pred,
    },
    /// CR 611.2a, 611.3d: "it gains [ability]". The program's one instruction
    /// changes the captured spell or land as it is played, and the change
    /// stays after the permission's source left.
    Gains { program: Box<SpellProgram> },
}

impl PermissionRider {
    /// CR 611.2a: what the played card gains, for `until`.
    pub fn gains(change: Change, until: Until, source_block: u32) -> Self {
        let verb = Verb::continuous(SetExpr::kept(0), until, vec![change]);
        Self::Gains {
            program: Box::new(SpellProgram::body(Node::Do(verb), source_block)),
        }
    }

    pub fn program(&self) -> Option<&SpellProgram> {
        match self {
            Self::Gains { program } => Some(program),
            Self::ExileInstead | Self::EntryCounters { .. } => None,
        }
    }

    /// CR 113.10a: a quoted trigger is checked as a resolving grant's is.
    fn admitted(&self, action: PlayAction) -> bool {
        match self {
            Self::ExileInstead => action == PlayAction::Cast,
            Self::EntryCounters {
                counter,
                count,
                spell,
            } => *count > 0 && counter.admitted() && cast_spell_filter_admitted(spell),
            Self::Gains { program } => {
                let [
                    crate::Instruction::Kernel {
                        node:
                            node @ Node::Do(Verb::Continuous(Lasting {
                                hold:
                                    Fixed {
                                        what:
                                            SetExpr::Past {
                                                of: Past::Kept { id: 0 },
                                                reached: None,
                                                ..
                                            },
                                        until: Until::EndOfTurn | Until::Indefinite,
                                    },
                                changes,
                            })),
                        source_block,
                    },
                ] = program.instructions.as_slice()
                else {
                    return false;
                };
                **program == SpellProgram::body(node.clone(), *source_block)
                    && matches!(changes.as_slice(), [change] if match change {
                        Change::AddKeywords { keywords } => {
                            matches!(keywords.as_slice(), [KeywordAbility::Haste])
                        }
                        Change::GrantAbility {
                            ability: GrantedAbility::Triggered(ability),
                        } => granted_triggered_supported(None, ability),
                        _ => false,
                    })
            }
        }
    }
}

/// CR 113.6m, 116.2a, 601.2b, 611.3: the play permissions the engine reads.
/// `matching` says whether the scope is one a spell rule may read.
pub(super) fn play_permission_admitted(
    rule: &StaticRule,
    functioning_zone: crate::FunctioningZone,
    definition: &crate::Definition,
    on_battlefield: bool,
    matching: bool,
) -> bool {
    let StaticRule::PlayPermission {
        zone,
        affects,
        action,
        use_limit,
        cost,
        riders,
    } = rule
    else {
        return false;
    };
    let gains = riders.iter().filter(|r| r.program().is_some()).count();
    if use_limit.is_some_and(|limit| limit.maximum == 0)
        || !cost.as_ref().is_none_or(PermissionCost::valid)
        || !riders.iter().all(|rider| rider.admitted(*action))
        || gains > 1
        // CR 116.2a: playing a land pays nothing.
        || (*action == PlayAction::Play && cost.is_some())
    {
        return false;
    }
    match affects {
        // CR 118.9, 702.34a: a card's own permission may carry any admitted
        // cost and functions where the card is.
        Scope::Source => {
            use_limit.is_none()
                && *action == PlayAction::Cast
                && match zone {
                    PlayZone::OwnGraveyard => functioning_zone == crate::FunctioningZone::Graveyard,
                    PlayZone::Exile => functioning_zone == crate::FunctioningZone::Exile,
                    PlayZone::OwnLibraryTop => false,
                }
        }
        // A granted permission may add to the cost; it replaces it only with
        // the flashback "equal to that card's mana cost".
        Scope::Matching { .. } => {
            let plain = use_limit.is_none() && cost.is_none() && riders.is_empty();
            on_battlefield
                && matching
                && *zone != PlayZone::Exile
                && (plain && *zone == PlayZone::OwnLibraryTop
                    || definition.layout == crate::FaceLayout::Single)
                && cost.as_ref().is_none_or(|cost| {
                    cost.alternative.is_none()
                        || (use_limit.is_none()
                            && *zone == PlayZone::OwnGraveyard
                            && cost.own_mana_flashback())
                })
        }
    }
}
