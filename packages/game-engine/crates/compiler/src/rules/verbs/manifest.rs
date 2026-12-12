//! "[Player] manifests the top N cards of [their] library" (CR 701.40).
//! The cards are bound without being shown to anyone and put onto the
//! battlefield face down one at a time under the manifesting player's
//! control (CR 701.40a, 701.40e). Cloak and any other player, zone or count
//! reject under `verb:manifest:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

fn reject(detail: &str) -> Failure {
    step("manifest", detail)
}

/// CR 701.40a, 701.40e: you, or the controller of the one object an earlier
/// step named, manifest the top fixed positive number of cards of their own
/// library.
pub(super) fn lower(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let ast::Effect::Variant27(manifest) = s else {
        return Err(reject("unlowered"));
    };
    if manifest.effect != ast::EffectVariant27Effect::Manifest {
        return Err(reject("cloak"));
    }
    reads_only(s, &["who", "what"])?;
    let ast::ObjectRef::LibraryCards(prefix) = manifest.what.as_ref() else {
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
    let player = match (manifest.who.as_ref(), owner.as_ref()) {
        (ast::PlayerRef::You(_), Owner::Your) => PlayerExpr::you(cx.context),
        (who @ ast::PlayerRef::Controller(_), Owner::Their) => pilot_player(cx, who)?,
        _ => return Err(reject("library_owner")),
    };
    let count = look::count(count)?;
    let var = cx.vars.bind().hold();
    let member = cx.vars.bind();
    Ok(Instruction::Kernel {
        node: kir::Node::Inspect {
            var,
            viewer: player.clone(),
            source: kir::InspectSource::LibraryTop {
                player: player.clone(),
                count,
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
                    to: Destination::Battlefield {
                        controller: player,
                        tapped: false,
                        counters: vec![],
                        face_down: true,
                    },
                })),
            }),
        },
        source_block: cx.source_block,
    })
}
