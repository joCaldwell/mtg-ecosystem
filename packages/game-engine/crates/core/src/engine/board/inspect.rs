//! Why a board can't start a game: first each fact by itself, then, once
//! none is refused, what the built state's first check would change.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::BoardRefusalCode as Code;
use super::BoardSubject as At;
use super::*;
use crate::engine::casting::designates;
use mtg_contracts::RememberedFact;
use mtg_contracts::kir::{MarkChange, Past, Rule, SetExpr, StaticEffect, Verb};
use std::borrow::Cow;

/// Turn numbers stay exact in every client's number type.
const TURN_LIMIT: u64 = 1 << 48;

pub(super) type Lookup<'a> = dyn Fn(&str) -> Result<&'a Definition, CardGapIssue> + 'a;

#[derive(Default)]
struct Refusals(Vec<BoardRefusal>);

impl Refusals {
    fn add(&mut self, at: &At, code: Code) {
        let refusal = BoardRefusal {
            at: at.clone(),
            code,
        };
        if !self.0.contains(&refusal) {
            self.0.push(refusal);
        }
    }

    fn unless(&mut self, allowed: bool, at: &At, code: Code) {
        if !allowed {
            self.add(at, code);
        }
    }

    fn unexplained(&mut self, at: &At, facts: &[UnexplainedFact]) {
        for &fact in facts {
            self.add(at, Code::Unexplained { fact });
        }
    }

    fn counters(&mut self, at: &At, counters: &[(String, Quantity)]) {
        self.unless(distinct(counters.iter().map(|c| &c.0)), at, Code::BadValue);
        for (name, amount) in counters {
            self.unless(!amount.is_negative(), at, Code::BadValue);
            if counter_kind(name).is_none() {
                self.add(at, Code::CounterUnknown { name: name.clone() });
            }
        }
    }

    /// The card's definition, or why it has none that executes.
    fn definition<'a>(&mut self, at: &At, id: &str, lookup: &Lookup<'a>) -> Option<&'a Definition> {
        let found = lookup(id).and_then(|definition| match copy_capacity_gap(definition) {
            Some(issue) => Err(issue),
            None => Ok(definition),
        });
        found
            .map_err(|issue| self.add(at, Code::CardNotSupported { issue }))
            .ok()
    }
}

fn distinct<T: Ord>(mut values: impl Iterator<Item = T>) -> bool {
    let mut seen = BTreeSet::new();
    values.all(|value| seen.insert(value))
}

/// Every fact refused by itself, whatever the rest of the board holds.
pub(super) fn single_facts(
    board: &BoardStart,
    lookup: &Lookup<'_>,
    names: &Nameable<'_>,
) -> Vec<BoardRefusal> {
    let mut out = Refusals::default();
    let playing = |seat: PlayerId| board.player(seat).is_some();
    out.unless(
        board.step.phase() == Phase::PrecombatMain || board.step.phase() == Phase::PostcombatMain,
        &At::Board,
        Code::NotMainPhase,
    );
    out.unless(
        (1..TURN_LIMIT).contains(&board.turn) && (1..=board.turn).contains(&board.round),
        &At::Board,
        Code::OutOfTurnRange,
    );
    out.unless(playing(board.active), &At::Board, Code::BadReference);
    // CR 723.3c: a prepared permanent's copy takes a token's place too.
    let slots = board.battlefield.iter().map(|p| {
        let tokens = p.parts().filter(|part| part.kind.card().is_none());
        tokens.count() + usize::from(p.marks.has(MarkName::Prepared))
    });
    out.unless(
        slots.sum::<usize>() <= capacities::BOARD_TOKENS,
        &At::Board,
        Code::TooManyTokens,
    );
    out.unexplained(&At::Board, &board.unexplained);
    let mut unique = BTreeSet::new();
    for (seat, player) in board.players() {
        out.unless(
            marks_valid(&player.marks, true)
                && player
                    .marks
                    .iter()
                    .filter(|m| m.name.share() == mtg_contracts::marks::MarkShare::One)
                    .all(|m| unique.insert(m.name)),
            &At::Player(seat),
            Code::BadValue,
        );
    }

    let mut handles = BTreeSet::new();
    let parts = board.battlefield.iter().flat_map(BoardPermanent::parts);
    let permanents = parts.map(|part| part.handle);
    let listed = board
        .players()
        .flat_map(|(seat, player)| player.lists(seat))
        .flat_map(|(_, cards)| cards.iter().map(|card| &card.handle));
    for handle in permanents.chain(listed) {
        let at = At::Card(handle.clone());
        out.unless(handles.insert(handle), &at, Code::BadValue);
    }
    for (seat, player) in board.players() {
        player_facts(&mut out, board, seat, player, lookup);
    }
    for permanent in &board.battlefield {
        permanent_facts(&mut out, board, permanent, lookup, names);
    }
    out.0
}

