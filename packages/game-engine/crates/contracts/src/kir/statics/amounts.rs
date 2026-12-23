use super::*;

pub(super) fn predicate_in_layer(filter: &Pred, layer: Layer) -> bool {
    layered_predicate(filter, layer, None)
}

// Only a scope linked to its source can read that source's entry choice.
pub(super) fn layered_predicate(
    filter: &Pred,
    layer: Layer,
    source: Option<&crate::Definition>,
) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } => false,
        // CR 613.8: do not consult another permanent's controller in layers.
        Atom::Attacking {
            defender: Some(test),
        } if test.filter_reads_board() => false,
        // CR 709.5c: unlocked-door predicates stay refused.
        Atom::Designated {
            designation:
                ObjectDesignation::Goaded
                | ObjectDesignation::Unlocked { .. }
                | ObjectDesignation::Exiled { .. },
        } => false,
        Atom::Type { .. } | Atom::NotType { .. } | Atom::AnyType { .. } => layer > Layer::Type,
        // CR 613.8a-c: resolved animation can change creature subtypes in
        // layer 4. A layer-4 static that reads one needs dependency sorting.
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
            !subtype.is_empty() && (layer > Layer::Type || !is_creature_subtype(subtype))
        }
        Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Designated {
            designation:
                ObjectDesignation::Monstrous
                | ObjectDesignation::Prepared
                | ObjectDesignation::RingBearer,
        }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::FaceUp
        | Atom::FaceDown
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken => true,
        Atom::Color { .. } | Atom::NotColor { .. } => layer > Layer::Color,
        // CR 613.1a, 613.2: a name changes only in layer 1.
        Atom::Named { .. } | Atom::NotNamed { .. } => layer > Layer::Copy,
        // CR 607.2d, 613.1d–f, 613.8. Each test needs its own layer to have settled.
        Atom::SourceChosenCreatureType {} => {
            layer > Layer::Type && source.is_some_and(|d| entry_choice(d, false))
        }
        Atom::SourceChosenColor {} => {
            layer > Layer::Color && source.is_some_and(|d| entry_choice(d, true))
        }
        // CR 903.3: commander designation belongs to the card; no layer
        // changes it.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_is_bound(player)
        }
        Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        // CR 122.1, 613.1f: an ability-layer or later effect can read the
        // count of a named counter, or of counters of every kind ("with a
        // counter on it"), without inspecting the recipient's abilities.
        Atom::Counters { counter, value, .. } => {
            layer >= Layer::Ability && counter_test_valid(counter.as_ref(), value)
        }
        // CR 700.9, 613.8: counters, and attachments' subtypes and
        // controllers, settle before the ability layer applies.
        Atom::Modified => layer >= Layer::Ability,
        Atom::Equipped => false,
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty()
                && alternatives
                    .iter()
                    .all(|p| layered_predicate(p, layer, source))
        }
        // CR 613.1f-g, 613.4c: a P/T effect reads keywords layer 6 has
        // settled. A layer-6 read would be a same-layer dependency.
        Atom::Keyword { .. } | Atom::NotKeyword { .. } => layer > Layer::Ability,
        Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::Is { .. }
        | Atom::SharesValue { .. }
        | Atom::ChosenValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

pub(in crate::kir) fn condition_set(set: &SetExpr) -> bool {
    match set {
        SetExpr::Matching { zone, filter } => {
            ((matches!(zone, ZoneExpr::Battlefield | ZoneExpr::Graveyards)
                || matches!(zone, ZoneExpr::Graveyard { of } if *of == PlayerExpr::static_controller()))
                && predicate_in_layer(filter, Layer::Color))
                // CR 402.3: a hand's size is public, its cards are not.
                || matches!(zone, ZoneExpr::Hand { of } if *of == PlayerExpr::static_controller())
                    && filter.0.is_empty()
        }
        SetExpr::One { object } => *object == Ref::Source,
        SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::Result { .. }
        | SetExpr::LiveResult { .. }
        | SetExpr::Captured {}
        | SetExpr::LinkedExile { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. }
        | SetExpr::Union { .. } => false,
    }
}

