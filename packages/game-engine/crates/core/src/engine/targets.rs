//! The targets of a spell or ability. CR 115, 601.2c-d, 603.3d, 608.2b and
//! 707.10c: which targets each printed group may be given, how many, the
//! picks an invocation keeps, and which of them are still legal.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use std::borrow::Cow;

use super::*;
use mtg_contracts::Picker;
use mtg_contracts::kir::{Place, PlayerExpr};

mod rounds;
use rounds::{Asked, asked, can_be_picked, draw, next_round, same_picker};

/// One announced target and each viewer's handle for it as it was chosen.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnnouncedTarget {
    Object {
        object: ObjectId,
        handles: Vec<publish::StoredObjectHandle>,
    },
    Player {
        player: PlayerId,
    },
    Stack {
        stack: StackId,
        handles: Vec<publish::HandleId<b's'>>,
    },
}

impl AnnouncedTarget {
    pub(super) fn candidate(&self) -> Candidate<Rules> {
        match *self {
            Self::Object { object, .. } => Candidate::Object { object },
            Self::Player { player } => Candidate::Player { player },
            Self::Stack { stack, .. } => Candidate::Stack { stack },
        }
    }

    pub fn object(&self) -> Option<ObjectId> {
        match self {
            Self::Object { object, .. } => Some(*object),
            _ => None,
        }
    }

    pub fn player(&self) -> Option<PlayerId> {
        match self {
            Self::Player { player } => Some(*player),
            _ => None,
        }
    }

    pub fn stack(&self) -> Option<StackId> {
        match self {
            Self::Stack { stack, .. } => Some(*stack),
            _ => None,
        }
    }

    /// The target as a recipient of damage.
    pub(super) fn entity(&self) -> Option<TargetEntity> {
        match *self {
            Self::Object { object, .. } => Some(TargetEntity::Object { object }),
            Self::Player { player } => Some(TargetEntity::Player { player }),
            Self::Stack { .. } => None,
        }
    }
}

/// One pick of a group of targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub target: AnnouncedTarget,
    /// CR 601.2c: the player this target was picked for, in a group with a
    /// number for each of several players, or by, in a group another player
    /// than its controller picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    /// CR 601.2d: the share of a divided amount announced for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Quantity>,
}

/// The picks of each printed group, in printed order, an empty one included.
/// While targets are being chosen it holds the groups chosen so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Picks(pub Vec<Vec<Pick>>);

impl Picks {
    /// `target` as the only pick, for a quote: it names no handles.
    pub(super) fn quoted(target: &Candidate<Rules>) -> Result<Self, String> {
        let handles = vec![];
        let target = match *target {
            Candidate::Object { object } => AnnouncedTarget::Object { object, handles },
            Candidate::Player { player } => AnnouncedTarget::Player { player },
            Candidate::Stack { stack } => AnnouncedTarget::Stack {
                stack,
                handles: vec![],
            },
            _ => return Err("not a target".into()),
        };
        Ok(Self(vec![vec![Pick {
            target,
            player: None,
            share: None,
        }]]))
    }

    pub fn unannounced(&self) -> bool {
        self.0.is_empty()
    }

    pub fn groups(&self) -> &[Vec<Pick>] {
        &self.0
    }

    pub fn group(&self, slot: u32) -> &[Pick] {
        self.0.get(slot as usize).map_or(&[], Vec::as_slice)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Pick> {
        self.0.iter().flatten()
    }

    /// Each pick with its group.
    pub(super) fn placed(&self) -> impl Iterator<Item = (u32, &Pick)> {
        (0..)
            .zip(&self.0)
            .flat_map(|(slot, group)| group.iter().map(move |pick| (slot, pick)))
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }

    pub(super) fn pick(&self, at: TargetUse) -> Option<&Pick> {
        self.group(at.slot).get(at.member.unwrap_or(0) as usize)
    }

    pub(super) fn object(&self, at: TargetUse) -> Option<ObjectId> {
        self.pick(at)?.target.object()
    }

    pub(super) fn player(&self, at: TargetUse) -> Option<PlayerId> {
        self.pick(at)?.target.player()
    }

    pub(super) fn stack(&self, at: TargetUse) -> Option<StackId> {
        self.pick(at)?.target.stack()
    }

    /// CR 115.9c: the different objects and players chosen.
    pub(super) fn distinct(&self) -> Vec<Candidate<Rules>> {
        let mut chosen = vec![];
        for pick in self.iter() {
            let target = pick.target.candidate();
            if !chosen.contains(&target) {
                chosen.push(target);
            }
        }
        chosen
    }

    /// CR 115.1: the objects among the targets.
    pub fn objects(&self) -> impl Iterator<Item = ObjectId> {
        self.iter().filter_map(|pick| pick.target.object())
    }

    /// CR 115.1, 601.2c: the objects among the targets, a spell as the card
    /// it is, for a cost that reads them.
    pub(super) fn priced(&self, txn: &RulesTxn) -> Vec<ObjectId> {
        let spell = |pick: &Pick| {
            let entry = txn.entry(pick.target.stack()?).ok()?;
            entry.kind.is_spell().then_some(entry.source).flatten()
        };
        self.iter()
            .filter_map(|pick| pick.target.object().or_else(|| spell(pick)))
            .collect()
    }

    /// The players and the objects outside the stack among the targets.
    pub(super) fn entities(&self) -> BTreeSet<TargetEntity> {
        self.iter()
            .filter_map(|pick| pick.target.entity())
            .collect()
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// CR 115.7, 707.10c: the same picks with new targets, given in order.
    /// Each keeps its player and its share.
    pub(super) fn retargeted(&self, targets: &[AnnouncedTarget]) -> Self {
        let mut targets = targets.iter();
        Self(
            (self.0.iter())
                .map(|group| {
                    (group.iter().zip(targets.by_ref()))
                        .map(|(pick, target)| Pick {
                            target: target.clone(),
                            ..pick.clone()
                        })
                        .collect()
                })
                .collect(),
        )
    }

    /// CR 601.2d: the announced shares, in order; empty when nothing is divided.
    pub(super) fn shares(&self) -> Vec<Quantity> {
        self.iter().filter_map(|pick| pick.share.clone()).collect()
    }

    /// The share announced for this target of a divided group.
    pub(super) fn share_of(&self, slot: u32, target: TargetEntity) -> Option<Quantity> {
        (self.group(slot).iter())
            .find(|pick| pick.target.entity() == Some(target))?
            .share
            .clone()
    }

    pub(super) fn set_shares(&mut self, slot: u32, shares: Vec<Quantity>) {
        for (pick, share) in self.0[slot as usize].iter_mut().zip(shares) {
            pick.share = Some(share);
        }
    }
}

impl Resolving {
    /// CR 608.2b: whether the pick was made and was legal as the resolution
    /// began. A use that names no member of a group holds while any of its
    /// picks is.
    pub(super) fn legal(&self, at: TargetUse) -> bool {
        (self.legal_targets.get(at.slot as usize)).is_some_and(|group| match at.member {
            Some(member) => group.get(member as usize) == Some(&true),
            None => group.contains(&true),
        })
    }

    /// CR 608.2b: it has targets and every one of them is illegal. An empty
    /// group names no target (CR 115.6).
    pub(super) fn all_targets_illegal(&self) -> bool {
        let mut picks = self.legal_targets.iter().flatten().peekable();
        picks.peek().is_some() && picks.all(|legal| !legal)
    }

    pub(super) fn facts(&self, at: TargetUse) -> Option<&TargetFacts> {
        let facts = self.target_facts.get(at.slot as usize)?;
        match at.member {
            Some(index) => facts.get(index as usize)?.as_ref(),
            None if facts.len() == 1 => facts.first()?.as_ref(),
            None => None,
        }
    }

    /// The object a legal pick names.
    pub(super) fn legal_object(&self, entry: &StackInstance, at: TargetUse) -> Option<ObjectId> {
        (self.legal(at)).then(|| entry.targets.object(at)).flatten()
    }

    /// CR 608.2b: the picks of these groups that are still legal.
    pub(super) fn legal_picks<'a>(
        &'a self,
        entry: &'a StackInstance,
        slots: &'a [u32],
    ) -> impl Iterator<Item = &'a Pick> {
        slots.iter().flat_map(|&slot| {
            let legal = self.legal_targets.get(slot as usize).into_iter().flatten();
            (entry.targets.group(slot).iter().zip(legal))
                .filter_map(|(pick, legal)| legal.then_some(pick))
        })
    }

