use super::*;

/// CR 122.1: a static ability counts the counters its controller has, or
/// those the controller's opponents have among them.
fn counted_players(player: &PlayerExpr) -> bool {
    let you = PlayerExpr::static_controller();
    *player == you || *player == PlayerExpr::opponents_of(you)
}

/// The values an "as long as" compares, or a cost change counts, at `site`.
pub(in crate::kir) fn condition_amount(amount: &Amount, site: Site<'_>) -> bool {
    match amount {
        Amount::Fixed { .. } => true,
        Amount::History { query } => query.static_read(),
        // CR 122.1: counters of one kind on the source are public. A count of
        // all kinds is rejected first by `counts_all_counter_kinds`.
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => counter.as_ref().is_some_and(|c| *c != CounterKind::Loyalty),
        Amount::Count { set } => site.counts(set),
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
                set @ SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { .. },
                    ..
                },
            characteristic: DistinctCharacteristic::CardType,
        } => site.counts(set),
        _ => false,
    }
}

/// CR 604.3, 613.4: a count that defines power or toughness, or changes
/// them, is read as its layer begins.
fn as_begins<'a>(layer: Layer, source: Option<&'a crate::Definition>) -> Site<'a> {
    Site {
        links: source.map(Links::of).unwrap_or_default(),
        ..Site::permanents(Moment::Below(layer))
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
pub fn cda_amount(amount: &Amount, source: Option<&crate::Definition>) -> bool {
    matches!(amount, Amount::LifeOf { player } if *player == PlayerExpr::static_controller())
        || counted_amount(amount, as_begins(Layer::PowerToughnessSet, source))
}

/// The values a layer 7 static counts from public facts: nonnegative fixed
/// terms, counts, multiples and sums of those, the greatest mana value among
/// permanents or graveyard cards, devotion (CR 700.5), the counters players
/// have (CR 122.1) and the number of distinct card types, basic land types or
/// colors among a set.
fn counted_amount(amount: &Amount, site: Site<'_>) -> bool {
    match amount {
        Amount::Fixed { value } => !value.is_negative(),
        Amount::Count { set } => {
            attachment_count(set).map_or_else(|| site.counts(set), |s| site.counts(&s))
        }
        Amount::PlayerCounters { player, .. } => counted_players(player),
        Amount::Times { factor, of } => *factor > Quantity::zero() && counted_amount(of, site),
        Amount::Sum { terms } => terms.len() >= 2 && terms.iter().all(|t| counted_amount(t, site)),
        greatest @ Amount::Greatest { .. }
            if let Some((set @ SetExpr::Matching { zone, .. }, Stat::ManaValue)) =
                greatest.greatest_stat() =>
        {
            !zone.hidden() && site.counts(set)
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
        } => matches!(set, SetExpr::Matching { zone, .. } if !zone.hidden()) && site.counts(set),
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

// CR 613.4c: scaling by a constant, "-1/-1 for each" included, preserves the
// underlying read and its binding.
pub(super) fn pt_operand(mut amount: &Amount) -> &Amount {
    while let Amount::Times { factor, of } = amount
        && *factor != Quantity::zero()
    {
        amount = of;
    }
    amount
}

#[doc(hidden)]
pub fn pt_modifier_amount(amount: &Amount, source: Option<&crate::Definition>) -> bool {
    let site = as_begins(Layer::PowerToughnessModify, source);
    match pt_operand(amount) {
        Amount::History { query } => query.static_read() && !query.counts_arrivals(),
        counters @ Amount::CountersOn { .. } => condition_amount(counters, site),
        Amount::CountPlayers { players } => players.is_opponents_of_you(),
        // CR 607.2a, 613.4c, 613.8a: an exiled card's stats read no other
        // permanent's layer-7 result.
        Amount::Total {
            set: SetExpr::LinkedExile { filter },
            ..
        } => filter.is_empty(),
        other => counted_amount(other, site),
    }
}

pub(super) fn condition_supported(condition: &Cond, moment: Moment) -> bool {
    check_cond(CondSite::Static { moment }, condition).is_ok()
}
