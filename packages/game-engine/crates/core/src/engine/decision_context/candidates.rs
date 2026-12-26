//! Candidate label dispatch and per-candidate-kind formatters.

use super::{
    departed_label, identified_candidate_object, keyword_text, mana_symbols, object_candidate_text,
    player_name, source_text, sources, triggers, wording, zone_words,
};
use crate::engine::{
    AbilityKey, Action, ActivatedAbilityIdentity, Candidate, CandidateLabel, CardFace,
    DamageEffectCandidate, DamageEffectKind, DecisionSource, DecisionSourceKind, EffectKey,
    EffectiveTriggerAbility, FaceDownKind, FaceUpRoute, Flag, Frame, GainedAbilityLocation,
    HandExiled, KeywordAbility, ManaAbilityIdentity, ManaCost, ObjectHandle, PlayerId, Quantity,
    ReplacementKey, ReplacementOption, Rules, RulesTxn, StackInstance, StackKind, Viewer,
    VisibleDamageEffectCandidate, ability_layers, face_down, last_known, replacement, rooms,
};
use mtg_contracts::kir::{Node, Ref, ReplacedEvent, SetExpr, Verb};

fn stack_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> CandidateLabel {
    let kind = &entry.kind;
    // CR 113.7: a granted ability's source is the object that has it.
    let object = entry
        .source
        .and_then(|id| identified_candidate_object(txn, viewer, id));
    let source = object.and_then(|_| txn.stack_description(viewer, entry));
    let text = match kind {
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::FaceDown { .. },
            ..
        } => face_down::WARD_LABEL.into(),
        StackKind::Spell if entry.source.is_some_and(|id| txn.is_face_down(id)) => {
            face_down::SPELL_LABEL.into()
        }
        StackKind::Spell => object
            .and_then(|_| txn.stack_definition(entry).ok())
            .map_or_else(|| "Spell".into(), |definition| definition.name.clone()),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Rule { ability },
            ..
        } => {
            return CandidateLabel {
                text: ability.label().into(),
                source: None,
                ..CandidateLabel::default()
            };
        }
        _ => source.as_ref().and_then(|s| s.object.as_ref()).map_or_else(
            || "Ability on the stack".into(),
            |handle| {
                format!(
                    "{} · ability",
                    object_candidate_text(txn, viewer, handle, false)
                )
            },
        ),
    };
    CandidateLabel {
        text,
        source,
        ..CandidateLabel::default()
    }
}

fn activated_ability_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &ObjectHandle,
    ability: &ActivatedAbilityIdentity,
) -> (String, Option<DecisionSource>, Option<ManaCost>) {
    let id = txn
        .resolve_handle(viewer, object)
        .ok()
        .filter(|&id| identified_candidate_object(txn, viewer, id).is_some());
    let key = ability
        .clone()
        .try_map_handles(
            |grantor| txn.resolve_handle(viewer, &grantor),
            |effect| txn.resolve_effect_handle(viewer, &effect),
        )
        .ok();
    let source = id.zip(key).and_then(|(id, key)| match key {
        // CR 113.7: a granted ability's source is the object
        // that has it.
        ActivatedAbilityIdentity::Granted { grant } => Some(DecisionSource {
            kind: DecisionSourceKind::Activated,
            oracle_id: txn.visible_ability_oracle_id(id).ok()?.into(),
            object: txn.handle_for(viewer, id).ok(),
            ability: None,
            text: txn.granted_line(
                grant,
                None,
                ability_layers::grant_source(txn, grant) == Some(id),
            )?,
        }),
        // CR 707.9a: describe gained abilities from their printed face.
        _ => {
            let (face, printed) = txn.activated_origin(id, key).ok()?;
            if let ActivatedAbilityIdentity::Exception {
                static_index,
                exception_index,
            } = printed
            {
                let origin = AbilityKey {
                    key: face,
                    location: GainedAbilityLocation::Exception {
                        static_index,
                        exception_index,
                    },
                };
                return Some(DecisionSource {
                    kind: DecisionSourceKind::Activated,
                    oracle_id: txn.visible_ability_oracle_id(id).ok()?.into(),
                    object: txn.handle_for(viewer, id).ok(),
                    ability: None,
                    text: origin.text(txn)?.into(),
                });
            }
            txn.described_face_source(
                viewer,
                id,
                Some(txn.face_definition(face).ok()?),
                DecisionSourceKind::Activated,
                printed.printed_index(),
            )
        }
    });
    let ability = id
        .zip(key)
        .and_then(|(id, key)| Some((id, txn.object_activated(id, key).ok()?)));
    let mut mana = None;
    let text = match ability {
        None => "Activate ability".into(),
        // CR 207.2c, 602.2b: an ability that works from hand or
        // graveyard shows its ability word and the mana it would
        // cost now.
        Some((id, ability)) => {
            if ability.name.is_some() {
                mana = txn
                    .activation_quote(id, viewer, ability)
                    .ok()
                    .flatten()
                    .filter(|quote| !mana_symbols(quote).is_empty());
            }
            let holder = || Some(object_candidate_text(txn, viewer, object, false));
            // CR 702.177a: the keyword comes first and nothing is left out.
            let once = matches!(
                ability.keyword,
                Some(KeywordAbility::Exhaust | KeywordAbility::PowerUp)
            );
            match source.as_ref().filter(|line| once && !line.text.is_empty()) {
                Some(line) => line.text.trim_end_matches('.').into(),
                None => wording::activation(ability, holder, source.as_ref()),
            }
        }
    };
    (text, source, mana)
}