fn player_facts(
    out: &mut Refusals,
    board: &BoardStart,
    seat: PlayerId,
    player: &BoardPlayer,
    lookup: &Lookup<'_>,
) {
    let at = &At::Player(seat);
    let amounts = player.counters.values().chain(player.mana.values());
    out.unless(
        player.dungeon.is_none_or(|d| d.current().is_some())
            && player.completed.values().all(|&count| count > 0)
            && player.starting_life > Quantity::zero()
            && !(amounts.chain([&player.ring_temptations])).any(Quantity::is_negative),
        at,
        Code::BadValue,
    );
    let owned: BTreeSet<_> = board
        .owned_cards()
        .filter(|(owner, ..)| *owner == seat)
        .map(|(_, handle, _)| handle)
        .collect();
    out.unless(
        owned.len() <= capacities::OWNED_LIMIT,
        at,
        Code::TooManyCards,
    );
    out.unexplained(at, &player.unexplained);

    out.unless(
        player.commanders.len() <= 2 && distinct(player.commanders.iter().map(|c| &c.card)),
        at,
        Code::BadValue,
    );
    for commander in &player.commanders {
        let at = &At::Card(commander.card.clone());
        out.unless(
            owned.contains(&commander.card)
                && commander.damage.keys().all(|p| board.player(*p).is_some()),
            at,
            Code::BadReference,
        );
        let mut amounts = commander.damage.values().chain([&commander.casts]);
        out.unless(!amounts.any(Quantity::is_negative), at, Code::BadValue);
    }

    for (zone, cards) in player.lists(seat) {
        for card in cards {
            let at = &At::Card(card.handle.clone());
            let definition = out.definition(at, &card.oracle_id, lookup);
            out.unexplained(at, &card.unexplained);
            out.counters(at, &card.counters);
            // CR 122.1: only a permanent has loyalty.
            out.unless(
                !card.counters.iter().any(|(name, _)| name == "loyalty"),
                at,
                Code::StatusNotAllowed,
            );
            match zone {
                Zone::Exile => {
                    let adventurer = |d: &Definition| {
                        d.layout == FaceLayout::Inset(mtg_contracts::Inset::Adventure)
                    };
                    match card.exiled {
                        Some(BoardExile::FaceUp) => {}
                        Some(BoardExile::FaceDown) => out.add(at, Code::ExileStatusUnknown),
                        Some(BoardExile::OnAdventure { by }) => {
                            out.unless(
                                definition.is_none_or(adventurer),
                                at,
                                Code::StatusNotAllowed,
                            );
                            let known = by.is_none_or(|by| board.player(by).is_some());
                            out.unless(known, at, Code::BadValue);
                        }
                        Some(
                            status @ (BoardExile::Foretold { .. }
                            | BoardExile::Plotted { .. }
                            | BoardExile::Warped { .. }),
                        ) => {
                            let designation = match status {
                                BoardExile::Foretold { .. } => ExileDesignation::Foretold,
                                BoardExile::Plotted { .. } => ExileDesignation::Plotted,
                                _ => ExileDesignation::Warped,
                            };
                            out.unless(
                                definition.is_none_or(|card| designates(card, designation)),
                                at,
                                Code::StatusNotAllowed,
                            )
                        }
                        None => out.unless(
                            !definition.is_some_and(adventurer),
                            at,
                            Code::ExileStatusUnknown,
                        ),
                    }
                }
                _ => out.unless(
                    card.exiled.is_none() && card.counters.is_empty(),
                    at,
                    Code::StatusNotAllowed,
                ),
            }
            // CR 903.6: only commanders are in the command zone.
            out.unless(
                !matches!(zone, Zone::Command { .. })
                    || player.commanders.iter().any(|c| c.card == card.handle),
                at,
                Code::ZoneNotAllowed,
            );
        }
    }
}