    /// The recipient of damage a legal pick names.
    pub(super) fn legal_entity(
        &self,
        entry: &StackInstance,
        at: TargetUse,
    ) -> Option<TargetEntity> {
        (self.legal(at))
            .then(|| entry.targets.pick(at)?.target.entity())
            .flatten()
    }
}

/// CR 115.1, 601.2c: what chooses targets: a spell or ability on the stack,
/// one proposed before it has an entry, or a copy not yet placed.
pub(super) struct Targeting<'a> {
    pub controller: PlayerId,
    /// Whether it is a spell, not an ability.
    pub spell: bool,
    /// The characteristics protection and the description read; `None` when
    /// they cannot be read, and then no object is a legal target.
    pub characteristics: Option<Cow<'a, Characteristics>>,
    pub source: Option<ObjectId>,
    /// The owner of a spell copy that has no identity yet.
    pub owner: Option<PlayerId>,
    /// The entry whose event and source facts the description reads.
    pub entry: Option<&'a StackInstance>,
    /// The stack object that cannot be its own target (CR 115.5).
    pub itself: Option<StackId>,
    pub x: XBound<'a>,
}

impl<'a> Targeting<'a> {
    pub(super) fn entry(txn: &'a RulesTxn, entry: &'a StackInstance) -> Self {
        Self {
            controller: entry.controller,
            spell: entry.kind.is_spell(),
            characteristics: txn.targeting_characteristics(entry).ok(),
            source: entry.source,
            owner: None,
            entry: Some(entry),
            itself: Some(entry.id),
            x: XBound::Entry(entry.declaration.x.as_ref()),
        }
    }

    /// Before X is announced: every other printed criterion applies.
    pub(super) fn before_x(self) -> Self {
        Self {
            x: XBound::Unannounced,
            ..self
        }
    }

    /// A `spell`, or an ability, `player` may announce.
    pub(super) fn proposed(
        player: PlayerId,
        spell: bool,
        characteristics: &'a Characteristics,
        source: Option<ObjectId>,
        entry: Option<&'a StackInstance>,
    ) -> Self {
        Self {
            controller: player,
            spell,
            characteristics: Some(Cow::Borrowed(characteristics)),
            source,
            owner: None,
            entry,
            itself: entry.map(|entry| entry.id),
            x: XBound::Unannounced,
        }
    }
}

/// Which sorts of target a group admits.
#[derive(Default)]
struct Admits {
    players: bool,
    permanents: bool,
    cards: bool,
    stack: bool,
}

fn admits(spec: &TargetSpec) -> Admits {
    let mut admits = Admits::default();
    for kind in &spec.things {
        match kind.place {
            Place::Players { .. } => admits.players = true,
            Place::Battlefield => admits.permanents = true,
            Place::Cards { .. } => admits.cards = true,
            Place::Stack { .. } => admits.stack = true,
        }
    }
    admits
}

impl RulesTxn {
    /// CR 601.2c, 608.2b: whether `target` is a legal target of `spec`.
    /// `pick` is the player it is picked for.
    pub(super) fn target_legal(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        target: &Candidate<Rules>,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        match *target {
            Candidate::Player { player } => Ok(self.player_target_named(by, spec, player)?
                && self.is_live(player)
                && self.player_targetable_by(player, by.controller)?
                && by
                    .characteristics
                    .as_deref()
                    .map(|source| self.player_protected_from(player, source, by.controller, None))
                    .transpose()?
                    == Some(false)),
            Candidate::Object { object } => self.object_target_legal(by, spec, object, pick),
            Candidate::Stack { stack } => Ok(by.itself != Some(stack)
                && (self.state.rules.stack.iter())
                    .find(|entry| entry.id == stack)
                    .map(|entry| self.stack_target_named(by, spec, entry, pick))
                    .transpose()?
                    .unwrap_or(false)),
            _ => Ok(false),
        }
    }