fn action_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> (String, Option<DecisionSource>, Option<ManaCost>) {
    let describe = |handle, kind, ability| {
        let id = txn.resolve_handle(viewer, handle).ok()?;
        identified_candidate_object(txn, viewer, id)?;
        txn.described_source(viewer, id, kind, ability)
    };
    let chosen_face = |object: &ObjectHandle, face| {
        txn.resolve_handle(viewer, object)
            .ok()
            .filter(|&id| identified_candidate_object(txn, viewer, id).is_some())
            .and_then(|id| txn.card_definition(id.card).ok()?.face(face))
    };
    let play_text = |verb: &str, object: &ObjectHandle, face| {
        let name = match face {
            CardFace::Front => object_candidate_text(txn, viewer, object, false),
            CardFace::Back => object_candidate_text(txn, viewer, object, true),
            // CR 702.102b: a fused split spell has both halves' names.
            CardFace::Fused => format!(
                "{} fused",
                chosen_face(object, face).map_or("Card", |d| d.name.as_str())
            ),
        };
        let name = if chosen_face(object, CardFace::Front).is_some_and(|d| d.layout.prototype())
            && let Some(chosen) = chosen_face(object, face)
        {
            let part = if face == CardFace::Back {
                " as a prototype"
            } else {
                ""
            };
            format!(
                "{}{part} {}",
                chosen.name,
                chosen.characteristics.mana_cost.symbols()
            )
        } else {
            name
        };
        if let Some(owner) = wording::offered_owner(txn, viewer, object) {
            return format!("{verb} {}'s {name}", player_name(owner));
        }
        format!("{verb} {name}{}", zone_words(txn, viewer, object))
    };
    let mut source = None;
    let mut mana = None;
    let text = match action {
        Action::Pass => "Pass".into(),
        Action::PlayLand { object, .. } => play_text("Play", object, CardFace::Front),
        Action::CastGranted { card, face, .. } => play_text("Cast", card, CardFace::from(*face)),
        Action::Cast { card } => {
            source = describe(card, DecisionSourceKind::Spell, None);
            play_text("Cast", card, CardFace::Front)
        }
        Action::PlayLandBackFace { object, .. }
        | Action::CastBackFace { card: object }
        | Action::CastFused { card: object } => {
            let cast = !matches!(action, Action::PlayLandBackFace { .. });
            let face = if matches!(action, Action::CastFused { .. }) {
                CardFace::Fused
            } else {
                CardFace::Back
            };
            let definition = chosen_face(object, face);
            if cast {
                source = definition.and_then(|d| {
                    Some(DecisionSource {
                        kind: DecisionSourceKind::Spell,
                        oracle_id: d.oracle_id.clone(),
                        object: Some(object.clone()),
                        ability: None,
                        text: d.source_labels.as_ref()?.text.clone(),
                    })
                });
            }
            play_text(if cast { "Cast" } else { "Play" }, object, face)
        }
        Action::ActivateAbility { object, ability } => {
            let (text, found, cost) = activated_ability_label(txn, viewer, object, ability);
            source = found;
            mana = cost;
            text
        }
        // CR 708.5: the controller may look at the card it casts or
        // turns face up; the label shows only its own viewer.
        Action::CastFaceDown { card, .. } => {
            source = describe(card, DecisionSourceKind::Spell, None);
            format!("Cast face down{}", zone_words(txn, viewer, card))
        }
        Action::TurnFaceUp { object, route } => {
            source = describe(object, DecisionSourceKind::Spell, None);
            mana = (txn.resolve_handle(viewer, object).ok())
                .and_then(|id| face_down::turn_up_price(txn, viewer, id, *route));
            match route {
                FaceUpRoute::Morph => match txn
                    .resolve_handle(viewer, object)
                    .ok()
                    .and_then(|id| face_down::turn_up_kind(txn, id))
                {
                    Some(FaceDownKind::Morph) => "Turn up for morph",
                    Some(FaceDownKind::Megamorph) => "Turn up for megamorph",
                    Some(FaceDownKind::Disguise) => "Turn up for disguise",
                    None => "Turn face up",
                },
                FaceUpRoute::ManaCost => "Turn up for mana",
            }
            .into()
        }
        // CR 702.62a, 702.143a: only the acting seat sees the hand action.
        Action::ExileFromHand { card } => {
            source = describe(card, DecisionSourceKind::Spell, None);
            match txn
                .resolve_handle(viewer, card)
                .ok()
                .and_then(|id| txn.physical_definition(id.card).ok())
                .and_then(|definition| definition.hand_exile.as_ref())
                .map(|action| &action.exiled)
            {
                Some(HandExiled::Foretold { .. }) => {
                    keyword_text(txn, viewer, "Foretell", card, false)
                }
                Some(HandExiled::Plotted {}) => keyword_text(txn, viewer, "Plot", card, false),
                Some(HandExiled::WithCounters { .. }) => {
                    keyword_text(txn, viewer, "Suspend", card, false)
                }
                None => "Exile from hand".into(),
            }
        }
        // CR 709.5e: the unlock names the door it opens.
        Action::UnlockDoor { permanent, half } => {
            source = describe(permanent, DecisionSourceKind::Spell, None);
            let door = txn
                .resolve_handle(viewer, permanent)
                .ok()
                .filter(|&id| identified_candidate_object(txn, viewer, id).is_some())
                .and_then(|id| rooms::door(txn, id, *half).ok())
                .map_or("door", |d| d.name.as_str());
            format!("Unlock {door}")
        }
        Action::ActivateMana { object } => {
            // The source is described whole; its options name each ability.
            source = describe(object, DecisionSourceKind::ManaAbility, None);
            match sources::lone_mana_lender(txn, viewer, object) {
                Some(lender) => format!("Add mana ({lender})"),
                None => "Add mana".into(),
            }
        }
    };
    (text, source, mana)
}

