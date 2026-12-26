//! CR 118.8-9, 601.2b: the order of a face's cast options and the keys its
//! own conditions name them by. A condition can be printed above the cost it
//! reads, so the keys come from the face's typed blocks, before any lowers.
use super::*;
use std::cell::RefCell;

/// An option's place in the order [`CastOptionKey`] states, its keyword, and
/// whether it is paid to cast the spell as though it had flash.
type Place = (u8, Option<CastKeyword>, bool);

thread_local! {
    static FACE: RefCell<Vec<Place>> = const { RefCell::new(vec![]) };
    /// What the face's optional behold cost asks for.
    static BEHELD: RefCell<Option<ast::ObjectFilter>> = const { RefCell::new(None) };
    /// CR 702.33b: the costs of the face's "Kicker [A] and/or [B]".
    static KICKERS: RefCell<Vec<Vec<ast::Cost>>> = const { RefCell::new(vec![]) };
}

/// Restores the enclosing face's options when a face is done.
pub(super) struct Face(Vec<Place>, Option<ast::ObjectFilter>, Vec<Vec<ast::Cost>>);

impl Drop for Face {
    fn drop(&mut self) {
        FACE.set(std::mem::take(&mut self.0));
        BEHELD.set(self.1.take());
        KICKERS.set(std::mem::take(&mut self.2));
    }
}

/// Reads the options the face's blocks print.
pub(super) fn install(blocks: &[ast::Ability]) -> Face {
    let mut places: Vec<Place> = blocks
        .iter()
        .flat_map(|block| match block {
            ast::Ability::Keywords(listed) => listed
                .keywords
                .iter()
                .flat_map(|one| {
                    let times = one.additional_costs.as_ref().map_or(1, Vec::len);
                    // CR 702.187c: a land's mayhem has no cost and is no option.
                    let place = keyword_place(&one.keyword)
                        .filter(|_| one.keyword != "mayhem" || one.cost.is_some());
                    std::iter::repeat_n(place, times).flatten()
                })
                .collect(),
            ast::Ability::AdditionalCost(cost) => match cost.costs.as_slice() {
                [ast::Cost::Choice(_)] => vec![(2, None, false)],
                costs => vec![match cost.optional {
                    Some(_) => (0, named(costs), false),
                    None => (1, None, false),
                }],
            },
            ast::Ability::Static(printed) => printed_alternative::declared(&printed.effect)
                .map(|(extra, flash)| (if extra { 0 } else { 3 }, None, flash))
                .into_iter()
                .collect(),
            _ => vec![],
        })
        .collect();
    places.sort_by_key(|place| place.0);
    let beheld = blocks.iter().find_map(|block| match block {
        ast::Ability::AdditionalCost(cost) if cost.optional.is_some() => {
            match cost.costs.as_slice() {
                [ast::Cost::Behold(behold)] => Some((*behold.quality).clone()),
                _ => None,
            }
        }
        _ => None,
    });
    let kickers = blocks.iter().find_map(|block| match block {
        ast::Ability::Keywords(listed) => {
            (listed.keywords.iter()).find_map(|one| one.additional_costs.clone())
        }
        _ => None,
    });
    Face(
        FACE.replace(places),
        BEHELD.replace(beheld),
        KICKERS.replace(kickers.unwrap_or_default()),
    )
}

/// CR 701.4a, 701.59a: the keyword action that is an optional cost, which the
/// card asks about by name.
pub(super) fn named(costs: &[ast::Cost]) -> Option<CastKeyword> {
    match costs {
        [ast::Cost::CollectEvidence(_)] => Some(CastKeyword::CollectEvidence),
        [ast::Cost::Behold(_)] => Some(CastKeyword::Behold),
        _ => None,
    }
}

/// CR 607.2i: a linked condition names the option on this face.
pub(super) fn linked(keyword: ast::LinkedChoiceKeyword) -> Option<CastKeyword> {
    match keyword {
        ast::LinkedChoiceKeyword::CollectEvidence => Some(CastKeyword::CollectEvidence),
        _ => keyword_place(keyword.as_str())?.1,
    }
}

