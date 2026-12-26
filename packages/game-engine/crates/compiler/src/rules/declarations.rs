//! CR 508.1c-d, 509.1a-c, 609.4, 510.1a: what one printed combat sentence
//! says of the creatures it affects, for static abilities and resolving
//! instructions alike.
use super::*;
use crate::operands::{Printed, Thing, ambiguous_nouns, present_fields};
use kir::{
    CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, CombatWanted, DamageAssignment,
    PlayerExpr, Pred, Ref,
};

/// Reads the players and permanents a combat sentence names besides the
/// creatures it affects.
pub(crate) trait Declaring {
    fn gap(&self, detail: &str) -> Failure;
    /// Where the sentence's words stand.
    fn place(&mut self) -> Box<dyn crate::operands::Place + '_>;
    /// CR 508.5: those attacked, or whose blockers are meant.
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        let mut at = self.place();
        let you = at.you();
        let who = (crate::operands::players(who, &mut *at)?.doing())
            .ok_or_else(|| crate::operands::operand("player", variant(who)))?;
        Ok(if who == PlayerExpr::opponents_of(you.clone()) {
            PlayerExpr::each_other_than(you)
        } else {
            who
        })
    }
    fn creature(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure>;
    /// CR 107.3a: the X announced for the sentence's own spell or ability.
    fn x(&mut self) -> Result<Amount, Failure>;
    /// What a declaration cost is multiplied by; `own` says the sentence is
    /// about the source, so "it" is the source.
    fn cost(&self, value: &ast::Amount, own: bool) -> Result<Amount, Failure>;
}

/// CR 508.1c, 509.1b: what a creature that "can't ..." is forbidden, when
/// it is a combat action.
pub(crate) fn banned(action: &ast::CantAction) -> Option<Vec<CombatRule>> {
    use ast::CantAction as A;
    Some(match action {
        A::Attack => vec![CombatRule::cant(CombatAct::Attack)],
        A::Block => vec![CombatRule::cant(CombatAct::Block)],
        A::AttackOrBlock => vec![
            CombatRule::cant(CombatAct::Attack),
            CombatRule::cant(CombatAct::Block),
        ],
        A::BeBlocked => vec![CombatRule::cant(CombatAct::BeBlocked)],
        _ => return None,
    })
}

/// The condition a combat sentence prints on itself.
pub(crate) fn combat_condition(
    rule: &ast::CombatRule,
) -> (Option<&ast::Condition>, Option<ast::SentenceConditionKind>) {
    macro_rules! read {
        ($($form:ident)*) => {
            match rule {
                $(ast::CombatRule::$form(x) => (x.condition.as_deref(), x.condition_kind),)*
            }
        };
    }
    read!(ReselectAttackDefender BlockerFilter BlockerCount BlockingFilter BlockCapacity
        AttackRequirement BlockRequirement BlockedRequirement AttackRestriction DeclaredWith
        AloneRestriction AsThough DamageAssignmentValue AssignAsUnblocked AssignsNoCombatDamage
        DeclarationCost AllOf)
}

