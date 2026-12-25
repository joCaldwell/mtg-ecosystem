//! "[Player] manifests the top N cards of [a player's] library" or "a card
//! from your hand" (CR 701.40) and "[Player] manifests dread" (CR 701.62).
//! The cards are bound without being shown to anyone and put onto the
//! battlefield face down one at a time under the manifesting player's
//! control (CR 701.40a, 701.40e). Cloak (CR 701.58) uses the same lowering.
//! Other players, zones or counts reject under `verb:manifest:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

fn reject(detail: &str) -> Failure {
    step("manifest", detail)
}

/// CR 701.40a, 708.2a: a card entering face down under `controller`.
fn face_down(controller: PlayerExpr, ward: bool) -> Destination {
    Destination::Battlefield {
        attacking: None,
        controller,
        tapped: false,
        counters: vec![],
        face: kir::EntryFace::FaceDown(kir::FaceDownEntry {
            listing: None,
            mana_turn_up: true,
            ward,
        }),
        attached: None,
        changes: vec![],
    }
}

/// CR 701.40a, 701.40e: you, or the controller of the one object an earlier
/// step named, manifest the top fixed positive number of cards of their own
/// library; you may also manifest from the library of the event's player,
/// or cards you choose from your hand.
pub(super) fn lower(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let ast::Effect::Variant27(manifest) = s else {
        return Err(reject("unlowered"));
    };
    let ward = match manifest.effect {
        ast::EffectVariant27Effect::Manifest => false,
        ast::EffectVariant27Effect::Cloak => true,
    };
    reads_only(s, &["who", "what"])?;
    let what = manifest.what.as_ref();
    if let ast::ObjectRef::Filter(cards) = what
        && matches!(manifest.who.as_ref(), ast::PlayerRef::You(_))
        && cards
            .filter
            .zone
            .as_deref()
            .is_some_and(|zone| zone.zone == ast::Zone::Hand)
    {
        let entry = face_down(PlayerExpr::you(cx.context), ward);
        return move_zone::chosen(cx, what, entry)?.ok_or_else(|| reject("hand"));
    }
    let ast::ObjectRef::LibraryCards(prefix) = what else {
        return Err(reject("library_prefix"));
    };
    let ast::ObjectRefLibraryCards {
        position: ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top,
        count,
        of,
    } = prefix.as_ref()
    else {
        return Err(reject("library_prefix"));
    };
    let ast::ZoneRef {
        zone: ast::Zone::Library,
        owner: Some(owner),
        depth: None,
        position: None,
    } = of.as_ref()
    else {
        return Err(reject("library_owner"));
    };
    let you = PlayerExpr::you(cx.context);
    // CR 701.40a: the manifesting player controls the permanent, whoever
    // owns the library.
    let (manifester, player) = match (manifest.who.as_ref(), owner.as_ref()) {
        (ast::PlayerRef::You(_), Owner::Your) => (you.clone(), you),
        (ast::PlayerRef::You(_), Owner::ThatPlayer) => {
            let owner =
                crate::references::library_owner(what).ok_or_else(|| reject("library_owner"))?;
            (you, referent::answer(cx, &owner)?)
        }
        (who @ ast::PlayerRef::Controller(_), Owner::Their) => {
            let player = pilot_player(cx, who)?;
            (player.clone(), player)
        }
        _ => return Err(reject("library_owner")),
    };
    let count = look::count(count)?;
    let var = cx.vars.bind().hold();
    let member = cx.vars.bind();
    Ok(Instruction::Kernel {
        node: kir::Node::Inspect {
            var,
            viewer: manifester.clone(),
            source: kir::InspectSource::LibraryTop {
                player,
                count: kir::Amount::fixed(i64::from(count)),
                until: None,
            },
            visibility: kir::InspectVisibility::Unshown,
            body: Box::new(kir::Node::ForEach {
                var: member.id(),
                over: kir::Domain::Objects {
                    set: SetExpr::Revealed {
                        var,
                        filter: kir::Pred(vec![]),
                        except: None,
                    },
                },
                body: Box::new(kir::Node::Do(Verb::Move {
                    what: SetExpr::One {
                        object: Ref::BoundVar { id: member.id() },
                    },
                    to: face_down(manifester, ward),
                })),
            }),
        },
        source_block: cx.source_block,
    })
}

/// CR 701.62a-b: you, or the controller of the one creature an earlier
/// step targeted, look at the top two cards of their library, put exactly
/// one onto the battlefield face down when any can be, and put the rest of
/// those cards still there into their graveyard. The action completes even
/// when nothing was manifested. "Twice" is that many actions, one after
/// another.
pub(super) fn dread(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    use kir::{ChoiceBy, ChoiceDomain, Domain, Node};
    let ast::Effect::ManifestDread(dread) = s else {
        return Err(step("manifest-dread", "unlowered"));
    };
    reads_only(s, &["who", "times"])?;
    let times = match dread.times.as_deref() {
        None => 1,
        Some(times) => crate::operands::fixed_count(times)
            .filter(|times| *times > 0)
            .ok_or_else(|| step("manifest-dread", "times"))?,
    };
    let participant = match dread.who.as_ref() {
        ast::PlayerRef::You(_) => Ref::controller(cx.context),
        who @ ast::PlayerRef::Controller(_) => match pilot_player(cx, who)? {
            PlayerExpr::ControllerOf {
                object: object @ Ref::Target { .. },
            } => object,
            _ => return Err(step("manifest-dread", "who")),
        },
        _ => return Err(step("manifest-dread", "who")),
    };
    let actor = cx.vars.bind();
    let pool = cx.vars.bind();
    let chosen = cx.vars.bind();
    let member = cx.vars.bind();
    let player = PlayerExpr::Is {
        who: Ref::BoundVar { id: actor.id() },
    };
    let revealed = |var| SetExpr::Revealed {
        var,
        filter: kir::Pred(vec![]),
        except: None,
    };
    let entry = Node::ForEach {
        var: member.id(),
        over: Domain::Objects {
            set: revealed(chosen.id()),
        },
        body: Box::new(Node::Do(Verb::Move {
            what: SetExpr::One {
                object: Ref::BoundVar { id: member.id() },
            },
            to: face_down(player.clone(), false),
        })),
    };
    let look = Node::Inspect {
        var: pool.id(),
        viewer: player.clone(),
        source: kir::InspectSource::LibraryTop {
            player: player.clone(),
            count: kir::Amount::fixed(2),
            until: None,
        },
        visibility: kir::InspectVisibility::Private,
        body: Box::new(Node::Seq(vec![
            Node::Choose {
                var: chosen.id(),
                chooser: ChoiceBy::decision(player),
                domain: ChoiceDomain::Objects {
                    set: revealed(pool.id()),
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                },
                body: Box::new(entry),
                keep: None,
            },
            Node::Do(Verb::Move {
                what: revealed(pool.id()),
                to: Destination::OwnerGraveyard,
            }),
        ])),
    };
    let once = Node::Perform {
        actor: actor.id(),
        participant,
        action: kir::KeywordAction::ManifestDread,
        body: Box::new(look),
    };
    Ok(Instruction::Kernel {
        node: match times {
            1 => once,
            _ => Node::Seq(vec![once; times as usize]),
        },
        source_block: cx.source_block,
    })
}