fn permanent_facts(
    out: &mut Refusals,
    board: &BoardStart,
    permanent: &BoardPermanent,
    lookup: &Lookup<'_>,
    names: &Nameable<'_>,
) {
    let at = &At::Card(permanent.handle.clone());
    let host_exists = match &permanent.attached_to {
        None => true,
        Some(BoardHost::Player(player)) => board.player(*player).is_some(),
        Some(BoardHost::Permanent(host)) => {
            *host != permanent.handle && board.battlefield.iter().any(|p| p.handle == *host)
        }
    };
    let mut players = [permanent.owner, permanent.controller]
        .into_iter()
        .chain(permanent.marks.iter().filter_map(|mark| mark.by));
    out.unless(
        host_exists && players.all(|p| board.player(p).is_some()),
        at,
        Code::BadReference,
    );
    out.unless(
        !permanent.damage.is_negative()
            && marks_valid(&permanent.marks, false)
            && distinct(permanent.unknown_marks.iter())
            && !(permanent.unknown_marks.iter()).any(|name| permanent.marks.has(*name)),
        at,
        Code::BadValue,
    );
    out.counters(at, &permanent.counters);
    out.unexplained(at, &permanent.unexplained);
    // CR 701.54a: a tempted player chooses one bearer.
    if permanent.marks.has(MarkName::RingBearer) {
        let controller = permanent.controller;
        let mut bearers = (board.battlefield.iter()).filter(|other| {
            other.marks.has(MarkName::RingBearer) && other.controller == controller
        });
        let tempted = board
            .player(controller)
            .is_none_or(|player| player.ring_temptations != Quantity::zero());
        let first = bearers.next().is_some_and(|p| p.handle == permanent.handle);
        out.unless(tempted && first, at, Code::BadValue);
    }
    // CR 702.26g: a permanent attached, through others, to itself has no
    // host to phase in with.
    let host_of = |of: &BoardPermanent| match &of.attached_to {
        Some(BoardHost::Permanent(host)) => board.battlefield.iter().find(|p| p.handle == *host),
        _ => None,
    };
    let own_host = || {
        std::iter::successors(host_of(permanent), |host| host_of(host))
            .take(board.battlefield.len())
            .any(|host| host.handle == permanent.handle)
    };
    out.unless(
        !(permanent.phased_out && own_host()),
        at,
        Code::StatusNotAllowed,
    );
    let parts: Vec<_> = permanent.parts().collect();
    let first = first_part(&parts, lookup);
    let cards: Vec<_> = (parts.iter().enumerate())
        .map(|(place, part)| {
            let at = &At::Card(part.handle.clone());
            out.unless(
                part.owner == permanent.owner && (place == first || part.mutates(lookup)),
                at,
                Code::CannotMerge,
            );
            out.unless(
                part.face_down != Some(BoardFaceDown::Unknown),
                at,
                Code::FaceDownKindUnknown,
            );
            // CR 731.2a: no loader merges values a card copies.
            if part.kind.copying().is_some() && parts.len() > 1 {
                out.add(at, Code::CopyNotLoaded);
                return None;
            }
            part_definition(out, at, part, lookup)
        })
        .collect();
    let shown: Vec<_> = (parts.iter().zip(&cards))
        .filter_map(|(part, card)| Some(part_facts(out, part, card.as_deref()?)))
        .collect();
    // What the permanent may have is judged by all of its cards.
    if shown.len() == parts.len() {
        status_facts(out, at, permanent, &shown, &shown[first], names);
        exiled_facts(out, at, board, permanent, &shown, lookup);
    }
}

/// The definition of a card or token a permanent is, or of what a card is a
/// copy of, unless either is refused.
fn part_definition<'a>(
    out: &mut Refusals,
    at: &At,
    part: &Part<'_>,
    lookup: &Lookup<'a>,
) -> Option<Cow<'a, Definition>> {
    let own = (part.kind.card()).map(|id| out.definition(at, id, lookup));
    let values = match part.kind.values() {
        None => return own?.map(Cow::Borrowed),
        Some(BoardTokenIs::CopyOf(id)) => out.definition(at, id, lookup).map(Cow::Borrowed),
        Some(BoardTokenIs::Described(token)) => tokens::find(token, lookup)
            .map(|found| Cow::Owned(found.recipe.definition(String::new())))
            .map_err(|code| out.add(at, code))
            .ok(),
    };
    if let Some(card) = own
        && entry_copy(card?).is_none()
    {
        out.add(at, Code::CopyNotLoaded);
        return None;
    }
    values
}