/// The creatures affected and what `rule`, printed of `what`, says of them.
/// The caller reads the printed condition.
pub(crate) fn declared<'a>(
    named: &mut impl Declaring,
    what: &'a ast::ObjectRef,
    rule: &'a ast::CombatRule,
) -> Result<(&'a ast::ObjectRef, Vec<CombatRule>), Failure> {
    use ast::CombatRule as C;
    use ast::CombatRuleBlockerFilterMode as Mode;
    let class = matches!(what, ast::ObjectRef::Each(_) | ast::ObjectRef::All(_));
    let said = match rule {
        // CR 508.1d, 509.1c: each printed rule counts on its own.
        C::AllOf(all) => {
            let mut said = vec![];
            for part in &all.rules {
                if combat_condition(part) != (None, None) {
                    return Err(named.gap("all-of:condition"));
                }
                let (on, rules) = declared(named, what, part)?;
                if !std::ptr::eq(on, what) {
                    return Err(named.gap("all-of:subject"));
                }
                said.extend(rules);
            }
            return Ok((what, said));
        }
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.when_attacking.is_none() =>
        {
            let other = match x.defender.as_deref() {
                None => CombatOther::Any,
                Some(ast::CombatDefender::Player(p)) => CombatOther::player(named.player(&p.who)?),
                Some(ast::CombatDefender::PlayerOtherThan(p)) => {
                    CombatOther::player(PlayerExpr::each_other_than(named.player(&p.who)?))
                }
                Some(_) => return Err(named.gap("attack-requirement:defender")),
            };
            CombatRule::must(CombatAct::Attack, other)
        }
        // CR 509.1c: "all creatures able to block it do so" is one
        // requirement for each of those creatures, read from the attacker.
        C::BlockRequirement(x) => match x.attackers.as_deref() {
            None => CombatRule::must(CombatAct::Block, CombatOther::Any),
            Some(attacker) if class => {
                let filter = declared_creatures(named, what)?;
                let other = if filter == Pred::creature() {
                    CombatOther::Any
                } else {
                    CombatOther::Creatures {
                        filter,
                        except: false,
                    }
                };
                let rule = CombatRule::Declare {
                    act: CombatAct::BeBlocked,
                    other,
                    says: CombatSays::Must {
                        wanted: CombatWanted::Every,
                    },
                };
                return Ok((attacker, vec![rule]));
            }
            Some(attacker) => CombatRule::must(
                CombatAct::Block,
                CombatOther::Creature {
                    object: named.creature(attacker)?,
                },
            ),
        },
        C::BlockedRequirement(x) => {
            let wanted = match x.count.as_deref() {
                None => CombatWanted::One,
                Some(count) if count.op == ast::ComparisonOp::Eq => CombatWanted::Exactly {
                    creatures: number(named, &count.value, "blocked-requirement:count")?,
                },
                Some(count) if count.op == ast::ComparisonOp::Ge => CombatWanted::AtLeast {
                    creatures: number(named, &count.value, "blocked-requirement:count")?,
                },
                Some(_) => return Err(named.gap("blocked-requirement:count")),
            };
            let other = match x.blockers.as_deref() {
                Some(blockers) => CombatOther::Creatures {
                    filter: declared_creatures(named, blockers)?,
                    except: false,
                },
                None => CombatOther::Any,
            };
            CombatRule::Declare {
                act: CombatAct::BeBlocked,
                other,
                says: CombatSays::Must { wanted },
            }
        }
        C::AloneRestriction(x) if x.mode == Mode::Exclude => {
            CombatRule::any(declaring(x.action), CombatSays::Company { others: 1 })
        }
        C::DeclaredWith(x)
            if x.others.types.as_deref() == Some(&["creature".to_owned()])
                && x.others.other == Some(true)
                && present_fields(&x.others).len() == 2 =>
        {
            let others = number(named, &x.minimum, "declared-with:minimum")?;
            CombatRule::any(declaring(x.action), CombatSays::Company { others })
        }
        C::BlockCapacity(x) => {
            use ast::CombatRuleBlockCapacityCapacity as Capacity;
            let creatures = match x.capacity.as_ref() {
                Capacity::Additional(extra) => {
                    Some(number(named, &extra.additional, "block-capacity:amount")?)
                }
                Capacity::Maximum(maximum)
                    if matches!(
                        maximum.maximum.as_ref(),
                        ast::LandPlayAllowanceAdditional::Unlimited
                    ) =>
                {
                    None
                }
                _ => return Err(named.gap("block-capacity:maximum")),
            };
            CombatRule::any(CombatAct::Block, CombatSays::More { creatures })
        }
        C::DamageAssignmentValue(x)
            if x.value == ast::CombatRuleDamageAssignmentValueValue::Toughness =>
        {
            CombatRule::Assign {
                damage: DamageAssignment::WithToughness,
            }
        }
        C::AssignsNoCombatDamage(_) => CombatRule::Assign {
            damage: DamageAssignment::Nothing,
        },
        C::AsThough(x)
            if x.attackers.is_none()
                && let Some(obstacle) = obstacle_to_attack(x) =>
        {
            CombatRule::Declare {
                act: CombatAct::Attack,
                other: match x.defenders.as_deref() {
                    None => CombatOther::Any,
                    Some(defenders) => attack_defenders(named, defenders)?,
                },
                says: CombatSays::Despite { obstacle },
            }
        }
        C::AsThough(x) if x.defenders.is_none() => {
            use ast::CombatPretenseKeywordOf::{AffectedCreature, BlockedCreature};
            use ast::CombatPretenseKeywordPretend::{HasKeyword, LacksKeyword};
            use ast::CombatRuleAsThoughAction as Action;
            use mtg_contracts::KeywordAbility as K;
            let obstacle = match (x.action, &*x.pretense) {
                (Action::Block, ast::CombatPretense::Untapped(_)) if x.attackers.is_none() => {
                    CombatObstacle::Tapped
                }
                (Action::Block, ast::CombatPretense::Keyword(p)) => match (p.pretend, p.of) {
                    (HasKeyword, AffectedCreature) if bare_keyword(&p.keyword, "reach") => {
                        CombatObstacle::Reach
                    }
                    (HasKeyword, AffectedCreature) | (LacksKeyword, BlockedCreature)
                        if bare_keyword(&p.keyword, "shadow") =>
                    {
                        CombatObstacle::Shadow
                    }
                    _ => return Err(named.gap("block:as-though")),
                },
                (Action::BeBlocked, ast::CombatPretense::Keyword(p))
                    if x.attackers.is_none()
                        && p.pretend == LacksKeyword
                        && p.of == AffectedCreature
                        && p.keyword.keyword == "landwalk" =>
                {
                    let keyword = match crate::compose::keywords::parameters(&p.keyword).as_slice()
                    {
                        [] => K::Landwalk,
                        ["filter"] => crate::compose::keywords::named(&p.keyword)
                            .filter(|k| k.basic_landwalk_type().is_some())
                            .ok_or_else(|| named.gap("block:landwalk"))?,
                        _ => return Err(named.gap("block:landwalk")),
                    };
                    CombatObstacle::Landwalk { keyword }
                }
                _ => return Err(named.gap("as-though")),
            };
            CombatRule::Declare {
                act: if x.action == Action::Block {
                    CombatAct::Block
                } else {
                    CombatAct::BeBlocked
                },
                other: match x.attackers.as_deref() {
                    None => CombatOther::Any,
                    Some(what) => CombatOther::Creatures {
                        filter: declared_creatures(named, what)?,
                        except: false,
                    },
                },
                says: CombatSays::Despite { obstacle },
            }
        }
        C::BlockerFilter(x) => cant_pair(
            CombatAct::BeBlocked,
            declared_creatures(named, &x.blockers)?,
            x.mode == Mode::Only,
        ),
        C::BlockingFilter(x) => match &*x.attackers {
            attackers @ (ast::ObjectRef::Each(_) | ast::ObjectRef::All(_)) => cant_pair(
                CombatAct::Block,
                declared_creatures(named, attackers)?,
                x.mode == Mode::Only,
            ),
            attacker if x.mode == Mode::Exclude => CombatRule::Declare {
                act: CombatAct::Block,
                other: CombatOther::Creature {
                    object: named.creature(attacker)?,
                },
                says: CombatSays::Cant,
            },
            _ => return Err(named.gap("blocking-filter:only")),
        },
        C::BlockerCount(x) => {
            let n = number(named, &x.comparison.value, "blocker-count:amount")?;
            // "can't be blocked by more than N" and "except by N or more".
            let (least, most) = match (x.mode, x.comparison.op) {
                (Mode::Exclude, ast::ComparisonOp::Gt) => (None, Some(n)),
                (Mode::Only, ast::ComparisonOp::Ge) if n >= 2 => (Some(n), None),
                _ => return Err(named.gap("blocker-count:comparison")),
            };
            CombatRule::any(CombatAct::BeBlocked, CombatSays::Count { least, most })
        }
        C::AttackRestriction(x) => CombatRule::Declare {
            act: CombatAct::Attack,
            other: attack_defenders(named, &x.defenders)?,
            says: CombatSays::Cant,
        },
        C::DeclarationCost(x) => return Ok((what, declaration_cost(named, what, x)?)),
        other => return Err(named.gap(&variant(other))),
    };
    Ok((what, vec![said]))
}