/// CR 122.1: a static ability counts the counters its controller has, or
/// those the controller's opponents have among them.
fn counted_players(player: &PlayerExpr) -> bool {
    let you = PlayerExpr::static_controller();
    *player == you || *player == PlayerExpr::opponents_of(you)
}

pub(in crate::kir) fn condition_amount(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { .. } => true,
        Amount::History { query } => query.static_read(),
        // CR 122.1: counters of one kind on the source are public. A count of
        // all kinds is rejected first by `counts_all_counter_kinds`.
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => counter.as_ref().is_some_and(|c| *c != CounterKind::Loyalty),
        Amount::Count { set } => condition_set(set),
        // CR 119.1: the static controller's current life total is public.
        Amount::LifeOf { player } => *player == PlayerExpr::static_controller(),
        Amount::PlayerCounters { player, .. } => counted_players(player),
        Amount::Devotion { player, colors } => {
            *player == PlayerExpr::static_controller()
                && !colors.is_empty()
                && colors.iter().all(|c| *c != Color::C)
        }
        // CR 205.2a, 404.2: the card types among the cards in the static
        // controller's public graveyard.
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
            characteristic: DistinctCharacteristic::CardType,
        } => *of == PlayerExpr::static_controller() && filter.0.is_empty(),
        _ => false,
    }
}

/// CR 604.3, 613.4a: a characteristic-defining count reads layers 1-6 of
/// public objects: their types, subtypes, supertypes, colors, control,
/// ownership and status, never power, toughness or abilities (which would
/// make one CDA depend on another's layer-7 result, CR 613.8).
fn cda_pred(filter: &Pred, battlefield: bool) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } => false,
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        // CR 201.2, 613.1a: names are layer-1 values; no CDA changes one.
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. } => true,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::ControlledBy { player } => battlefield && player_is_bound(player),
        Atom::OwnedBy { player } => player_is_bound(player),
        Atom::Designated {
            designation:
                ObjectDesignation::Goaded
                | ObjectDesignation::Unlocked { .. }
                | ObjectDesignation::Exiled { .. },
        } => false,
        Atom::Designated {
            designation:
                ObjectDesignation::Monstrous
                | ObjectDesignation::Prepared
                | ObjectDesignation::RingBearer,
        }
        | Atom::Tapped
        | Atom::Untapped | Atom::FaceUp | Atom::FaceDown
        | Atom::Token
        | Atom::NotToken => battlefield,
        Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(|p| cda_pred(p, battlefield))
        }
        Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. }
        | Atom::Is { .. }
        | Atom::Counters { .. }
        | Atom::Equipped
        | Atom::Modified
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::ChosenValue { .. }
        | Atom::CommanderOf { .. }
        | Atom::SharesValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

/// CR 400.2, 404.2: battlefield permanents, graveyard cards and (unfiltered,
/// since a hand's size is public but its cards are not) hand sizes.
fn cda_set(set: &SetExpr) -> bool {
    let SetExpr::Matching { zone, filter } = set else {
        return false;
    };
    match zone {
        ZoneExpr::Battlefield => cda_pred(filter, true),
        ZoneExpr::Graveyards => cda_pred(filter, false),
        ZoneExpr::Graveyard { of } => player_is_bound(of) && cda_pred(filter, false),
        ZoneExpr::Hand { of } => player_is_bound(of) && filter.0.is_empty(),
        ZoneExpr::Anywhere
        | ZoneExpr::Library { .. }
        | ZoneExpr::Exile
        | ZoneExpr::Stack
        | ZoneExpr::NotBattlefield => false,
    }
}

/// CR 301.5, 303.4: a battlefield count whose filter names one top-level
/// attachment host, the source or what the source is attached to ("each
/// Aura attached to it"), without that atom; `None` for any other set.
/// Attachment is public battlefield state, not a characteristic, so the
/// host adds no layer read to the count.
fn attachment_count(set: &SetExpr) -> Option<SetExpr> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let host = |atom: &Atom| {
        matches!(
            atom,
            Atom::AttachedTo {
                host: Ref::Source | Ref::AttachedTo
            }
        )
    };
    (filter.0.iter().filter(|atom| host(atom)).count() == 1).then(|| {
        SetExpr::battlefield(Pred(
            filter
                .0
                .iter()
                .filter(|atom| !host(atom))
                .cloned()
                .collect(),
        ))
    })
}