fn replacement_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    choice: &ReplacementOption<Viewer>,
    rules_candidate: Option<&Candidate<Rules>>,
) -> (
    String,
    Option<DecisionSource>,
    Option<Box<VisibleDamageEffectCandidate>>,
) {
    let mut source = None;
    let mut hit = None;
    let text = match choice {
        ReplacementOption::Effect {
            effect,
            source: object,
        } => {
            let resolved = txn.resolve_effect_handle(viewer, effect).ok();
            source = resolved
                .as_ref()
                .and_then(|effect| sources::effect_candidate_source(txn, viewer, effect));
            let name = match object {
                Some(object) => object_candidate_text(txn, viewer, object, false),
                None => source_text(&source, "Replacement effect"),
            };
            if let Some(EffectKey::StaticAbility {
                source: id,
                ability,
            }) = resolved
                && let Ok(holder) = txn.current(id)
                && let Ok(definition) = txn.physical_definition(id.card)
                && let Some(n) = definition
                    .static_abilities
                    .get(ability as usize)
                    .and_then(mtg_contracts::StaticAbility::dredge_amount)
            {
                format!(
                    "{name} ({} · dredge {n})",
                    player_name(holder.static_player())
                )
            } else {
                name
            }
        }
        ReplacementOption::Damage { effect, damage } => {
            let offered = txn
                .resolve_damage_effect_pair(viewer, effect, damage)
                .ok()
                .and_then(|(effect, damage)| {
                    let pair = DamageEffectCandidate { effect, damage };
                    let row = txn.visible_damage_effect_candidate(viewer, &pair).ok()?;
                    Some((pair.effect, row))
                });
            if let Some((effect, row)) = offered {
                source = sources::effect_candidate_source(txn, viewer, &effect);
                let fallback = match row.kind {
                    DamageEffectKind::PreventDamage => "Prevent damage",
                    DamageEffectKind::ModifyDamage => "Modify damage",
                    DamageEffectKind::RedirectDamage => "Redirect damage",
                    DamageEffectKind::ProtectionFromEverything => "Protection from everything",
                    DamageEffectKind::ProtectionFromQuality => "Protection from a quality",
                    DamageEffectKind::ProtectionFromColor => "Protection from a color",
                    DamageEffectKind::ShieldCounter => "Shield counter",
                };
                hit = Some(Box::new(row));
                fallback.into()
            } else {
                "Damage replacement effect".into()
            }
        }
        ReplacementOption::Destroy { effect } => match txn.resolve_effect_handle(viewer, effect) {
            Ok(effect @ EffectKey::ShieldCounter { .. }) => {
                source = sources::effect_candidate_source(txn, viewer, &effect);
                "Remove a shield counter".into()
            }
            Ok(effect @ EffectKey::StaticAbility { source: holder, .. }) => {
                source = sources::effect_candidate_source(txn, viewer, &effect);
                let key = ReplacementKey::Effect { effect };
                let applied = replacement::applied_replacement(txn, &key).ok().flatten();
                let rule = applied.map(|applied| applied.replacement);
                let destroys_source = |node: &Node| {
                    matches!(
                        node,
                        Node::Do(Verb::Destroy {
                            what: SetExpr::One {
                                object: Ref::Source
                            },
                            ..
                        })
                    )
                };
                match rule.and_then(|rule| Some((&rule.event, rule.then.as_deref()?))) {
                    Some((
                        ReplacedEvent::Destroy {
                            regeneration: true, ..
                        },
                        _,
                    )) => "Regenerate".into(),
                    Some((_, then)) if then.any_node(&mut |node| destroys_source(node)) => {
                        let aura = identified_candidate_object(txn, viewer, holder)
                            .and_then(|o| txn.copiable_definition(o.id).ok())
                            .map_or("this Aura", |d| d.name.as_str());
                        format!("Destroy {aura} instead")
                    }
                    _ => "Destruction replacement effect".into(),
                }
            }
            Ok(effect) => {
                source = sources::effect_candidate_source(txn, viewer, &effect);
                source_text(&source, "Regenerate")
            }
            Err(_) => "Destruction replacement effect".into(),
        },
        ReplacementOption::Move {
            destination,
            effect,
            ..
        } => {
            source = (effect.as_ref())
                .and_then(|effect| txn.resolve_effect_handle(viewer, effect).ok())
                .and_then(|effect| sources::effect_candidate_source(txn, viewer, &effect));
            wording::moved(txn, viewer, *destination, rules_candidate, source.as_ref())
        }
    };
    (text, source, hit)
}