/// CR 201.5: the text names the object it is on.
pub(super) fn names_itself(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    )
}

/// CR 508.1h, 509.1d: the player declaring the affected creatures pays
/// once per creature. The payer and any explicit count read the same
/// declaration. A printed X is the announced one or has its own binding
/// (CR 107.3).
pub(crate) fn declaration_cost(
    named: &mut impl Declaring,
    what: &ast::ObjectRef,
    x: &ast::CombatRuleDeclarationCost,
) -> Result<Vec<CombatRule>, Failure> {
    use ast::CombatRuleDeclarationCostAction as Action;
    use ast::CombatRuleDeclarationCostScope as Per;
    let ast::CombatRuleDeclarationCost {
        condition: None,
        condition_kind: None,
        action,
        who,
        costs,
        scope,
        multiplier,
        defenders,
        attackers: None,
        bindings,
    } = x
    else {
        return Err(named.gap("declaration-cost:shape"));
    };
    let acts: &[CombatAct] = match action {
        Action::Attack => &[CombatAct::Attack],
        Action::Block => &[CombatAct::Block],
        Action::AttackOrBlock => &[CombatAct::Attack, CombatAct::Block],
    };
    let other = match defenders.as_deref() {
        None => CombatOther::Any,
        Some(defenders) if acts == [CombatAct::Attack] => {
            declaration_defenders(named, defenders, false)?
        }
        Some(_) => return Err(named.gap("declaration-cost:shape")),
    };
    // Read from the node: the account that certifies this rule asks before
    // the sentence's references are resolved.
    let own = names_itself(what);
    let class = matches!(what, ast::ObjectRef::Each(_) | ast::ObjectRef::All(_));
    // CR 508.1h, 509.1d: a creature is declared by its controller.
    let payer = match &**who {
        ast::PlayerRef::You(_) => own,
        ast::PlayerRef::Controller(of) => match &*of.of {
            ast::ObjectRef::Them(_) => class,
            ast::ObjectRef::It(_) => !class,
            _ => false,
        },
        _ => false,
    };
    if !payer {
        return Err(named.gap("declaration-cost:payer"));
    }
    let each = match (scope, multiplier.as_deref()) {
        (Per::EachAffectedCreature, each) => each,
        // "for each creature they control that's attacking you": the count
        // of the affected creatures in that same declaration.
        (Per::Declaration, Some(ast::Amount::Count(count)))
            if declared_creatures(named, what)? == Pred::creature()
                && counts_declared(named, &count.of, acts, &other)? =>
        {
            None
        }
        _ => return Err(named.gap("declaration-cost:scope")),
    };
    let [ast::Cost::Mana(cost)] = costs.as_slice() else {
        return Err(named.gap("declaration-cost:cost"));
    };
    if cost.multiplier.is_some()
        || cost.symbols.is_empty()
        || cost.symbols.iter().any(|s| s.contains(['{', '}']))
    {
        return Err(named.gap("declaration-cost:cost"));
    }
    let x = match (cost.symbols.as_slice(), bindings.as_deref()) {
        ([x], Some([binding])) if x == "X" => Some(named.cost(&binding.value, own)?),
        ([x], None) if x == "X" => Some(named.x()?),
        (_, None) => None,
        _ => return Err(named.gap("declaration-cost:symbols")),
    };
    let (mana, hybrid_mana, multiplier) = match (x, each) {
        (Some(_), Some(_)) => return Err(named.gap("declaration-cost:scope")),
        (Some(x), None) => {
            let one = ManaCost::new(1, vec![]);
            (one, vec![], Some(x))
        }
        (None, each) => {
            let parsed = crate::ingest::activation_mana(&cost.symbols, "static")
                .ok()
                .filter(|parsed| parsed.xs == 0 && parsed.hybrid.iter().all(|s| s.is_phyrexian()))
                .ok_or_else(|| named.gap("declaration-cost:symbols"))?;
            let each = each.map(|each| named.cost(each, own)).transpose()?;
            (parsed.base, parsed.hybrid, each)
        }
    };
    let price = |act: &CombatAct| CombatRule::Declare {
        act: *act,
        other: other.clone(),
        says: CombatSays::Price {
            mana: mana.clone(),
            hybrid_mana: hybrid_mana.clone(),
            multiplier: multiplier.clone(),
        },
    };
    Ok(acts.iter().map(price).collect())
}

