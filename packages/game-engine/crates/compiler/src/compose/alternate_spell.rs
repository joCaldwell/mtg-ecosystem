//! CR 702.96a–c and 612: replace the one announced battlefield target
//! occurrence with the corresponding set read at resolution. The admitted
//! verbs read that set together. Dependent references, other target domains,
//! and qualified occurrences need a broader text-changing lowerer.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Atom, DamageTo, Destination, Node, PlayerExpr, Pred, Ref, SetExpr, Verb, ZoneExpr};

pub(super) fn replace_target_with_each(definition: &Definition) -> Result<SpellProgram, Failure> {
    let gap = || unsupported("keyword", "keyword:overload:target-text-change");
    let base = definition
        .spell
        .as_ref()
        .filter(|program| {
            definition.modal_spell.is_none()
                && !definition.announces_x()
                && definition.characteristics.hybrid_mana.is_empty()
                && !program.has_optional_targets()
                && program.variable_target_count().is_none()
                && definition.required_terms().next().is_none()
        })
        .ok_or_else(gap)?;
    let [target] = base.targets.as_slice() else {
        return Err(gap());
    };
    if target.domain != TargetDomain::BattlefieldPermanent {
        return Err(gap());
    }
    let mut atoms = vec![];
    if let Some(filter) = &target.filter {
        if filter.tapped || filter.power.is_some() || filter.predicate.is_some() {
            return Err(gap());
        }
        match filter.types.as_slice() {
            [] => {}
            [kind] => atoms.push(Atom::Type { kind: *kind }),
            _ => return Err(gap()),
        }
        atoms.extend(
            filter
                .non_types
                .iter()
                .map(|kind| Atom::NotType { kind: *kind }),
        );
        atoms.extend(
            filter
                .non_colors
                .iter()
                .map(|color| Atom::NotColor { color: *color }),
        );
        if filter.opponent {
            atoms.push(Atom::ControlledBy {
                player: PlayerExpr::opponents(Context::Spell),
            });
        }
    }
    let [
        Instruction::Kernel {
            node: Node::Do(verb),
            source_block,
        },
    ] = base.instructions.as_slice()
    else {
        return Err(gap());
    };
    let each = SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter: Pred(atoms),
    };
    let selected = SetExpr::target(target.slot);
    let verb = match verb {
        Verb::Destroy {
            what,
            regeneration_forbidden: false,
        } if *what == selected => Verb::Destroy {
            what: each,
            regeneration_forbidden: false,
        },
        Verb::Move {
            what,
            to: to @ (Destination::OwnerHand | Destination::Exile { .. }),
        } if *what == selected => Verb::Move {
            what: each,
            to: to.clone(),
        },
        // CR 115.3: exactly one hit naming only the replaced target.
        Verb::Damage {
            source: Ref::Source,
            hits,
        } if matches!(hits.as_slice(), [kir::DamageHit {
                to,
                amount: kir::Amount::Fixed { .. },
            }] if matches!(to.as_slice(), [DamageTo::Ref {
                who: Ref::Target { slot },
            }] if *slot == target.slot)) =>
        {
            Verb::damage(
                Ref::Source,
                DamageTo::Objects { set: each },
                hits[0].amount.clone(),
            )
        }
        _ => return Err(gap()),
    };
    let mut alternate = base.clone();
    alternate.targets.clear();
    alternate.instructions = vec![Instruction::Kernel {
        source_block: *source_block,
        node: Node::Do(verb),
    }];
    Ok(alternate)
}