fn counter_kind_label(counter: &str, rules_candidate: Option<&Candidate<Rules>>) -> String {
    let mut name = match rules_candidate {
        Some(Candidate::CounterKind { counter }) => wording::counter_name(counter),
        _ => counter.to_owned(),
    };
    name[..1].make_ascii_uppercase();
    name
}

fn instruction_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: u8,
) -> (String, Option<DecisionSource>, Option<Vec<ObjectHandle>>) {
    let mut source = None;
    let mut objects = None;
    let text = wording::anchor_word(&txn.state.rules.frame, index)
        .inspect(|_| source = wording::anchor_source(txn, viewer, index))
        .or_else(|| wording::arranged_card(txn, viewer, index))
        .or_else(|| {
            let cards = txn.instruction_option_objects(index)?;
            let handles = cards
                .iter()
                .map(|&id| txn.handle_for(viewer, id).ok())
                .collect::<Option<Vec<_>>>()?;
            let names = cards
                .iter()
                .map(|&id| match identified_candidate_object(txn, viewer, id) {
                    Some(object) => txn
                        .card_definition(object.id.card)
                        .ok()?
                        .name
                        .as_str()
                        .into(),
                    None => Some("a face-down card"),
                })
                .collect::<Option<Vec<_>>>()?;
            objects = Some(handles);
            let names = match names.is_empty() {
                true => "empty pile".into(),
                false => names.join(", "),
            };
            Some(match txn.pile_goes_to_hand() {
                true => format!("Hand: {names}"),
                false => format!("Pile: {names}"),
            })
        })
        .or_else(|| txn.instruction_option_label(index))
        .unwrap_or_else(|| format!("Option {}", u32::from(index) + 1));
    (text, source, objects)
}