/// "each creature they control that's attacking you", "each blocking
/// creature they control".
fn counts_declared(
    named: &mut impl Declaring,
    filter: &ast::ObjectFilter,
    acts: &[CombatAct],
    other: &CombatOther,
) -> Result<bool, Failure> {
    let theirs = filter.types.as_deref() == Some(&["creature".to_owned()])
        && matches!(
            filter.controlled_by.as_deref(),
            Some(ast::PlayerRef::They(_))
        )
        && present_fields(filter).len() == 3;
    if !theirs {
        return Ok(false);
    }
    Ok(
        match (acts, filter.attacking.as_deref(), filter.status.as_deref()) {
            ([CombatAct::Attack], Some(defenders), None) => {
                declaration_defenders(named, defenders, true)? == *other
            }
            ([act], None, Some([status])) => {
                let declared = match act {
                    CombatAct::Attack => "attacking",
                    _ => "blocking",
                };
                *other == CombatOther::Any && status == declared
            }
            _ => false,
        },
    )
}

/// CR 508.1c-d, 509.1b: what a sentence about players says of each one's
/// declaration ("no more than N creatures can attack [you] each combat",
/// "each opponent can't block with more than N creatures"). "You" names the
/// controller alone (CR 802.3a); other shapes refuse by name.
pub(crate) fn declared_by_players(
    named: &mut impl Declaring,
    rule: &ast::PlayerCombatRule,
) -> Result<CombatRule, Failure> {
    use ast::PlayerCombatRule as R;
    let mut attacked = |defenders: Option<&[ast::CombatDefender]>, counted| match defenders {
        None => Ok(CombatOther::Any),
        Some(defenders) => declaration_defenders(named, defenders, counted)
            .ok()
            .filter(|other| !matches!(other, CombatOther::Defender { player: None, .. }))
            .ok_or_else(|| named.gap("player:defenders")),
    };
    let together = |act, other, most, wanted| CombatRule::Declare {
        act,
        other,
        says: CombatSays::Together { most, wanted },
    };
    Ok(match rule {
        R::AttackLimit(limit) => {
            let other = attacked(limit.defenders.as_deref(), false)?;
            let most = number(named, &limit.maximum, "player:maximum")?;
            if matches!(
                other,
                CombatOther::Defender {
                    walkers_of: Some(_),
                    ..
                }
            ) {
                return Err(named.gap("player:defenders"));
            }
            together(CombatAct::Attack, other, Some(most), false)
        }
        R::BlockLimit(limit) => {
            let most = number(named, &limit.maximum, "player:maximum")?;
            together(CombatAct::Block, CombatOther::Any, Some(most), false)
        }
        // CR 508.1d: "each opponent must attack with at least one creature
        // each combat if able" asks it of each such player's declaration.
        R::AttackRequirement(required) => {
            if required.minimum != 1 {
                return Err(named.gap("player:attack-requirement:minimum"));
            }
            let other = attacked(required.defenders.as_deref(), true)?;
            together(CombatAct::Attack, other, None, true)
        }
        R::AttackRestriction(x) => CombatRule::Declare {
            act: CombatAct::Attack,
            other: attacked(Some(&x.defenders), false)?,
            says: CombatSays::Cant,
        },
        // "May attack only the next player in the chosen direction": no seat order compiles.
        R::AttackOnly(_) => return Err(named.gap("player:seat-direction")),
    })
}