fn keyword_place(name: &str) -> Option<Place> {
    use CastKeyword as K;
    let (group, keyword) = match name {
        "kicker" | "multikicker" => (0, K::Kicker),
        "buyback" => (0, K::Buyback),
        "squad" => (0, K::Squad),
        "replicate" => (0, K::Replicate),
        "casualty" => (0, K::Casualty),
        "bargain" => (0, K::Bargain),
        "teamwork" => (0, K::Teamwork),
        "conspire" => (0, K::Conspire),
        "gift" => (0, K::Gift),
        "offspring" => (0, K::Offspring),
        "evoke" => (3, K::Evoke),
        "dash" => (3, K::Dash),
        "overload" => (3, K::Overload),
        "mutate" => (3, K::Mutate),
        "bestow" => (3, K::Bestow),
        "impending" => (3, K::Impending),
        "awaken" => (3, K::Awaken),
        "cleave" => (3, K::Cleave),
        "spectacle" => (3, K::Spectacle),
        "prowl" => (3, K::Prowl),
        "surge" => (3, K::Surge),
        "freerunning" => (3, K::Freerunning),
        "blitz" => (3, K::Blitz),
        "warp" => (3, K::Warp),
        "web-slinging" => (3, K::WebSlinging),
        "sneak" => (3, K::Sneak),
        "emerge" => (3, K::Emerge),
        "mayhem" => (4, K::Mayhem),
        "disturb" => (4, K::Disturb),
        "flashback" => (4, K::Flashback),
        "harmonize" => (4, K::Harmonize),
        "jump-start" => (4, K::JumpStart),
        "retrace" => (4, K::Retrace),
        "escape" => (4, K::Escape),
        "foretell" => (4, K::Foretell),
        _ => return None,
    };
    Some((group, Some(keyword), false))
}

fn place(option: &CastOption) -> Place {
    let group = if option.optional() {
        0
    } else if option.required() {
        1
    } else if option.choice() {
        2
    } else if option.alternative() {
        3
    } else {
        4
    };
    let flash = option.timing == Some(mtg_contracts::CastTiming::Flash);
    (group, option.keyword, flash)
}

fn keys(read: impl Fn(&Place) -> bool) -> Vec<CastOptionKey> {
    FACE.with_borrow(|places| {
        (0u8..)
            .zip(places)
            .filter(|(_, place)| read(place))
            .map(|(index, _)| CastOptionKey::Printed(index))
            .collect()
    })
}

/// CR 607.2i, 702.33d-f: every option of this face with the keyword. None
/// leaves an empty list, which the condition's check refuses.
pub(crate) fn own(keyword: CastKeyword) -> Vec<CastOptionKey> {
    keys(|(_, printed, _)| *printed == Some(keyword))
}

/// CR 702.33f: this face's kicker with exactly this cost.
pub(super) fn own_kicker(cost: &[ast::Cost]) -> Option<CastOptionKey> {
    let at = KICKERS.with_borrow(|costs| costs.iter().position(|one| one == cost))?;
    own(CastKeyword::Kicker).get(at).copied()
}

/// CR 701.4a-b: whether this face's own "you may behold" names `quality`.
pub(crate) fn beholds(quality: &ast::ObjectFilter) -> bool {
    BEHELD.with_borrow(|beheld| beheld.as_ref() == Some(quality))
}

/// CR 607.2i: this face's optional additional cost printed as a sentence.
pub(super) fn own_sentence() -> Vec<CastOptionKey> {
    keys(|place| *place == (0, None, false))
}

/// CR 607.2i: this face's printed alternative cost.
pub(super) fn own_alternative() -> Vec<CastOptionKey> {
    keys(|(group, keyword, _)| (*group, *keyword) == (3, None))
}

/// Whether `key` names one of this face's optional additional costs.
pub(super) fn optional(key: CastOptionKey) -> bool {
    keys(|place| place.0 == 0).contains(&key)
}

/// CR 118.9a: whether the face already has an alternative cost, which it
/// then casts itself or its back face for.
pub(super) fn has_alternative(definition: &Definition) -> bool {
    definition.cast_options.iter().any(|option| {
        option.alternative() || matches!(option.becomes, Some(mtg_contracts::CastForm::Face(_)))
    })
}

pub(super) fn has_keyword(definition: &Definition, keyword: CastKeyword) -> bool {
    definition
        .cast_options
        .iter()
        .any(|option| option.keyword == Some(keyword))
}

/// Puts a finished face's options in key order.
pub(super) fn finish(definition: &mut Definition) -> Result<(), Failure> {
    definition
        .cast_options
        .sort_by_key(|option| place(option).0);
    let listed = || definition.cast_options.iter().map(place);
    if !FACE.with_borrow(|places| listed().eq(places.iter().copied())) {
        return Err(invalid(
            "cast_options",
            "a face's cast options differ from the ones its blocks print",
        ));
    }
    Ok(())
}