/// Whether the mana ability or source offered adds no mana now.
fn adds_no_mana(
    txn: &RulesTxn,
    player: PlayerId,
    candidate: &Candidate<Rules>,
) -> Result<bool, String> {
    match candidate {
        Candidate::Action {
            action: Action::ActivateMana { object },
        } => {
            let abilities = txn.mana_option_identities(player, *object)?;
            for ability in &abilities {
                if !txn.adds_no_mana(player, *object, ability)? {
                    return Ok(false);
                }
            }
            Ok(!abilities.is_empty())
        }
        Candidate::ManaAbility { ability } => match txn.state.rules.frame {
            Frame::ManaSourceChoice { source, .. } => txn.adds_no_mana(player, source, ability),
            _ => Ok(false),
        },
        _ => Ok(false),
    }
}

fn mana_ability_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    ability: &ManaAbilityIdentity,
) -> (String, Option<DecisionSource>) {
    let mut source = None;
    let text = match ability {
        ManaAbilityIdentity::Intrinsic { color } => format!("Add {{{color:?}}}"),
        ManaAbilityIdentity::Printed { index } => {
            if let Frame::ManaSourceChoice { source: object, .. } = txn.state.rules.frame
                && identified_candidate_object(txn, viewer, object).is_some()
            {
                source = txn.described_source(
                    viewer,
                    object,
                    DecisionSourceKind::ManaAbility,
                    Some(*index),
                );
            }
            format!("Mana ability {}", index + 1)
        }
        ManaAbilityIdentity::Granted { grant } => {
            // CR 113.7: the source is the object that has it; grants
            // from two same-named grantors differ by their lines.
            let key = grant
                .clone()
                .try_map_handles(
                    |grantor| txn.resolve_handle(viewer, &grantor),
                    |effect| txn.resolve_effect_handle(viewer, &effect),
                )
                .ok();
            let recipient = match txn.state.rules.frame {
                Frame::ManaSourceChoice { source, .. } => Some(source),
                _ => None,
            };
            let own = key.is_some_and(|key| {
                recipient.is_some() && ability_layers::grant_source(txn, key) == recipient
            });
            source = key
                .zip(recipient.filter(|&id| identified_candidate_object(txn, viewer, id).is_some()))
                .and_then(|(key, recipient)| {
                    Some(DecisionSource {
                        kind: DecisionSourceKind::ManaAbility,
                        oracle_id: txn.visible_ability_oracle_id(recipient).ok()?.into(),
                        object: txn.handle_for(viewer, recipient).ok(),
                        ability: None,
                        text: txn.granted_line(key, None, own)?,
                    })
                });
            match key.and_then(|key| sources::live_grant_definition(txn, key)) {
                _ if own => "Mana ability".into(),
                Some(d) => format!("Mana ability granted by {}", d.name),
                None => "Granted mana ability".into(),
            }
        }
    };
    (text, source)
}

