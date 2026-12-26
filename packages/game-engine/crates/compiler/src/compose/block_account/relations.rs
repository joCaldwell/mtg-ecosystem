//! Relation words, pregame scopes and keyword-cost classification.
use super::*;

/// What a relation word names, by the field that prints it.
#[derive(Clone, Copy)]
pub(super) enum Relation {
    /// "You"/"your": the block's controller.
    Controller,
    /// CR 102.2, 102.3: the block controller's opponents or the other
    /// players.
    Derived(PlayerRelation),
    /// CR 109.5: a zone owner printed "their", named by its instruction's
    /// subject.
    Their,
    /// "Its owner's" library or hand.
    ZoneOwner,
    /// The moved object's owner, accounted with its instruction.
    MovedOwner,
    /// CR 603.2, 608.2h: "that player", the one player the block named.
    ThatPlayer,
    /// Another player this account does not prove.
    Other,
    Unrelated,
}

/// A block that functions before the game begins.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pregame {
    No,
    /// An opening-hand reveal, whose delayed trigger may name the game's
    /// first turn (CR 103.6b).
    OpeningHand,
    /// CR 903.3a, 113.6n: commander permission or a named copy limit.
    DeckConstruction,
}

pub(super) fn relation(field: &str, word: &str, pregame: Pregame) -> Relation {
    match (field, word) {
        ("turn", "first") if pregame == Pregame::OpeningHand => Relation::Unrelated,
        ("during", "deck-construction") if pregame == Pregame::DeckConstruction => {
            Relation::Unrelated
        }
        ("control" | "controller" | "own", "you")
        | ("during" | "owner" | "turn" | "whose", "your") => Relation::Controller,
        ("owner", "its-owner") => Relation::ZoneOwner,
        ("to" | "controller", "owner") => Relation::MovedOwner,
        ("control" | "turn", "opponent")
        | ("owner", "an-opponent")
        | ("during" | "owner" | "whose", "each-opponent") => {
            Relation::Derived(PlayerRelation::Opponents)
        }
        ("control" | "own", "not-you") => Relation::Derived(PlayerRelation::OtherPlayers),
        ("owner", "their") => Relation::Their,
        ("control" | "owner", "that-player") => Relation::ThatPlayer,
        // Words of these fields that name no player of the block: this
        // turn, the next or an added turn, any or every player's, a damage recipient,
        // the day or night it becomes.
        // A prohibition's "during [whose] [next] turn" names its player in
        // `whose`, which this account reads.
        (
            "during",
            "any" | "this-combat" | "this-turn" | "this-game" | "last-turn" | "own-last-turn"
            | "own-cast" | "own-entry" | "object-lifetime" | "turn" | "next-turn",
        )
        // CR 500.1: a step or phase of the turn.
        | (
            "during",
            "combat" | "declare-attackers" | "declare-blockers" | "end-step" | "this-step"
            | "upkeep",
        )
        | ("owner", "all-opponents" | "all-players" | "any" | "any-single" | "each-player")
        | (
            "to",
            "attacked" | "any" | "any-target" | "day" | "each" | "night" | "object" | "player"
            | "your" | "their" | "divided",
        )
        | ("turn", "current" | "next" | "that")
        | ("whose", "each-player") => Relation::Unrelated,
        // Any other word of a relation field names a player the account
        // does not prove.
        (
            "battlefieldController"
            | "control"
            | "controller"
            | "during"
            | "own"
            | "owner"
            | "to"
            | "turn"
            | "whose",
            _,
        ) => Relation::Other,
        // Other fields' words are typed tags and characteristics, which the
        // walker's typed arms and the lowerers read.
        _ => Relation::Unrelated,
    }
}

/// Who a keyword's printed cost belongs to.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum KeywordCost {
    /// CR 702: a keyword that is an activated or triggered ability.
    Ability,
    /// A cost paid by a player other than the ability's controller.
    Payer(You),
    /// A static keyword.
    Static,
    /// CR 702.21a: ward is a triggered ability ("you" is its controller)
    /// whose cost the player whose spell or ability targets the permanent
    /// pays.
    Ward,
}

