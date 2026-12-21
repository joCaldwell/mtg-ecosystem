//! Why a board can't start a game: first each fact by itself, then, once
//! none is refused, what the built state's first check would change.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::BoardRefusalCode as Code;
use super::BoardSubject as At;
use super::*;
use mtg_contracts::RememberedFact;
use mtg_contracts::kir::{ObjectDesignation, Verb};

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
pub(super) fn single_facts(board: &BoardStart, lookup: &Lookup<'_>) -> Vec<BoardRefusal> {
    let mut out = Refusals::default();
    let playing = |seat: PlayerId| board.player(seat).is_some();
    out.unless(
        board.step.phase() == Phase::PrecombatMain || board.step.phase() == Phase::PostcombatMain,
        &At::Board,
        Code::NotMainPhase,
    );
    out.unless(
        (1..TURN_LIMIT).contains(&board.turn),
        &At::Board,
        Code::OutOfTurnRange,
    );
    out.unless(
        playing(board.active) && board.monarch.is_none_or(playing),
        &At::Board,
        Code::BadReference,
    );
    out.unless(board.players().count() > 1, &At::Board, Code::NoOpponent);
    // CR 723.3c: a prepared permanent's copy takes a token's place too.
    let slots = board.battlefield.iter().filter(|p| {
        let token = matches!(p.kind, BoardPermanentKind::Token(_));
        token || p.prepared
    });
    out.unless(
        slots.count() <= capacities::TOKEN_CAPACITY as usize,
        &At::Board,
        Code::TooManyTokens,
    );
    out.unexplained(&At::Board, &board.unexplained);

    let mut handles = BTreeSet::new();
    let permanents = board.battlefield.iter().map(|p| &p.handle);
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
        permanent_facts(&mut out, board, permanent, lookup);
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
    let amounts = [&player.poison, &player.energy, &player.ring_temptations];
    out.unless(
        player.starting_life > Quantity::zero()
            && !(amounts.into_iter().chain(player.mana.values())).any(Quantity::is_negative),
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
                    let adventurer = |d: &Definition| d.layout == FaceLayout::Adventurer;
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
                        Some(BoardExile::Foretold { .. }) => {
                            out.unless(definition.is_none_or(foretells), at, Code::StatusNotAllowed)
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
        .chain(permanent.goaded_by.iter().copied());
    out.unless(
        host_exists && players.all(|p| board.player(p).is_some()),
        at,
        Code::BadReference,
    );
    out.unless(
        !permanent.damage.is_negative()
            && distinct(permanent.goaded_by.iter())
            && distinct(permanent.unlocked.iter()),
        at,
        Code::BadValue,
    );
    out.counters(at, &permanent.counters);
    out.unexplained(at, &permanent.unexplained);
    out.unless(
        permanent.face_down != Some(BoardFaceDown::Unknown),
        at,
        Code::FaceDownKindUnknown,
    );
    // CR 701.54a: a tempted player chooses one bearer.
    if permanent.ring_bearer {
        let controller = permanent.controller;
        let mut bearers = (board.battlefield.iter())
            .filter(|other| other.ring_bearer && other.controller == controller);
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
    let oracle_id = match &permanent.kind {
        BoardPermanentKind::Card { oracle_id } => oracle_id,
        BoardPermanentKind::Token(token) => {
            return match tokens::find(token, lookup) {
                Ok(found) => {
                    let definition = found.recipe.definition(String::new());
                    card_facts(out, at, permanent, &definition)
                }
                Err(code) => out.add(at, code),
            };
        }
        BoardPermanentKind::Copy { .. } => return out.add(at, Code::CopyNotLoaded),
    };
    if let Some(definition) = out.definition(at, oracle_id, lookup) {
        card_facts(out, at, permanent, definition);
    }
}

/// CR 702.143a.
fn foretells(card: &Definition) -> bool {
    let action = card.hand_exile.as_ref();
    action.is_some_and(|action| action.designation() == Some(ExileDesignation::Foretold))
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

/// The facts of a permanent that depend on which card it is.
fn card_facts(out: &mut Refusals, at: &At, permanent: &BoardPermanent, card: &Definition) {
    let back = card.back_face.as_deref().filter(|_| {
        permanent.back_face
            && permanent.face_down.is_none()
            && (enters_back_up(card) || card.supports_permanent_face_change())
    });
    let printed_down = card.face_down.as_ref().map(|down| down.kind);
    let down_allowed = match permanent.face_down {
        None | Some(BoardFaceDown::Unknown) => true,
        // CR 701.40a, 701.58a: any card can be manifested or cloaked, and
        // CR 111.6: a token isn't one.
        Some(BoardFaceDown::Manifest | BoardFaceDown::Cloak) => permanent.kind.card().is_some(),
        Some(BoardFaceDown::Morph) => matches!(
            printed_down,
            Some(FaceDownKind::Morph | FaceDownKind::Megamorph)
        ),
        Some(BoardFaceDown::Disguise) => printed_down == Some(FaceDownKind::Disguise),
    };
    out.unless(
        down_allowed && back.is_some() == permanent.back_face,
        at,
        Code::StatusNotAllowed,
    );
    // CR 708.2: a face-down permanent has none of its card's text, and
    // turning up is no entry, so its card remembers nothing.
    let shown = match permanent.face_down {
        Some(_) => face_down::face_down_definition(),
        None => back.unwrap_or(card),
    };
    let characteristics = &shown.characteristics;
    // CR 304.4, 307.4.
    out.unless(
        !matches!(characteristics.kind, CardKind::Instant | CardKind::Sorcery),
        at,
        Code::ZoneNotAllowed,
    );
    let faces = lasting_faces(card, shown, permanent.face_down.is_some());
    let subtype = |name| characteristics.has_subtype(name);
    let does = |wanted: &dyn Fn(&Verb) -> bool| {
        let programs = faces.iter().flat_map(|face| face.face_programs());
        programs.into_iter().any(|program| {
            program
                .instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| node.any_verb(&mut |verb| wanted(verb)))
        })
    };
    let monstrosity = does(&|verb| {
        matches!(
            verb,
            Verb::DesignateObjects {
                designation: ObjectDesignation::Monstrous,
                ..
            }
        )
    });
    let level_allowed = |level: u8| {
        subtype("Class")
            && (level == 1
                || does(&|verb| matches!(verb, Verb::SetClassLevel { level: to } if *to == level)))
    };
    out.unless(
        (permanent.attached_to.is_none() || subtype("Aura") || subtype("Equipment"))
            && permanent.class_level.is_none_or(level_allowed)
            && (permanent.unlocked.is_empty() || shown.room.is_some())
            && (!permanent.prepared || shown.layout == FaceLayout::Preparation)
            && (monstrosity || permanent.monstrous != Some(true)),
        at,
        Code::StatusNotAllowed,
    );
    out.unless(
        permanent.monstrous.is_some() || !monstrosity,
        at,
        Code::StatusUnknown,
    );
    let entered = entered_face(
        card,
        shown,
        back.is_some(),
        permanent.face_down.is_some(),
    );
    match entered.entry_choice() {
        Some(_) if permanent.nothing_chosen => {
            out.unless(permanent.remembered.is_none(), at, Code::BadValue);
        }
        Some(spec) => {
            let ask = ChoiceAsk::of(spec);
            let given = ask.as_ref().zip(permanent.remembered.as_ref());
            let answered = given.is_some_and(|(ask, answer)| ask.admits(answer));
            out.unless(answered, at, Code::RemembersChoice { ask });
        }
        None => {
            let silent = permanent.remembered.is_none() && !permanent.nothing_chosen;
            out.unless(silent, at, Code::BadValue);
        }
    }
    for fact in faces.iter().flat_map(|face| face.remembered_facts()) {
        out.add(
            at,
            match fact {
                RememberedFact::ExiledCard => Code::RemembersExiledCard,
                RememberedFact::PaidCost => Code::RemembersPaidCost,
                RememberedFact::X => Code::RemembersX,
                RememberedFact::Effect => Code::RemembersEffect,
            },
        );
    }
}

/// What is wrong with the whole board: a controller its own effects
/// contradict, else whatever the first check of state-based actions would
/// do (CR 704.3). An invalid state is an error, never a refusal.
pub(super) fn opening(prepared: &Prepared) -> Result<Vec<BoardRefusal>, String> {
    let loaded = prepared.loaded_board().ok_or("not a game from a board")?;
    let txn = RulesTxn::build(std::sync::Arc::new(prepared.clone()))?;
    let handles: BTreeMap<_, _> = loaded.cards.iter().map(|(h, card)| (*card, h)).collect();
    let handle = |object: ObjectId| match handles.get(&object.card) {
        Some(handle) => Ok((*handle).clone()),
        None => Err("a board refusal names no board card".to_owned()),
    };
    let mut out = Refusals::default();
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