/// The CR 208.2a values a characteristic-defining ability can define: your
/// own life total (CR 119.1), or a [`counted_amount`].
#[doc(hidden)]
pub fn cda_amount(amount: &Amount) -> bool {
    matches!(amount, Amount::LifeOf { player } if *player == PlayerExpr::static_controller())
        || counted_amount(amount)
}

/// The values a layer 7 static counts from public facts: nonnegative fixed
/// terms, counts, multiples and sums of those, the greatest mana value among
/// permanents or graveyard cards, devotion (CR 700.5), the counters players
/// have (CR 122.1) and the number of distinct card types, basic land types or
/// colors among a set.
fn counted_amount(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { value } => !value.is_negative(),
        Amount::Count { set } => {
            attachment_count(set).map_or_else(|| cda_set(set), |s| cda_set(&s))
        }
        Amount::PlayerCounters { player, .. } => counted_players(player),
        Amount::Times { factor, of } => *factor > Quantity::zero() && counted_amount(of),
        Amount::Sum { terms } => terms.len() >= 2 && terms.iter().all(counted_amount),
        greatest @ Amount::Greatest { .. }
            if let Some((set @ SetExpr::Matching { zone, .. }, Stat::ManaValue)) =
                greatest.greatest_stat() =>
        {
            !zone.hidden() && cda_set(set)
        }
        Amount::Devotion { player, colors } => {
            *player == PlayerExpr::static_controller()
                && !colors.is_empty()
                && colors.iter().all(|c| *c != Color::C)
        }
        Amount::Distinct {
            set,
            characteristic:
                DistinctCharacteristic::CardType
                | DistinctCharacteristic::BasicLandType
                | DistinctCharacteristic::Color,
        } => matches!(set, SetExpr::Matching { zone, .. } if !zone.hidden()) && cda_set(set),
        Amount::CountPlayers { .. }
        | Amount::SpellTargets { .. }
        | Amount::History { .. }
        | Amount::Var { .. }
        | Amount::StatOf { .. }
        | Amount::SignedStatOf { .. }
        | Amount::CountersOn { .. }
        | Amount::Total { .. }
        | Amount::CostPayments { .. }
        | Amount::Mutations {}
        | Amount::Distinct {
            characteristic: DistinctCharacteristic::Power,
            ..
        }
        | Amount::Greatest { .. }
        | Amount::Least { .. }
        | Amount::LifeOf { .. }
        | Amount::CommanderIdentityColors { .. }
        | Amount::BlockersOf { .. }
        | Amount::Difference { .. }
        | Amount::Fraction { .. }
        | Amount::UpkeepsInControl { .. }
        | Amount::Votes { .. }
        | Amount::Share { .. } => false,
    }
}

// CR 613.4c: scaling by a positive constant preserves the underlying read
// and its binding. A nonpositive factor remains unsupported.
pub(super) fn pt_operand(mut amount: &Amount) -> &Amount {
    while let Amount::Times { factor, of } = amount
        && *factor > Quantity::zero()
    {
        amount = of;
    }
    amount
}

#[doc(hidden)]
pub fn pt_modifier_amount(amount: &Amount) -> bool {
    match pt_operand(amount) {
        Amount::History { query } => query.static_read() && !query.counts_arrivals(),
        source @ Amount::CountersOn { .. } => condition_amount(source),
        Amount::CountPlayers { players } => players.is_opponents_of_you(),
        // CR 607.2a, 613.4c, 613.8a: an exiled card's stats read no other
        // permanent's layer-7 result.
        Amount::Total {
            set: SetExpr::LinkedExile { filter },
            ..
        } => filter.is_empty(),
        other => counted_amount(other),
    }
}

pub(super) fn condition_supported(condition: &Cond) -> bool {
    check_cond(CondSite::Static, condition).is_ok()
}