pub(super) fn keyword_cost(keyword: &str) -> KeywordCost {
    match keyword {
        "aura swap" | "commander ninjutsu" | "craft" | "cumulative upkeep" | "cycling" | "echo"
        | "embalm" | "encore" | "equip" | "eternalize" | "fortify" | "level up" | "ninjutsu"
        | "outlast" | "reconfigure" | "recover" | "reinforce" | "scavenge" | "transfigure"
        | "transmute" | "typecycling" | "unearth" => KeywordCost::Ability,
        // CR 601.2b, 601.2f-h: the player casting the card pays an
        // alternative or additional cost a keyword prints (CR 702.35a,
        // 702.94a: the owner casting a madness or miracle card).
        "buyback" | "dash" | "entwine" | "escalate" | "escape" | "evoke" | "flashback"
        | "foretell" | "kicker" | "madness" | "miracle" | "multikicker" | "mutate" | "bestow"
        | "offspring" | "overload" | "replicate" | "spectacle" | "squad" | "disturb" | "prowl"
        | "surge" | "freerunning" | "blitz" | "warp" | "web-slinging" | "sneak" | "mayhem"
        | "emerge" | "harmonize" | "impending" | "awaken" | "cleave" | "prototype" => {
            KeywordCost::Payer(ControllerRole::ProspectiveCaster)
        }
        // CR 116.2c, 702.37c: turning a face-down permanent up is the
        // special-action player's.
        // CR 702.62a: suspend's exile cost too.
        // CR 116.2k, 702.170a: and plot's.
        "disguise" | "megamorph" | "morph" | "plot" | "suspend" => {
            KeywordCost::Payer(ControllerRole::SpecialActionPlayer)
        }
        // CR 702.21a: ward's cost is paid by the player whose spell or
        // ability targets the permanent.
        "ward" => KeywordCost::Ward,
        _ => KeywordCost::Static,
    }
}

/// CR 107.3a: the keywords of this ability whose own price has an X.
pub(super) fn keywords_printing_x(
    ability: &ast::Ability,
) -> impl Iterator<Item = &ast::KeywordInstance> {
    let keywords = match ability {
        ast::Ability::Keywords(block) => &block.keywords[..],
        _ => &[],
    };
    keywords.iter().filter(|one| {
        let costs = one.cost.as_deref().unwrap_or_default();
        costs.iter().any(super::super::costs::prints_x)
    })
}

/// CR 107.3a, 601.2b: a keyword of this ability has the player casting the
/// card announce an X.
pub(super) fn cast_keyword_x(ability: &ast::Ability) -> bool {
    keywords_printing_x(ability).any(|one| {
        keyword_cost(&one.keyword) == KeywordCost::Payer(ControllerRole::ProspectiveCaster)
    })
}

impl Walker<'_> {
    /// A relation word at `path`, printed in `field`.
    pub(super) fn word(&mut self, path: &str, field: &str, word: &str, you: You) -> Proof<()> {
        // CR 400.3: a return cost's "to its owner's hand" is fixed by the
        // typed cost and names no player of the block.
        if matches!((field, word), ("to", "hand") | ("owner", "owner"))
            && path.rsplit_once('/').is_some_and(|(cost, _)| {
                matches!(self.paths.cost(cost), Some(ast::Cost::Return(_)))
            })
        {
            return Ok(());
        }
        // CR 502.3: "its controller's untap step" is fixed by the typed
        // untap-step static or effect and names no player of the block.
        if (field, word) == ("owner", "each-affected-objects-controller")
            && path.strip_suffix("/step/owner").is_some_and(|effect| {
                matches!(
                    self.paths.effect(effect),
                    Some(ast::Effect::UntapStepSuppression(_))
                ) || self.tree.nodes(effect).any(|node| {
                    matches!(
                        node,
                        ast::AbilityNode::StaticEffect(ast::StaticEffect::UntapStepSuppression(_))
                    )
                })
            })
        {
            return Ok(());
        }
        // CR 610.3c: both words are fixed by the typed ExileUntil return.
        if matches!(
            (field, word),
            ("to", "previous-zone") | ("battlefieldController", "owner")
        ) && path.rsplit_once("/return/").is_some_and(|(effect, _)| {
            matches!(self.paths.effect(effect), Some(ast::Effect::ExileUntil(_)))
        }) {
            return Ok(());
        }
        match relation(field, word, self.pregame) {
            Relation::Controller => {
                let you = controller(you);
                self.refer(path.to_owned(), you);
            }
            Relation::Derived(relation) => {
                let of = controller(you);
                self.derive(path.to_owned(), relation, of);
            }
            // CR 608.2c: "each player who searched their library" is each
            // one's own.
            Relation::Their if path.ends_with("/filter/happened/0/zone/owner") => {
                self.evaluated(path.to_owned());
            }
            Relation::Their => self.player_anaphor(path, Pronoun::Personal),
            Relation::ThatPlayer => self.player_anaphor(path, Pronoun::Demonstrative),
            // The library or hand of the moved object's owner.
            Relation::ZoneOwner
                if path.ends_with("/to/owner") || path.ends_with("/library/owner") => {}
            Relation::MovedOwner | Relation::Unrelated => {}
            Relation::ZoneOwner | Relation::Other => {
                return Err(Decline(format!("relation:{field}={word}")));
            }
        }
        Ok(())
    }
}