/// CR 701.27: the faces whose past can still matter to a permanent of
/// `card` showing `shown`; it keeps what its other face did to it.
pub(super) fn lasting_faces<'a>(
    card: &'a Definition,
    shown: &'a Definition,
    face_down: bool,
) -> Vec<&'a Definition> {
    if face_down || !card.transforms() {
        return vec![shown];
    }
    std::iter::once(card)
        .chain(card.back_face.as_deref())
        .collect()
}

/// CR 614.12a: the face a permanent of `card` showing `shown` entered with,
/// which asks for its choices. A face-down one has no text.
pub(super) fn entered_face<'a>(
    card: &'a Definition,
    shown: &'a Definition,
    back_up: bool,
    face_down: bool,
) -> &'a Definition {
    match face_down || back_up && enters_back_up(card) {
        true => shown,
        false => card,
    }
}

/// What one card or token of a permanent shows, and what its text keeps.
pub(super) struct Shown<'a> {
    pub(super) face: &'a Definition,
    pub(super) entered: &'a Definition,
    pub(super) lasting: Vec<&'a Definition>,
}

impl<'a> Shown<'a> {
    /// `card` showing `face`: `copying`, if it is a card that is a copy, with
    /// its back face up, or face down.
    pub(super) fn of(
        card: &'a Definition,
        face: &'a Definition,
        copying: bool,
        back: bool,
        down: bool,
    ) -> Self {
        // CR 707.8: a card that is a copy has only the face it copied.
        let (entered, lasting) = match copying {
            true => (face, vec![face]),
            false => (
                entered_face(card, face, back, down),
                lasting_faces(card, face, down),
            ),
        };
        Self {
            face,
            entered,
            lasting,
        }
    }

    fn subtype(&self, name: &str) -> bool {
        self.face.characteristics.has_subtype(name)
    }

    fn does(&self, wanted: &dyn Fn(&Verb) -> bool) -> bool {
        self.lasting.iter().any(|face| face_does(face, wanted))
    }

    fn gives(&self, name: MarkName) -> bool {
        self.does(&|verb| matches!(verb, Verb::Mark { name: given, .. } if *given == name))
    }

    /// Whether what this card shows can have given the permanent `mark`.
    pub(super) fn allows(&self, mark: &Mark) -> bool {
        match mark.name {
            MarkName::Level => self.subtype("Class") && self.does(&|verb| {
                matches!(verb, Verb::Mark { name: MarkName::Level, change: MarkChange::Set(to), .. }
                            if Some(u32::from(*to)) == mark.number)
            }),
            MarkName::Unlocked => self.face.room.is_some(),
            MarkName::Prepared => {
                self.face.layout == FaceLayout::Inset(mtg_contracts::Inset::Preparation)
            }
            MarkName::Monstrous => self.gives(MarkName::Monstrous),
            // Another card's text gives these.
            MarkName::Goaded
            | MarkName::Exerted
            | MarkName::RingBearer
            | MarkName::Renowned
            | MarkName::Suspected
            | MarkName::Saddled => true,
            MarkName::Solved => self.subtype("Case"),
            MarkName::CitysBlessing
            | MarkName::EnduringStory
            | MarkName::Monarch
            | MarkName::Initiative
            | MarkName::Speed => false,
        }
    }
}

