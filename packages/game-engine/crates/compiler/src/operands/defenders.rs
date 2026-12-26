//! Whom an attacking creature is said to attack (CR 508.1b).
use super::*;

/// CR 508.1b: a single planeswalker with only a controller qualifier.
pub(crate) fn attacked_planeswalker(
    what: &ast::ObjectRef,
    you: &PlayerExpr,
    player: Option<&PlayerExpr>,
    error: impl Fn(&str) -> Failure,
) -> Result<PlayerExpr, Failure> {
    planeswalker_controller(one_filter(what), you, player, error)
}

/// "Or a planeswalker they control": `player` is whom the same words named
/// before it.
fn planeswalker_controller(
    filter: Option<&ast::ObjectFilter>,
    you: &PlayerExpr,
    player: Option<&PlayerExpr>,
    error: impl Fn(&str) -> Failure,
) -> Result<PlayerExpr, Failure> {
    let reject = || error("");
    let filter = filter.ok_or_else(reject)?;
    let types = filter.types.as_deref().ok_or_else(reject)?;
    if types.iter().any(|kind| kind == "battle") {
        return Err(error(":battle"));
    }
    if types != ["planeswalker"]
        || !matches!(
            present_fields(filter).as_slice(),
            ["types"] | ["types", "control"] | ["types", "controlled_by"]
        )
    {
        return Err(reject());
    }
    if let Some(who) = filter.controlled_by.as_deref() {
        return match (who, player) {
            (ast::PlayerRef::They(_), Some(player)) => Ok(player.clone()),
            _ => Err(reject()),
        };
    }
    match filter.control {
        None => Ok(PlayerExpr::EachPlayer),
        Some(ast::ObjectFilterControl::You) => Ok(you.clone()),
        Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou) => {
            Ok(PlayerExpr::opponents_of(you.clone()))
        }
        _ => Err(reject()),
    }
}

/// CR 506.2, 508.1b: board and target filters, and a condition on declared
/// attackers, read the same alternatives relative to the controller of the
/// spell or ability.
pub(crate) fn attacked_player(
    defenders: &[ast::CombatDefender],
    you: &PlayerExpr,
) -> Result<kir::AttackDefenderTest, Failure> {
    use ast::CombatDefender::{Object, Player};
    let reject = |detail: &str| operand("filter", format!("attacking:{detail}"));
    let (defender, object) = match defenders {
        [Player(player)] => (player, None),
        [Player(player), Object(object)] | [Object(object), Player(player)] => {
            (player, Some(object))
        }
        _ => return Err(reject("defenders")),
    };
    let who = (players(&defender.who, &mut Printed::by(you.clone()))?.any())
        .ok_or_else(|| reject("player"))?;
    let planeswalker_controller = (object.map(|object| {
        // CR 508.1b: each creature attacks one of them, so "planeswalkers
        // you control" is "a planeswalker you control".
        let filter = match &*object.what {
            ast::ObjectRef::Each(each) => Some(&*each.filter),
            what => one_filter(what),
        };
        planeswalker_controller(filter, you, Some(&who), |suffix| {
            reject(&format!("object{suffix}"))
        })
    }))
    .transpose()?;
    let test = kir::AttackDefenderTest {
        player: Some(kir::AttackPlayerTest::Player { who }),
        planeswalker_controller,
    };
    if !test.filter_readable() {
        return Err(reject("binding"));
    }
    Ok(test)
}