/// The creatures each of `who` could declare.
pub(crate) fn creatures_of(who: PlayerExpr) -> Pred {
    let mut creatures = Pred::creature();
    if who != PlayerExpr::EachPlayer {
        creatures.0.push(kir::Atom::ControlledBy { player: who });
    }
    creatures
}

fn declaring(action: ast::CombatRuleDeclaredWithAction) -> CombatAct {
    match action {
        ast::CombatRuleDeclaredWithAction::Attack => CombatAct::Attack,
        ast::CombatRuleDeclaredWithAction::Block => CombatAct::Block,
    }
}

/// A printed number of creatures, at least one.
fn number(named: &impl Declaring, amount: &ast::Amount, detail: &str) -> Result<u32, Failure> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value).ok().filter(|n| *n >= 1),
        _ => None,
    }
    .ok_or_else(|| named.gap(detail))
}

/// CR 508.1b: "you" alone, or "you or planeswalkers you control"; player
/// and planeswalker defenders are distinct.
pub(crate) fn attack_defenders(
    named: &mut impl Declaring,
    defenders: &[ast::CombatDefender],
) -> Result<CombatOther, Failure> {
    let other = declaration_defenders(named, defenders, false)?;
    if matches!(other, CombatOther::Defender { player: None, .. }) {
        return Err(named.gap("defender"));
    }
    Ok(other)
}