/// Whether what one of a permanent's cards shows allows `mark`. What
/// another's text gave it stays when a card merges over that one (CR 702.140e,
/// 723.3c).
pub(super) fn allowed(shown: &[Shown<'_>], mark: &Mark) -> bool {
    shown.iter().any(|card| card.allows(mark))
}

/// Whether one holder could have exactly these, in any order.
fn marks_valid(marks: &Marks, of_player: bool) -> bool {
    let sorted: Marks = marks.iter().copied().collect();
    sorted.len() == marks.len() && sorted.valid(of_player, |_| true)
}

pub(super) fn face_does(face: &Definition, wanted: &dyn Fn(&Verb) -> bool) -> bool {
    let programs = face.face_programs().into_iter();
    programs
        .flat_map(|program| &program.instructions)
        .map(|Instruction::Kernel { node, .. }| node)
        .chain(face.replacement_bodies())
        .any(|node| node.any_verb(&mut |verb| wanted(verb)))
}

/// How the text of all a permanent's cards remembers the cards it exiled.
#[derive(Default)]
pub(super) struct ExileMemory {
    until_it_leaves: bool,
    linked_ability: bool,
    copies: bool,
    face_down: bool,
}

impl ExileMemory {
    /// Adds what one of its [`lasting_faces`] does.
    pub(super) fn read(&mut self, face: &Definition) {
        let facts = face.remembered_facts();
        self.until_it_leaves |= facts.contains(&RememberedFact::ExiledUntilItLeaves);
        self.linked_ability |= facts.contains(&RememberedFact::LinkedExile);
        self.copies |= face_does(face, &|verb| {
            matches!(
                verb,
                Verb::CopyCard {
                    what: SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    },
                    ..
                }
            )
        });
        self.face_down |= face.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                StaticEffect::Rule {
                    rule: Rule::LinkedExileLook,
                    ..
                }
            )
        });
    }

    fn any(&self) -> bool {
        self.until_it_leaves || self.linked_ability
    }

    /// Whether an effect that lasts until it leaves exiled its cards (CR
    /// 610.3), not a linked ability's own exile (CR 607.2a). `None`: neither, or both, and a
    /// board can't tell which card is whose.
    pub(super) fn kind(&self) -> Option<bool> {
        (self.until_it_leaves != self.linked_ability).then_some(self.until_it_leaves)
    }

    /// Whether the permanent could name `card`, in exile with `status`. A card
    /// there needn't look like what was exiled, so what the ability can exile
    /// says nothing.
    pub(super) fn names(&self, status: Option<BoardExile>, card: Option<&Definition>) -> bool {
        // CR 304.4, 307.4: the copy of any other card would be a permanent.
        let castable_copy = card.is_some_and(|card| {
            matches!(
                card.characteristics.kind,
                CardKind::Instant | CardKind::Sorcery
            )
        });
        matches!(status, None | Some(BoardExile::FaceUp))
            && !self.face_down
            && (!self.copies || castable_copy)
    }
}

/// The [`ExileMemory`] of a permanent nothing refused.
pub(super) fn exile_memory(permanent: &BoardPermanent, lookup: &Lookup<'_>) -> ExileMemory {
    let mut memory = ExileMemory::default();
    let out = &mut Refusals::default();
    for part in permanent.parts() {
        if let Some(card) = part_definition(out, &At::Board, &part, lookup) {
            for face in part_facts(out, &part, &card).lasting {
                memory.read(face);
            }
        }
    }
    memory
}