pub(super) fn candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: &Candidate<Viewer>,
    rules_candidate: Option<&Candidate<Rules>>,
) -> CandidateLabel {
    let mut source = None;
    let mut hit = None;
    let mut mana = None;
    let (mut x, mut less) = (0, None);
    let mut terms = Vec::new();
    let mut permission_oracle_id = None;
    let mut price_open = false;
    let mut objects = None;
    let mut text = match candidate {
        Candidate::CostTerm { order } => wording::payment_order(txn, viewer, order)
            .unwrap_or_else(|| "Choose payment order".into()),
        Candidate::Action { action } => {
            let (text, found, cost) = action_candidate_label(txn, viewer, action);
            source = found;
            mana = cost;
            text
        }
        Candidate::Object { object } => {
            if txn.resolve_handle(viewer, object).is_err()
                && let Some(facts) = txn
                    .departed_offers()
                    .unwrap_or_default()
                    .iter()
                    .find(|row| txn.handle_for(viewer, row.object).as_ref() == Ok(object))
                    .and_then(|row| last_known::departed(txn, row.object))
            {
                return departed_label(txn, facts);
            }
            object_candidate_text(txn, viewer, object, false)
        }
        Candidate::Replacement { choice } => {
            let (text, found, damage) =
                replacement_candidate_label(txn, viewer, choice, rules_candidate);
            source = found;
            hit = damage;
            text
        }
        Candidate::Stack { stack } => {
            if let Some(entry) = txn
                .state
                .rules
                .stack
                .iter()
                .find(|entry| txn.stack_handle_for(viewer, entry.id).as_ref() == Ok(stack))
            {
                return stack_candidate_label(txn, viewer, entry);
            }
            "Stack item".into()
        }
        Candidate::Player { player } => player_name(*player),
        Candidate::Trigger { trigger } => {
            if let Some(label) = triggers::trigger_candidate_label(txn, viewer, trigger) {
                return label;
            }
            "Triggered ability".into()
        }
        Candidate::CreatureType { kind } => kind.clone(),
        Candidate::LandType { kind } => kind.name().into(),
        Candidate::Parity { odd } => if *odd { "Odd" } else { "Even" }.into(),
        Candidate::CounterKind { counter } => counter_kind_label(counter, rules_candidate),
        Candidate::CardType { kind } => kind.clone(),
        Candidate::Instruction { index } => {
            let (text, found, cards) = instruction_candidate_label(txn, viewer, *index);
            source = found;
            objects = cards;
            text
        }
        Candidate::Color { color } => wording::colour(color).into(),
        Candidate::ManaBundle { symbols } => symbols
            .iter()
            .map(|color| format!("{{{color:?}}}"))
            .collect(),
        Candidate::ManaAbility { ability } => {
            let (text, found) = mana_ability_candidate_label(txn, viewer, ability);
            source = found;
            text
        }
        Candidate::CastOption {
            option,
            label,
            mana,
            ..
        } => {
            return CandidateLabel {
                text: label.clone(),
                mana: wording::alternative_total(txn, *option).or_else(|| mana.clone()),
                source: wording::given_option_source(txn, viewer, *option),
                ..Default::default()
            };
        }
        Candidate::Modes { chosen_modes } => return wording::mode(txn, chosen_modes),
        Candidate::CostOutcome { cost, life } => {
            let symbols = mana_symbols(cost);
            match (symbols.is_empty(), *life == Quantity::zero()) {
                (_, true) => symbols,
                (true, false) => format!("Pay {life} life"),
                (false, false) => format!("{symbols}, pay {life} life"),
            }
        }
        Candidate::Flag { flag } => match flag {
            Flag::CommandZone => "Command zone",
            // The frame supplies the outcome for each of these flags.
            Flag::Accept | Flag::Decline | Flag::Destination | Flag::Keep | Flag::Mulligan => "",
        }
        .into(),
    };
    if let Candidate::Action { action } = candidate
        && matches!(txn.state.rules.frame, Frame::Priority)
        && let Some(offer) = wording::zone_cast_offer(txn, viewer, action)
    {
        if let Some(keyword) = offer.keyword {
            text = keyword;
        }
        if let Some(price) = offer.price {
            (x, mana, less) = (price.x, Some(price.mana), price.less);
        }
        price_open = offer.price_open;
        terms = offer.terms;
        permission_oracle_id = offer.permission_oracle_id;
    }
    if let Candidate::Action { action } = candidate {
        permission_oracle_id = permission_oracle_id
            .or_else(|| wording::land_permission_oracle_id(txn, viewer, action));
    }
    CandidateLabel {
        text,
        objects,
        source,
        hit,
        mana,
        x,
        price_open,
        less: less.or_else(|| wording::picked_less(txn, viewer, candidate)),
        terms,
        permission_oracle_id,
        adds_nothing: rules_candidate
            .is_some_and(|candidate| adds_no_mana(txn, viewer, candidate).unwrap_or_default()),
        ..CandidateLabel::default()
    }
}