/// CR 508.1b: a count of creatures attacking "a planeswalker" uses a
/// singular destination for the same class the restriction names.
pub(crate) fn declaration_defenders(
    named: &mut impl Declaring,
    defenders: &[ast::CombatDefender],
    counted: bool,
) -> Result<CombatOther, Failure> {
    let (mut attacked, mut walkers_of) = (None, None);
    for defender in defenders {
        match defender {
            ast::CombatDefender::Player(p) if attacked.is_none() => {
                attacked = Some(named.player(&p.who)?);
            }
            ast::CombatDefender::Object(o) if walkers_of.is_none() => {
                let filter = match &*o.what {
                    ast::ObjectRef::Each(each) => &each.filter,
                    ast::ObjectRef::Filter(one)
                        if counted
                            && one.up_to.is_none()
                            && one.random.is_none()
                            && one.group_constraints.is_none()
                            && matches!(&*one.count, ast::Amount::Fixed(n) if n.value == 1) =>
                    {
                        &one.filter
                    }
                    _ => return Err(named.gap("defender")),
                };
                if filter.types.as_deref() != Some(&["planeswalker".to_owned()])
                    || present_fields(filter).len() != 2
                {
                    return Err(named.gap("defender"));
                }
                walkers_of = Some(match filter.control {
                    Some(ast::ObjectFilterControl::You) => named.place().you(),
                    Some(ast::ObjectFilterControl::Opponent) => {
                        PlayerExpr::each_other_than(named.place().you())
                    }
                    _ => return Err(named.gap("defender")),
                });
            }
            _ => return Err(named.gap("defender")),
        }
    }
    if defenders.is_empty() {
        return Err(named.gap("defender"));
    }
    Ok(CombatOther::Defender {
        player: attacked,
        walkers_of,
    })
}

/// CR 509.1b: `act` is forbidden with creatures matching `filter` or, with
/// `except`, with all others.
pub(crate) fn cant_pair(act: CombatAct, filter: Pred, except: bool) -> CombatRule {
    CombatRule::Declare {
        act,
        other: CombatOther::Creatures { filter, except },
        says: CombatSays::Cant,
    }
}

/// The creatures a combat sentence describes ("Walls", "creatures with
/// flying"), read at each declaration after every layer (CR 613.11).
pub(crate) fn declared_creatures(
    named: &mut impl Declaring,
    what: &ast::ObjectRef,
) -> Result<Pred, Failure> {
    let filter = match what {
        ast::ObjectRef::Each(x) => &x.filter,
        ast::ObjectRef::All(x) => &x.filter,
        other => return Err(named.gap(&format!("set:{}", variant(other)))),
    };
    if ambiguous_nouns(filter) {
        return Err(named.gap("set:ambiguous_nouns"));
    }
    let place = named.place();
    let rule = Printed::rule().lasting_if(place.lasting());
    let read = match place.vars() {
        Some(vars) => rule.naming(vars),
        None => rule,
    }
    .describe(filter, Thing::Permanent);
    drop(place);
    read.map_err(|e| named.gap(&format!("set:{}", e.reason)))
}

/// CR 302.6, 609.4, 702.3b, 702.10b: what "can attack as though it had
/// haste" or "didn't have defender" disregards.
fn obstacle_to_attack(x: &ast::CombatRuleAsThough) -> Option<CombatObstacle> {
    use ast::CombatPretenseKeywordPretend::{HasKeyword, LacksKeyword};
    let ast::CombatPretense::Keyword(p) = &*x.pretense else {
        return None;
    };
    if x.action != ast::CombatRuleAsThoughAction::Attack
        || p.of != ast::CombatPretenseKeywordOf::AffectedCreature
    {
        return None;
    }
    match p.pretend {
        LacksKeyword if bare_keyword(&p.keyword, "defender") => Some(CombatObstacle::Defender),
        HasKeyword if bare_keyword(&p.keyword, "haste") => Some(CombatObstacle::SummoningSickness),
        _ => None,
    }
}