    /// CR 601.2c: visits every legal target of `spec`, players first in turn
    /// order, until `visit` returns `false`. Offers, retargeting, copies and
    /// the check that a proposal has targets all read this.
    fn visit_targets(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        pick: Option<PlayerId>,
        visit: &mut dyn FnMut(Candidate<Rules>) -> bool,
    ) -> Result<(), String> {
        let admits = admits(spec);
        let rules = &self.state.rules;
        let players = (admits.players.then(|| self.live_players()))
            .into_iter()
            .flatten()
            .map(|player| Candidate::Player { player });
        // No target is in a library. Both lists are in one order.
        let objects = match (admits.cards, admits.permanents) {
            (true, _) => rules.objects.outside_libraries(),
            (false, true) => rules.objects.battlefield_cards(),
            (false, false) => &[],
        };
        let objects = (objects.iter()).map(|card| Candidate::Object {
            object: rules.objects[card].id,
        });
        let stack = (admits.stack.then(|| rules.stack.iter()))
            .into_iter()
            .flatten()
            .map(|entry| Candidate::Stack { stack: entry.id });
        for candidate in players.chain(objects).chain(stack) {
            if let Some(entry) = by.entry
                && entry.payment.lock.is_none()
                && entry.cast.as_ref().is_some_and(|cast| cast.target_timing)
            {
                let test = proposals::timing_test(self.stack_definition(entry)?)
                    .ok_or("missing timing permission")?;
                if !proposals::timing_candidate(
                    self,
                    self.current(entry.source_id()?)?,
                    test,
                    &candidate,
                )? {
                    continue;
                }
            }
            if self.target_legal(by, spec, &candidate, pick)? && !visit(candidate) {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn legal_targets(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        pick: Option<PlayerId>,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        let mut found = vec![];
        self.visit_targets(by, spec, pick, &mut |candidate| {
            found.push(candidate);
            true
        })?;
        Ok(found)
    }

    /// CR 601.2b-c: how many targets `spec` can be given before X is announced.
    pub(super) fn count_legal_targets(
        &self,
        entry: &StackInstance,
        spec: &TargetSpec,
    ) -> Result<u32, String> {
        let mut count = 0;
        let by = Targeting::entry(self, entry).before_x();
        self.visit_targets(&by, spec, None, &mut |_| {
            count += 1;
            true
        })?;
        Ok(count)
    }

    /// CR 601.2c, 603.3d: whether the choices the program still requires can
    /// be made.
    pub(super) fn has_required_targets(
        &self,
        program: &SpellProgram,
        by: &Targeting<'_>,
    ) -> Result<bool, String> {
        has_required_targets(self, program, by)
    }

    /// [`Self::has_required_targets`] of the entry announcing on top of the
    /// stack, or of one of the modes it may still choose.
    pub(super) fn top_has_required_targets(&self) -> Result<bool, String> {
        let top = self.top()?;
        let source = self.targeting_characteristics(top)?;
        if top.declaration.modes.is_none()
            && let Some(modal) = self.modal_declaration(top)?
        {
            return self.modal_has_selection(
                modal,
                top.controller,
                &source,
                top.source,
                top.declaration.options.as_deref().unwrap_or_default(),
                // CR 603.3d: a modal trigger's mode targets read its event too.
                Some(top),
            );
        }
        let by = Targeting::proposed(
            top.controller,
            top.kind.is_spell(),
            &source,
            top.source,
            Some(top),
        );
        self.has_required_targets(self.program_for(top)?, &by)
    }

    /// CR 601.2c: the fewest and most picks the entry announces for `spec`
    /// when `eligible` targets are legal; for each player, in a group with a
    /// number for each.
    pub(super) fn target_bounds(
        &self,
        entry: &StackInstance,
        spec: &TargetSpec,
        eligible: u32,
    ) -> Result<(u32, u32), String> {
        target_bounds(self, entry, spec, eligible)
    }

    /// CR 601.2c, 603.3d: the top entry has groups, and as announced each of
    /// them is empty, so there is nothing to ask.
    pub(super) fn announces_no_targets(&self) -> Result<bool, String> {
        let entry = self.top()?;
        let targets = &self.program_for(entry)?.targets;
        for spec in targets {
            // A printed number is never zero.
            if spec.number.fixed().is_some()
                || spec.number.each.is_some()
                || self.target_bounds(entry, spec, u32::MAX)?.1 != 0
            {
                return Ok(false);
            }
        }
        Ok(!targets.is_empty())
    }

    /// The question for the groups chosen next; none for a random target.
    pub(super) fn target_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        target_decision(self)
    }

    /// CR 608.2b: which picks of `entry` are legal now, by group.
    pub(crate) fn target_legality(&self, entry: &StackInstance) -> Result<Vec<Vec<bool>>, String> {
        if entry.targets.count() == 0 {
            return Ok(entry.targets.groups().iter().map(|_| vec![]).collect());
        }
        let program = self.program_for(entry)?;
        let by = Targeting::entry(self, entry);
        let mut legality: Vec<Vec<bool>> = (program.targets.iter().zip(entry.targets.groups()))
            .map(|(spec, group)| {
                let legal = (group.iter())
                    .map(|pick| self.target_legal(&by, spec, &pick.target.candidate(), pick.player))
                    .collect::<Result<_, _>>()?;
                self.legal_together(&by, spec, entry, legal)
            })
            .collect::<Result<_, _>>()?;
        // CR 608.2b: an object must still belong to the player picked with it.
        // Each target is judged alone: a player who became illegal doesn't take
        // their objects along (Yosei, the Morning Star, ruling 2017-11-17).
        for spec in &program.targets {
            let Some(slot) = spec.related_player() else {
                continue;
            };
            if spec.slot as usize >= legality.len() {
                break;
            }
            let player = entry
                .targets
                .group(slot)
                .first()
                .and_then(|p| p.target.player());
            for (pick, legal) in entry
                .targets
                .group(spec.slot)
                .iter()
                .zip(&mut legality[spec.slot as usize])
            {
                if *legal {
                    *legal = if let Some(player) = player {
                        self.holds_together(
                            &by,
                            spec,
                            vec![pick.target.candidate(), Candidate::Player { player }],
                        )?
                    } else {
                        false
                    };
                }
            }
        }
        Ok(legality)
    }

    /// CR 608.2b, 608.2h: no pick of a group is legal once the group doesn't
    /// satisfy its own condition. A comparison still reads what a pick that is
    /// no longer legal is or last was; a total counts the legal ones. Objects
    /// of a targeted player are judged one by one.
    fn legal_together(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        entry: &StackInstance,
        legal: Vec<bool>,
    ) -> Result<Vec<bool>, String> {
        let all = match &spec.together {
            None => return Ok(legal),
            Some(Together::Same { with: Some(_), .. }) => return Ok(legal),
            Some(Together::Same { .. } | Together::Different { .. }) => true,
            Some(_) => false,
        };
        let picks = (entry.targets.group(spec.slot).iter().zip(&legal))
            .filter(|(_, legal)| all || **legal)
            .map(|(pick, _)| pick.target.candidate())
            .collect::<Vec<_>>();
        Ok(if self.holds_together(by, spec, picks)? {
            legal
        } else {
            vec![false; legal.len()]
        })
    }

    /// Whether `picks` satisfy the group's own condition.
    pub(super) fn holds_together(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        picks: Vec<Candidate<Rules>>,
    ) -> Result<bool, String> {
        let all = (0..picks.len() as u32).collect::<Vec<_>>();
        let rule = self.together_rule(by, spec, vec![0], &picks, &all)?;
        Ok(rule.is_none_or(|rule| rule.holds(&[all])))
    }

    /// CR 601.2c: the group's own condition, on the picks of `slots` among
    /// `candidates`; `members` are the candidates it is about.
    pub(super) fn together_rule(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        slots: Vec<u32>,
        candidates: &[Candidate<Rules>],
        members: &[u32],
    ) -> Result<Option<JointRule>, String> {
        together_rule(self, by, spec, slots, candidates, members)
    }

    /// CR 601.2c, 603.3d: saves the answered picks, or the random one, on the
    /// top entry, with each viewer's handle for what was chosen. Whether every
    /// target is chosen now.
    pub(super) fn store_targets(&mut self, id: StackId) -> Result<bool, String> {
        store_targets(self, id)
    }

    /// The chosen target with each viewer's handle for it.
    pub(super) fn capture_target(
        &mut self,
        candidate: &Candidate<Rules>,
    ) -> Result<AnnouncedTarget, String> {
        Ok(match *candidate {
            Candidate::Player { player } => AnnouncedTarget::Player { player },
            Candidate::Object { object } => AnnouncedTarget::Object {
                object,
                handles: self.capture_trigger_source_handles(object)?,
            },
            Candidate::Stack { stack } => AnnouncedTarget::Stack {
                stack,
                handles: (self.seating().all())
                    .map(|viewer| self.stack_handle_id(viewer, stack).cloned())
                    .collect::<Result<_, _>>()?,
            },
            _ => return Err("invalid target candidate".into()),
        })
    }

    /// CR 601.2c, 608.2b: whether `picks` could have been announced for
    /// `program` with this X. It reads no legality, which may have changed
    /// since. A computed number is checked only against its fewest.
    /// `original` is the player who announced them, unknown for a spell copy;
    /// `limit` bounds the ids of stack targets.
    pub(super) fn valid_picks(
        &self,
        program: &SpellProgram,
        picks: &Picks,
        x: Option<&Quantity>,
        original: Option<PlayerId>,
        limit: StackId,
    ) -> bool {
        picks.groups().len() == program.targets.len()
            && valid_picks(self, program, picks, x, original, limit)
    }

    /// Restore validation of an entry whose targets are announced.
    pub(super) fn validate_targets(&self, entry: &StackInstance) -> Result<(), String> {
        validate_targets(self, entry)
    }
}

fn together_rule(
    txn: &RulesTxn,
    by: &Targeting<'_>,
    spec: &TargetSpec,
    slots: Vec<u32>,
    candidates: &[Candidate<Rules>],
    members: &[u32],
) -> Result<Option<JointRule>, String> {
    let Some(together) = &spec.together else {
        return Ok(None);
    };
    let object = |index: usize| match candidates[index] {
        Candidate::Object { object } if members.contains(&(index as u32)) => {
            txn.current(object).ok()
        }
        _ => None,
    };
    let stat = |object: &Object, stat| txn.total_stat([object.id], stat);
    let (by, same) = match together {
        Together::Each { .. } => return Err("targets that a search compares".into()),
        Together::Same { by, .. } => (by, true),
        Together::Different { by } => (by, false),
        Together::TotalAtLeast { .. } => return Err("targets with a least total".into()),
        // A cap is a floor on what is left of it.
        Together::TotalAtMost { stat: of, amount } => {
            let most = match (amount.as_fixed(), by.x, by.entry) {
                (Some(fixed), ..) => fixed.clone(),
                (None, XBound::Entry(Some(x)), _) => x.clone(),
                (None, _, Some(entry)) => txn.announced_x(entry)?.ok_or("total without its X")?,
                _ => return Err("total without its X".into()),
            };
            let less = |amount: Quantity| {
                let mut less = Quantity::zero();
                less.subtract(&amount);
                less
            };
            let weights = (0..candidates.len())
                .map(|index| match object(index) {
                    Some(object) => Ok(less(stat(object, *of)?)),
                    None => Ok(Quantity::zero()),
                })
                .collect::<Result<_, String>>()?;
            return Ok(Some(JointRule::WeightAtLeast {
                weights,
                min: less(most),
            }));
        }
    };
    let read = (0..)
        .zip(candidates)
        .map(|(index, candidate)| match candidate {
            Candidate::Player { player } => Ok(Keys::of([player.0.to_string()])),
            Candidate::Object { object } if members.contains(&index) => {
                object_keys(txn, *object, *by, same)
            }
            _ => Ok(Keys::default()),
        })
        .collect::<Result<_, String>>()?;
    Ok(Some(keys_rule(slots, read, same)))
}

/// What the members of one group of `objects` are compared by, for any pick
/// among them.
pub(super) fn compared_rule(
    txn: &RulesTxn,
    together: &Together,
    objects: &[ObjectId],
) -> Result<JointRule, String> {
    let (by, same) = comparison(together)?;
    let read = (objects.iter())
        .map(|object| object_keys(txn, *object, by, same))
        .collect::<Result<_, _>>()?;
    Ok(keys_rule(vec![0], read, same))
}

/// Whether all of `objects` are such a group.
pub(super) fn compare(
    txn: &RulesTxn,
    together: &Together,
    objects: &[ObjectId],
) -> Result<bool, String> {
    let all = (0..).zip(objects).map(|(index, _)| index).collect();
    Ok(compared_rule(txn, together, objects)?.holds(&[all]))
}

/// CR 608.2h: whether things that were as `facts` say were such a group.
pub(super) fn facts_compare<'a>(
    txn: &RulesTxn,
    together: &Together,
    facts: impl Iterator<Item = &'a ObjectBefore>,
) -> Result<bool, String> {
    let (by, same) = comparison(together)?;
    let read = facts
        .map(|facts| fact_keys(txn, facts, by)?.apart(by, same))
        .collect::<Result<Vec<_>, String>>()?;
    let all = (0..).zip(&read).map(|(index, _)| index).collect();
    Ok(keys_rule(vec![0], read, same).holds(&[all]))
}

fn comparison(together: &Together) -> Result<(Compared, bool), String> {
    match together {
        Together::Same { by, with: None } => Ok((*by, true)),
        Together::Different { by } => Ok((*by, false)),
        _ => Err("a group that compares nothing".into()),
    }
}

fn keys_rule(slots: Vec<u32>, read: Vec<Keys>, same: bool) -> JointRule {
    let named: BTreeSet<_> = read.iter().flat_map(|keys| &keys.named).collect();
    let keys = (read.iter())
        .map(|keys| {
            let of = |key| keys.every || keys.named.contains(key);
            let own = (0..).zip(&named).filter(|(_, key)| of(key));
            // Two of every creature type share one that nothing else names.
            let any = keys.every.then_some(named.len() as u32);
            own.map(|(at, _)| at).chain(any).collect()
        })
        .collect();
    JointRule::Keys { slots, keys, same }
}

/// What an object is compared by: the values it has, or every creature type
/// (CR 702.73a).
#[derive(Default)]
struct Keys {
    named: Vec<String>,
    every: bool,
}

impl Keys {
    fn of(named: impl IntoIterator<Item = String>) -> Self {
        Self {
            named: named.into_iter().collect(),
            every: false,
        }
    }