/// CR 607.2a, 607.3, 610.3: the cards `permanent` exiled, by the text of all
/// its cards.
fn exiled_facts(
    out: &mut Refusals,
    at: &At,
    board: &BoardStart,
    permanent: &BoardPermanent,
    shown: &[Shown<'_>],
    lookup: &Lookup<'_>,
) {
    let faces = || shown.iter().flat_map(|card| &card.lasting);
    let mut memory = ExileMemory::default();
    faces().for_each(|face| memory.read(face));
    let links = permanent.links.as_deref().unwrap_or_default();
    for link in links.iter().filter(|l| l.kind == BoardLinkKind::Paired) {
        out.unless(
            link.other != permanent.handle
                && board.battlefield.iter().any(|p| p.handle == link.other),
            at,
            Code::BadValue,
        );
        for endpoint in [&permanent.handle, &link.other] {
            let count = board
                .battlefield
                .iter()
                .map(|p| {
                    p.links
                        .iter()
                        .flatten()
                        .filter(|l| {
                            l.kind == BoardLinkKind::Paired
                                && (&p.handle == endpoint || &l.other == endpoint)
                        })
                        .count()
                })
                .sum::<usize>();
            out.unless(count == 1, at, Code::BadValue);
        }
    }
    let named_once = |card: &BoardHandle| {
        let lists = board.battlefield.iter().filter_map(|p| p.links.as_ref());
        lists.flatten().filter(|named| &named.other == card).count() == 1
    };
    for link in links.iter().filter(|l| l.kind == BoardLinkKind::Encoded) {
        let proved=board.players().flat_map(|(_,p)|&p.exile).any(|card|{
            card.handle==link.other && matches!(card.exiled,None|Some(BoardExile::FaceUp)) &&
            lookup(&card.oracle_id).is_ok_and(|d|d.spell.as_ref().is_some_and(|p|
                matches!(p.instructions.last(),Some(mtg_contracts::Instruction::Kernel{node,..}) if *node==mtg_contracts::kir::Node::encode_choice())))
        });
        out.unless(proved && named_once(&link.other), at, Code::BadValue);
    }
    if !memory.any() {
        return out.unless(
            permanent.links.is_none()
                || (!links.is_empty() && links.iter().all(|l| l.kind != BoardLinkKind::Exiled)),
            at,
            Code::BadValue,
        );
    }
    let exiled = board.players().flat_map(|(_, player)| &player.exile);
    let could_name: Vec<_> = exiled
        .filter(|card| memory.names(card.exiled, lookup(&card.oracle_id).ok()))
        .map(|card| card.handle.clone())
        .collect();
    let answered = (permanent.links.as_ref()).is_some_and(|cards| {
        cards
            .iter()
            .filter(|l| l.kind == BoardLinkKind::Exiled)
            .all(|l| could_name.contains(&l.other) && named_once(&l.other))
    });
    let refused_anyway = faces()
        .flat_map(|face| face.remembered_facts())
        .any(|fact| {
            !matches!(
                fact,
                RememberedFact::ExiledUntilItLeaves
                    | RememberedFact::LinkedExile
                    | RememberedFact::Effect
            )
        });
    let one_kind = memory.kind().is_some();
    let ask = (one_kind && !refused_anyway).then_some(could_name);
    out.unless(one_kind && answered, at, Code::RemembersExiledCard { ask });
}

/// The facts of one card or token of a permanent, by which `card` it is.
fn part_facts<'a>(out: &mut Refusals, part: &Part<'_>, card: &'a Definition) -> Shown<'a> {
    let at = &At::Card(part.handle.clone());
    let back = card.back_face.as_deref().filter(|_| {
        part.back_face && part.face_down.is_none() && (enters_back_up(card) || card.transforms())
    });
    let printed_down = card.face_down.as_ref().map(|down| down.kind);
    let down_allowed = match part.face_down {
        None | Some(BoardFaceDown::Unknown) => true,
        // CR 111.6, 708.2a: only an effect turns a token or a copy face
        // down, and no loader takes that yet.
        Some(_) if part.kind.values().is_some() => false,
        // CR 701.40a, 701.58a: any card can be manifested or cloaked.
        Some(BoardFaceDown::Manifest | BoardFaceDown::Cloak) => true,
        Some(BoardFaceDown::Morph) => matches!(
            printed_down,
            Some(FaceDownKind::Morph | FaceDownKind::Megamorph)
        ),
        Some(BoardFaceDown::Disguise) => printed_down == Some(FaceDownKind::Disguise),
    };
    out.unless(
        down_allowed && back.is_some() == part.back_face,
        at,
        Code::StatusNotAllowed,
    );
    // CR 708.2: a face-down permanent has none of its card's text, and
    // turning up is no entry, so its card remembers nothing.
    let down = part.face_down.is_some();
    let face = match down {
        true => crate::query::face_down_definition(),
        false => back.unwrap_or(card),
    };
    // CR 304.4, 307.4.
    out.unless(
        !matches!(
            face.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        ),
        at,
        Code::ZoneNotAllowed,
    );
    let copying = part.kind.copying().is_some();
    let shown = Shown::of(card, face, copying, back.is_some(), down);
    for fact in shown
        .lasting
        .iter()
        .flat_map(|face| face.remembered_facts())
    {
        let code = match fact {
            // By `exiled_facts` and `status_facts`, for the whole permanent.
            RememberedFact::ExiledUntilItLeaves
            | RememberedFact::LinkedExile
            | RememberedFact::Effect => continue,
            RememberedFact::PaidCost => Code::RemembersPaidCost,
            RememberedFact::X => Code::RemembersX,
        };
        out.add(at, code);
    }
    shown
}

/// The status `permanent` has, by what each of its cards shows, topmost
/// first; only the `first` one entered.
fn status_facts(
    out: &mut Refusals,
    at: &At,
    permanent: &BoardPermanent,
    shown: &[Shown<'_>],
    first: &Shown<'_>,
    names: &Nameable<'_>,
) {
    let attaches = shown[0].face.attaches();
    out.unless(
        (permanent.attached_to.is_none() || attaches)
            && permanent.marks.iter().all(|mark| allowed(shown, mark)),
        at,
        Code::StatusNotAllowed,
    );
    out.unless(
        !(permanent.unknown_marks.iter()).any(|name| allowed(shown, &Mark::flag(*name))),
        at,
        Code::StatusUnknown,
    );
    let choices = first.entered.entry_choices().count();
    if choices == 0 || permanent.nothing_chosen {
        let silent = permanent.remembered.is_empty();
        out.unless(
            silent && (choices > 0 || !permanent.nothing_chosen),
            at,
            Code::BadValue,
        );
    } else {
        let asks = kept::entry_asks(first.entered).unwrap_or_default();
        out.unless(
            kept::answers_all(first.entered, &permanent.remembered, names),
            at,
            Code::RemembersChoice { asks },
        );
    }
    let mut lasting = shown.iter().flat_map(|card| &card.lasting);
    let keeps = lasting.any(|face| face.remembered_facts().contains(&RememberedFact::Effect));
    match keeps {
        true => out.unless(permanent.no_effect_running, at, Code::RemembersEffect),
        false => out.unless(!permanent.no_effect_running, at, Code::BadValue),
    }
}

/// What is wrong with the whole board: a controller its own effects
/// contradict, else whatever the first check of state-based actions would
/// do (CR 704.3). An invalid state is an error, never a refusal.
pub(super) fn opening(prepared: &Prepared) -> Result<Vec<BoardRefusal>, String> {
    let loaded = prepared.loaded_board().ok_or("not a game from a board")?;
    let txn = RulesTxn::build(std::sync::Arc::new(prepared.clone()))?;
    // A permanent's object is named by the permanent, not by its first card.
    let handles = loaded.cards.iter().chain(&loaded.firsts);
    let handles: BTreeMap<_, _> = handles.map(|(handle, card)| (*card, handle)).collect();
    let handle = |object: ObjectId| match handles.get(&object.card) {
        Some(handle) => Ok((*handle).clone()),
        None => Err("a board refusal names no board card".to_owned()),
    };
    let mut out = Refusals::default();
    for link in &loaded.links {
        if link.kind == BoardLinkKind::Paired {
            let source = txn.state.rules.objects[&link.source].id;
            out.unless(
                txn.partner(source)
                    .is_some_and(|other| other.card == link.other),
                &At::Card(handle(source)?),
                Code::BadValue,
            );
        }
    }
    // A phased-out permanent has the controller it had with every effect here.
    let mut before_phasing = txn.fork();
    for object in before_phasing.rules_mut().objects.values_mut() {
        object.phased_out = None;
    }
    let mut controllers = before_phasing.derived_controllers()?;
    controllers.extend(txn.derived_controllers()?);
    for (object, controller) in controllers {
        if txn.current(object)?.controller != controller {
            out.add(&At::Card(handle(object)?), Code::ControllerMismatch);
        }
    }
    if !out.0.is_empty() {
        return Ok(out.0);
    }
    let found = combat::find_state_based_actions(&txn)?;
    for group in found.legends {
        let mut group = group
            .into_iter()
            .map(handle)
            .collect::<Result<Vec<_>, _>>()?;
        let first = group.remove(0);
        out.add(&At::Card(first), Code::SameLegend { with: group });
    }
    for event in found.occurrences {
        let (object, code) = match event {
            ProposedEvent::Lose { player, reason } => {
                out.add(&At::Player(player), Code::LosesNow { reason });
                continue;
            }
            ProposedEvent::StateBasedGraveyard { object, reason } => {
                (object, Code::WouldDie { reason })
            }
            ProposedEvent::Sacrifice { object, .. } => (object, Code::SagaFinished),
            ProposedEvent::RemoveCounters { object, .. } => (object, Code::CountersCancel),
            ProposedEvent::Attach { object, .. } => (object, Code::IllegalAttachment),
            // CR 704.5i, 704.5m: the two moves a check makes outright.
            ProposedEvent::Move { object, .. } => {
                let walker = txn
                    .structural_characteristics(object)?
                    .has_type(CardKind::Planeswalker);
                match walker {
                    true => (object, Code::NoLoyalty),
                    false => (object, Code::IllegalAttachment),
                }
            }
            _ => return Err("a state-based action has no board refusal".into()),
        };
        out.add(&At::Card(handle(object)?), code);
    }
    if out.0.is_empty() {
        txn.validate_state()?;
    }
    Ok(out.0)
}