    /// CR 201.2b: things without a name don't have different ones.
    fn apart(mut self, by: Compared, same: bool) -> Result<Self, String> {
        if !same && by == Compared::Name && self.named.is_empty() {
            self.named.push(String::new());
        }
        Ok(self)
    }
}

/// CR 201.2a, 205.2a, 608.2h: what `object` has of the quality `by`, as it is
/// or as it last was; nothing if no one kept that.
fn object_keys(txn: &RulesTxn, object: ObjectId, by: Compared, same: bool) -> Result<Keys, String> {
    if by == Compared::Owner {
        let owner = txn.card_owner(object.card);
        return Ok(Keys::of(owner.map(|owner| owner.0.to_string())));
    }
    let live = (txn.current(object).ok()).filter(|object| object.phased_out.is_none());
    let keys = match live {
        Some(live) => {
            let names = || txn.object_names(live);
            let facts = txn.characteristics(object)?;
            quality_keys(txn, (object, live.controller, facts), names, by)?
        }
        None => match last_known::departed(txn, object) {
            Some(left) => fact_keys(txn, left, by)?,
            None => return Ok(Keys::default()),
        },
    };
    keys.apart(by, same)
}

fn fact_keys(txn: &RulesTxn, facts: &ObjectBefore, by: Compared) -> Result<Keys, String> {
    if by == Compared::Owner {
        return Ok(Keys::of([facts.owner.0.to_string()]));
    }
    let read = (
        facts.object,
        facts.controller,
        facts.characteristics.clone(),
    );
    quality_keys(txn, read, || txn.fact_names(facts), by)
}

fn quality_keys<'t>(
    txn: &'t RulesTxn,
    (object, controller, facts): (ObjectId, PlayerId, Characteristics),
    names: impl FnOnce() -> Result<Vec<&'t str>, String>,
    by: Compared,
) -> Result<Keys, String> {
    let kinds = || triggers::card_types(&facts);
    let number = |value: Quantity| Keys::of([value.to_string()]);
    Ok(match by {
        Compared::Owner | Compared::Controller => Keys::of([controller.0.to_string()]),
        Compared::Name => Keys::of(names()?.into_iter().map(str::to_owned)),
        Compared::CardType => Keys::of(kinds().map(|kind| format!("{kind:?}"))),
        Compared::PermanentType => {
            let permanent = kinds().filter(|kind| kind.is_permanent_type());
            Keys::of(permanent.map(|kind| format!("{kind:?}")))
        }
        Compared::CreatureType => {
            let mut types = triggers::CreatureTypeSet::default();
            types.add(&facts);
            Keys {
                named: types.types,
                every: types.every,
            }
        }
        Compared::Color => Keys::of(facts.colors.iter().map(|color| format!("{color:?}"))),
        Compared::LandType => return Err("targets compared by land type".into()),
        Compared::Power => number(facts.power.clone().unwrap_or_default()),
        Compared::ManaValue => number(txn.mana_value_of(object, &facts)),
    })
}

/// CR 115.3: whether picks of these two groups must differ. The picks of one
/// group always do.
pub(super) fn must_differ(program: &SpellProgram, slot: u32, other: u32) -> bool {
    slot == other
        || (program.targets.get(slot.max(other) as usize))
            .is_some_and(|spec| spec.distinct_from.contains(&slot.min(other)))
}

fn has_required_targets(
    txn: &RulesTxn,
    program: &SpellProgram,
    by: &Targeting<'_>,
) -> Result<bool, String> {
    let chosen = by.entry.map_or(0, |entry| entry.targets.groups().len());
    let left = program.targets.get(chosen..).unwrap_or_default();
    for round in left.chunk_by(same_picker) {
        if !can_be_picked(txn, program, by, round)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `round` can be given the targets it requires, by `pick` where the
/// controller doesn't choose them.
fn round_feasible(
    txn: &RulesTxn,
    program: &SpellProgram,
    by: &Targeting<'_>,
    round: &[TargetSpec],
    pick: Option<PlayerId>,
) -> Result<bool, String> {
    let mut required = vec![];
    for spec in round {
        let least = least_targets(txn, by.entry, spec)?;
        if least != 0 {
            required.push((spec, least));
        }
    }
    let related = |one: &TargetSpec, other: &TargetSpec| {
        one.slot != other.slot && must_differ(program, one.slot, other.slot)
            || one.related_player() == Some(other.slot)
    };
    let mut candidates = vec![];
    let mut slots: Vec<Slot> = vec![];
    for &(spec, least) in &required {
        // A group no other pick limits only needs enough candidates.
        let joint = spec.together.is_some() && least > 1
            || (required.iter()).any(|(other, _)| related(spec, other) || related(other, spec));
        if joint {
            let allowed = (txn.legal_targets(by, spec, pick)?.into_iter())
                .map(|target| candidate_index(&mut candidates, target))
                .collect();
            slots.push(Slot {
                role: SlotRole::Target { spec: spec.slot },
                subject: None,
                min: least,
                max: least,
                allowed,
                repeat: false,
            });
            continue;
        }
        // CR 601.2c: each player of a number for each needs a pick of theirs.
        for player in pick_players(txn, by.controller, spec)? {
            let mut missing = least;
            txn.visit_targets(by, spec, player.or(pick), &mut |_| {
                missing -= 1;
                missing != 0
            })?;
            if missing != 0 {
                return Ok(false);
            }
        }
    }
    if slots.is_empty() {
        return Ok(true);
    }
    let asked: Vec<Vec<u32>> = (program.targets.iter())
        .map(|spec| {
            let own =
                |slot: &Slot| matches!(slot.role, SlotRole::Target { spec: of } if of == spec.slot);
            (slots.iter().position(own).into_iter())
                .map(|at| at as u32)
                .collect()
        })
        .collect();
    let rules = joint_rules(txn, by, &program.targets, &slots, &asked, &candidates)?;
    let mut picks = vec![vec![]; slots.len()];
    Ok(mtg_view::pick_feasible(&slots, &rules, &mut picks, 0))
}

/// CR 115.3, 601.2c: what ties the picks of one announcement together.
/// `asked` lists the `slots` that ask for each group.
fn joint_rules(
    txn: &RulesTxn,
    by: &Targeting<'_>,
    specs: &[TargetSpec],
    slots: &[Slot],
    asked: &[Vec<u32>],
    candidates: &[Candidate<Rules>],
) -> Result<Vec<JointRule>, String> {
    let of = |group: u32| asked.get(group as usize).ok_or("unasked target group");
    // CR 115.3: "other" refers to the already-announced group.
    let mut rules = vec![];
    for (spec, own) in specs.iter().zip(asked) {
        for other in &spec.distinct_from {
            for (&other, &own) in (of(*other)?.iter()).flat_map(|o| own.iter().map(move |s| (o, s)))
            {
                rules.push(JointRule::Distinct {
                    slots: vec![other, own],
                });
            }
        }
    }
    for (spec, own) in specs.iter().zip(asked).filter(|(_, own)| !own.is_empty()) {
        let members: Vec<u32> = (own.iter())
            .flat_map(|slot| slots[*slot as usize].allowed.iter().copied())
            .collect();
        let mut together = own.clone();
        // The player who owns or controls the objects is picked with them.
        if let Some(player) = spec.related_player() {
            together.extend(of(player)?);
        }
        rules.extend(txn.together_rule(by, spec, together, candidates, &members)?);
    }
    Ok(rules)
}

/// CR 601.2c, 107.3: the fewest targets `spec` may be given. A proposal may
/// announce X as zero and pay no optional cost; an entry that has announced
/// them needs that many.
fn least_targets(
    txn: &RulesTxn,
    entry: Option<&StackInstance>,
    spec: &TargetSpec,
) -> Result<u32, String> {
    if let Some(printed) = spec.number.min.as_fixed() {
        return printed
            .to_u32()
            .ok_or_else(|| "printed target count".into());
    }
    let x = match entry {
        Some(entry) if spec.number.min.is_announced_x() => txn.announced_x(entry)?,
        Some(entry) => return computed_count(txn, entry, &spec.number.min),
        None => None,
    };
    let (least, _) = (spec.number)
        .form_bounds(Some(&x.unwrap_or_default()))
        .ok_or("target count without its X")?;
    Ok(least)
}

/// CR 601.2b-c, 107.1b: a count read from what the entry has announced so far.
fn computed_count(
    txn: &RulesTxn,
    entry: &StackInstance,
    count: &mtg_contracts::kir::Amount,
) -> Result<u32, String> {
    let count = txn.announcement_amount(entry, count)?;
    let most = if count.is_negative() { 0 } else { u32::MAX };
    Ok(count.to_u32().unwrap_or(most))
}

fn target_bounds(
    txn: &RulesTxn,
    entry: &StackInstance,
    spec: &TargetSpec,
    eligible: u32,
) -> Result<(u32, u32), String> {
    let number = &spec.number;
    let least = computed_count(txn, entry, &number.min)?;
    Ok(match &number.max {
        None => (least, eligible),
        Some(max) if max.as_fixed().is_some() || *max == number.min => {
            (least, computed_count(txn, entry, max)?)
        }
        Some(max) => (least, computed_count(txn, entry, max)?.min(eligible)),
    })
}

/// CR 601.2c: whom each pick of the group is for: the live players of a group
/// with a number for each, in turn order from `controller`, else nobody.
fn pick_players(
    txn: &RulesTxn,
    controller: PlayerId,
    spec: &TargetSpec,
) -> Result<Vec<Option<PlayerId>>, String> {
    let Some(players) = &spec.number.each else {
        return Ok(vec![None]);
    };
    let mut ranked = vec![];
    for player in txn.live_players() {
        let rank = described::per_player_rank(txn.seating(), controller, players, player)?;
        ranked.extend(rank.map(|rank| (rank, player)));
    }
    ranked.sort();
    Ok(ranked.into_iter().map(|(_, player)| Some(player)).collect())
}

fn target_decision(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let entry = txn.top()?;
    let program = txn.program()?;
    let by = Targeting::entry(txn, entry);
    let round = next_round(program, &entry.targets);
    let reason = || Reason::Targets {
        specs: program.targets.clone(),
    };
    let picker = match asked(txn, entry, program, &by, round)? {
        Asked::Chance => return Ok(None),
        Asked::Player(player) => player,
        Asked::OneOf(players) => {
            let slot = Slot {
                role: SlotRole::Picker {
                    spec: round[0].slot,
                },
                subject: None,
                min: 1,
                max: 1,
                allowed: (0..players.len() as u32).collect(),
                repeat: false,
            };
            let players = players.into_iter();
            return Ok(Some(txn.decision(
                entry.controller,
                reason(),
                (players.map(|player| Candidate::Player { player })).collect(),
                Shape::Pick {
                    slots: vec![slot],
                    rules: vec![],
                },
            )));
        }
    };
    let by_another = round[0].picker.is_another().then_some(picker);
    let mut candidates = vec![];
    let mut slots: Vec<Slot> = vec![];
    // The question's slots of each group.
    let mut asked: Vec<Vec<u32>> = vec![vec![]; program.targets.len()];
    for spec in round {
        // CR 601.2c: a group with a number for each player asks each live
        // one of them, in turn order from the controller.
        let subjects = pick_players(txn, entry.controller, spec)?;
        let mut own = vec![];
        for player in subjects {
            let subject =
                player.map(|player| candidate_index(&mut candidates, Candidate::Player { player }));
            let allowed: Vec<u32> = (txn
                .legal_targets(&by, spec, player.or(by_another))?
                .into_iter())
            .map(|target| candidate_index(&mut candidates, target))
            .collect();
            let eligible = u32::try_from(allowed.len()).map_err(|_| "target choice limit")?;
            let (min, max) = txn.target_bounds(entry, spec, eligible)?;
            own.push(slots.len() as u32);
            slots.push(Slot {
                role: SlotRole::Target { spec: spec.slot },
                subject,
                min,
                max: if player.is_some() {
                    max.min(eligible)
                } else {
                    max
                },
                allowed,
                repeat: false,
            });
        }
        asked[spec.slot as usize] = own;
    }
    let rules = joint_rules(txn, &by, &program.targets, &slots, &asked, &candidates)?;
    Ok(Some(txn.decision(
        picker,
        reason(),
        candidates,
        Shape::Pick { slots, rules },
    )))
}

fn store_targets(txn: &mut RulesTxn, id: StackId) -> Result<bool, String> {
    let round = next_round(txn.program()?, &txn.top()?.targets);
    let first = round.first().ok_or("no target left to choose")?;
    let (start, count) = (first.slot, round.len());
    let (another, chance) = (first.picker.is_another(), first.picker == Picker::Chance);
    let Some(input) = txn.rules_mut().pending.take() else {
        if !chance {
            return Err("missing target input".into());
        }
        let drawn = draw(txn, start)?;
        let target = txn.capture_target(&drawn)?;
        return save_picks(
            txn,
            id,
            vec![vec![Pick {
                target,
                player: None,
                share: None,
            }]],
        );
    };
    txn.validate_pending(&input)?;
    let (Answer::Pick { picks: answered }, Shape::Pick { slots, .. }) =
        (&input.answer, &input.decision.shape)
    else {
        return Err("expected target picks".into());
    };
    let mut picks = vec![vec![]; count];
    for (slot, chosen) in slots.iter().zip(answered) {
        let spec = match slot.role {
            SlotRole::Target { spec } => spec,
            SlotRole::Picker { .. } => {
                let named = input.decision.picked_player(&input.answer);
                let entry = (txn.rules_mut().stack.last_mut())
                    .filter(|entry| entry.id == id && named.is_some())
                    .ok_or("missing player who chooses targets")?;
                entry.declaration.named = named;
                return Ok(false);
            }
            SlotRole::Choice => return Err("a target question asks only for targets".into()),
        };
        let player = match slot.subject {
            None => another.then_some(input.decision.player),
            Some(subject) => match input.decision.candidate(subject)? {
                Candidate::Player { player } => Some(*player),
                _ => return Err("target pick subject is not a player".into()),
            },
        };
        for &index in chosen {
            let target = txn.capture_target(input.decision.candidate(index)?)?;
            let group = (spec.checked_sub(start))
                .and_then(|at| picks.get_mut(at as usize))
                .ok_or("missing target group")?;
            group.push(Pick {
                target,
                player,
                share: None,
            });
        }
    }
    save_picks(txn, id, picks)
}

/// CR 115.6: records that every group of the top entry was announced empty.
pub(super) fn store_no_targets(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    let picks = vec![vec![]; txn.program()?.targets.len()];
    save_picks(txn, id, picks).map(|_| ())
}

/// Whether every group is chosen, with these `picks` of the next ones.
fn save_picks(txn: &mut RulesTxn, id: StackId, picks: Vec<Vec<Pick>>) -> Result<bool, String> {
    let entry = (txn.rules_mut().stack.last_mut())
        .filter(|entry| entry.id == id)
        .ok_or("missing targeting invocation")?;
    entry.targets.0.extend(picks);
    entry.declaration.named = None;
    txn.targets_announced(txn.top()?)
}

fn valid_picks(
    txn: &RulesTxn,
    program: &SpellProgram,
    picks: &Picks,
    x: Option<&Quantity>,
    original: Option<PlayerId>,
    limit: StackId,
) -> bool {
    let groups = picks.groups();
    let known = |spec: &TargetSpec, target: &AnnouncedTarget| {
        let admits = admits(spec);
        match target {
            AnnouncedTarget::Player { player } => admits.players && txn.seating().has(*player),
            AnnouncedTarget::Object { object, handles } => {
                (admits.permanents || admits.cards)
                    && txn.handles_fit(handles, 1)
                    && txn.state.rules.cards.contains_key(&object.card)
            }
            AnnouncedTarget::Stack { stack, handles } => {
                admits.stack && txn.handles_fit(handles, 1) && *stack < limit
            }
        }
    };
    let each = program.targets.iter().zip(groups).all(|(spec, group)| {
        let Some((least, most)) = spec.number.form_bounds(x) else {
            return false;
        };
        let counted = match &spec.number.each {
            None => {
                valid_picker(txn, spec, group, original)
                    && group.len() >= least as usize
                    && most.is_none_or(|most| group.len() <= most as usize)
            }
            Some(players) => valid_pick_players(txn.seating(), players, group, original),
        };
        counted && group.iter().all(|pick| known(spec, &pick.target))
    });
    let placed: Vec<_> = picks.placed().collect();
    each && placed.iter().enumerate().all(|(index, (slot, pick))| {
        placed[..index].iter().all(|(other, prior)| {
            !must_differ(program, *slot, *other)
                || pick.target.candidate() != prior.target.candidate()
        })
    })
}

/// CR 601.2c, 707.10: one seat picked all of a group another player than its
/// controller picks. A spell's copy may have that player as its controller.
fn valid_picker(
    txn: &RulesTxn,
    spec: &TargetSpec,
    group: &[Pick],
    original: Option<PlayerId>,
) -> bool {
    let first = group.first().and_then(|pick| pick.player);
    group.iter().all(|pick| pick.player == first)
        && match first {
            None => group.is_empty() || !spec.picker.is_another(),
            Some(player) => {
                spec.picker.is_another()
                    && txn.seating().has(player)
                    && (spec.picker != Picker::Opponent || original != Some(player))
            }
        }
}

/// CR 601.2c, 800.4a: one distinct seat for each pick, in turn order from the
/// player who announced them, even after a departure. An ability's copy keeps
/// that player. A spell's copy may have another controller (CR 707.10), so
/// there only the seats themselves can be checked.
fn valid_pick_players(
    seating: Seating,
    players: &PlayerExpr,
    group: &[Pick],
    original: Option<PlayerId>,
) -> bool {
    let mut last = None;
    let mut seen = BTreeSet::new();
    group.iter().all(|pick| {
        let Some(player) = pick.player.filter(|player| seating.has(*player)) else {
            return false;
        };
        let ordered = original.is_none_or(|controller| {
            let Ok(Some(rank)) = described::per_player_rank(seating, controller, players, player)
            else {
                return false;
            };
            last.replace(rank).is_none_or(|previous| previous < rank)
        });
        seen.insert(player) && ordered
    })
}

/// Whether `entry` is being given its targets, or the game stopped then.
fn choosing_targets(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    Ok(entry.payment.lock.is_none()
        && entry.payment.paid.is_none()
        && txn.top()?.id == entry.id
        && matches!(
            frame,
            Frame::Targets { .. }
                | Frame::TriggerTargets { .. }
                | Frame::Finished { .. }
                | Frame::Fault { .. }
        ))
}

fn validate_targets(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let program = txn.program_for(entry)?;
    // A trigger's X is its entering object's history read (CR 107.3m); a
    // missing record is an invariant breach, not "no X".
    let x = if program.targets.iter().any(|spec| spec.number.is_x()) {
        txn.announced_x(entry)?
    } else {
        None
    };
    let original = (!txn.is_spell_copy(entry)).then_some(entry.copy_of.unwrap_or(entry.controller));
    // CR 115.7: a changed target may be newer than the entry.
    let limit = match entry.target_update {
        Some(_) => StackId(txn.state.rules.next_stack_id),
        None => entry.id,
    };
    // Only while they are being chosen are some groups missing, and then the
    // next ones have another picker.
    let groups = entry.targets.groups().len();
    let whole = groups == program.targets.len()
        || groups > 0
            && choosing_targets(txn, entry)?
            && (program.targets.get(groups - 1..=groups))
                .is_some_and(|two| !same_picker(&two[0], &two[1]));
    if !whole || !valid_picks(txn, program, &entry.targets, x.as_ref(), original, limit) {
        return Err("snapshot announced target invariant".into());
    }
    for (spec, group) in program.targets.iter().zip(entry.targets.groups()) {
        // It reads only the entry's payments, so it never changes once they
        // are announced.
        if spec.number.each.is_none()
            && spec.number.min.as_fixed().is_none()
            && least_targets(txn, Some(entry), spec)? as usize != group.len()
        {
            return Err("snapshot computed target count invariant".into());
        }
    }
    for pick in entry.targets.iter() {
        let current = match &pick.target {
            AnnouncedTarget::Player { .. } => true,
            // CR 400.7: a target may have left its zone; its handles then
            // name an object that is no longer there.
            AnnouncedTarget::Object { object, handles } => (0..).zip(handles).all(|(v, handle)| {
                (txn.object_handle_id(PlayerId(v), *object)).map_or(true, |live| live == handle)
            }),
            AnnouncedTarget::Stack { stack, handles } => {
                *stack != entry.id
                    && (0..).zip(handles).all(|(v, handle)| {
                        (txn.stack_handle_id(PlayerId(v), *stack))
                            .map_or(true, |live| live == handle)
                    })
            }
        };
        if !current {
            return Err("snapshot target handle invariant".into());
        }
    }
    Ok(())
}
