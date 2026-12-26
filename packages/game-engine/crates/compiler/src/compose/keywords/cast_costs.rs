//! Cast-cost, alternative-cost, modal and hand-exile keyword lowerers (CR 702).
use super::*;

/// CR 601.2f-h: an option that pays this.
pub(in crate::compose) fn cast_option(
    keyword: Option<CastKeyword>,
    role: CastRole,
    cost: Cost,
) -> CastOption {
    let mut option = CastOption::new(keyword, role);
    option.price = cost.into();
    option
}

/// CR 107.3a, 107.4e-f, 118.9: an alternative cost paying this mana and these
/// terms.
fn alternative_paying(
    as_option: CastKeyword,
    mana: kir::ManaPrice,
    terms: Vec<CostTerm>,
) -> CastOption {
    let cost = Cost::of(Some(mana), terms);
    cast_option(Some(as_option), CastRole::Instead, cost)
}

/// CR 118.9: an alternative cost of this keyword paying only mana.
fn alternative(
    keyword: &ast::KeywordInstance,
    as_option: CastKeyword,
    text: &str,
) -> Result<CastOption, Failure> {
    let mana = printed_keyword_mana(keyword, &format!("{} ", as_option.label(false)), text)?;
    Ok(alternative_paying(as_option, mana, vec![]))
}

/// CR 702.113a, 702.176a: "[Keyword] N—[cost]": the alternative cost and N.
pub(in crate::compose) fn numbered_alternative(
    keyword: &ast::KeywordInstance,
    as_option: CastKeyword,
    text: &str,
) -> Result<(CastOption, u32), Failure> {
    let count = amount(keyword)
        .ok_or_else(|| unsupported("keyword", format!("keyword:{}:amount", keyword.keyword)))?;
    let prefix = format!("{} {count}—", as_option.label(false));
    let mana = printed_keyword_mana(keyword, &prefix, text)?;
    Ok((alternative_paying(as_option, mana, vec![]), count))
}

/// CR 601.3b: the option also lets its card be cast from this zone, and is
/// used only there.
fn opening(mut option: CastOption, zone: CastZone) -> CastOption {
    option.opens = vec![zone];
    option.usable_from = vec![zone];
    option
}

/// The printed mana symbols of a keyword cost, as written.
pub(crate) fn printed_mana(symbols: &[String]) -> String {
    symbols.iter().map(|s| format!("{{{s}}}")).collect()
}

/// A keyword's single fixed mana cost, printed exactly as `"{Name} {cost}"`
/// (CR 702.29a, 702.33a, 702.34a). Hybrid, X, Phyrexian and nonmana costs
/// reject under `keyword:{name}:cost`.
pub(in crate::compose) fn keyword_mana(
    keyword: &ast::KeywordInstance,
    name: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    spelled_keyword_mana(keyword, &format!("{name} "), text)
}

/// The keyword's one fixed mana cost, printed as `text` = `prefix` + cost.
pub(super) fn spelled_keyword_mana(
    keyword: &ast::KeywordInstance,
    prefix: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    let mana = printed_keyword_mana(keyword, prefix, text)?;
    if mana.xs > 0 || !mana.hybrid.is_empty() || mana.base.colored.contains(&Color::C) {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:cost", keyword.keyword),
        ));
    }
    Ok(mana.base)
}

/// The keyword's one mana cost with the symbols its payer announces, printed
/// as `text` = `prefix` + cost.
fn printed_keyword_mana(
    keyword: &ast::KeywordInstance,
    prefix: &str,
    text: &str,
) -> Result<kir::ManaPrice, Failure> {
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let reject = || unsupported("keyword", format!("keyword:{}:cost", keyword.keyword));
    let [ast::Cost::Mana(mana)] = costs else {
        return Err(reject());
    };
    let ast::CostMana {
        symbols,
        multiplier: None,
    } = &**mana
    else {
        return Err(reject());
    };
    if (keyword.keyword != "typecycling" && keyword.filter.is_some())
        || text != format!("{prefix}{}", printed_mana(symbols))
    {
        return Err(reject());
    }
    crate::ingest::activation_mana(symbols, "keyword").map_err(|_| reject())
}

/// CR 702.35a, 702.94a: the cost of "Madness [cost]" or "Miracle [cost]", with
/// an {X} the card announces (CR 107.3a).
pub(in crate::compose) fn later_cost(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
    announces_x: bool,
) -> Result<kir::Cost, Failure> {
    let cost = match single_mana(keyword) {
        Some(_) => {
            let name = &keyword.keyword;
            let prefix = format!("{}{} ", name[..1].to_uppercase(), &name[1..]);
            let mana = printed_keyword_mana(keyword, &prefix, &line.text)?;
            kir::Cost::of(Some(mana), vec![])
        }
        None => costs::keyword(keyword, line)?,
    };
    if cost.mana.is_none() || cost.xs() > 0 && !announces_x {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:cost", keyword.keyword),
        ));
    }
    Ok(cost)
}

/// CR 702.143a: "Foretell [cost]" means "During your turn, you may pay {2}
/// and exile this card from your hand face down. Cast it on a later turn for
/// [cost] rather than its mana cost."
pub(in crate::compose) fn foretell(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<(HandExileAction, CastOption), Failure> {
    Ok((
        HandExileAction {
            cost: ManaCost::new(Quantity::from(2), vec![]),
            timing: HandExileTiming::OwnersTurn,
            exiled: HandExiled::Foretold {},
        },
        opening(
            alternative(keyword, CastKeyword::Foretell, text)?,
            CastZone::Exile,
        ),
    ))
}

/// CR 702.170a: "Plot [cost]" exiles this card from its owner's hand face up
/// and plotted.
pub(in crate::compose) fn plot(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<HandExileAction, Failure> {
    Ok(HandExileAction {
        cost: keyword_mana(keyword, "Plot", text)?,
        timing: HandExileTiming::OwnersMainPhase,
        exiled: HandExiled::Plotted {},
    })
}

/// CR 702.62a: "Suspend N—[cost]" exiles this card from its owner's hand
/// face up with N time counters ([`HandExileTiming::CouldBeginToCast`]).
pub(in crate::compose) fn suspend(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<HandExileAction, Failure> {
    let amount = amount(keyword).ok_or_else(|| unsupported("keyword", "keyword:suspend:amount"))?;
    Ok(HandExileAction {
        cost: spelled_keyword_mana(keyword, &format!("Suspend {amount}—"), text)?,
        timing: HandExileTiming::CouldBeginToCast,
        exiled: HandExiled::WithCounters {
            counter: kir::CounterKind::Time,
            amount,
        },
    })
}

/// CR 702.62a: suspend's two exile triggers count its time counters down to
/// a free play.
pub(super) fn suspended(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    Ok(vec![
        Piece::Triggered(TriggeredAbility::suspend_upkeep(i.block)),
        Piece::Triggered(TriggeredAbility::suspend_last_counter(i.block)),
    ])
}

/// A keyword's single mana cost as printed, when it has exactly one.
pub(super) fn single_mana(keyword: &ast::KeywordInstance) -> Option<String> {
    match keyword.cost.as_deref()? {
        [ast::Cost::Mana(mana)] if mana.multiplier.is_none() => Some(printed_mana(&mana.symbols)),
        _ => None,
    }
}

/// CR 702.187c: "you may play this card from your graveyard if you discarded it
/// this turn", a land's mayhem.
pub(in crate::compose) fn land_mayhem(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<StaticAbility, Failure> {
    if text != "Mayhem" || !parameters(keyword).is_empty() {
        return Err(unsupported("keyword", "keyword:mayhem:printed"));
    }
    let you = PlayerExpr::static_controller();
    Ok(StaticAbility {
        functioning_zone: FunctioningZone::Graveyard,
        effect: StaticEffect::Rule {
            rule: kir::Rule::Permit(kir::Permit::new(
                kir::SetExpr::source(),
                you,
                kir::PlayAction::Play,
            )),
            condition: Some(kir::HistoryQuery::own_discard().compare(kir::Cmp::AtLeast, 1.into())),
        },
    })
}

/// CR 118.9: an alternative cost of this keyword, paying what its line prints
/// and any object the keyword itself names.
fn instead(
    keyword: &ast::KeywordInstance,
    as_option: CastKeyword,
    line: &SourceLine,
    returned: Option<Vec<Atom>>,
) -> Result<CastOption, Failure> {
    let option = if single_mana(keyword).is_some() {
        alternative(keyword, as_option, &line.text)?
    } else {
        cast_option(
            Some(as_option),
            CastRole::Instead,
            costs::keyword(keyword, line)?,
        )
    };
    let returned = returned.map(|filter| things(kir::Act::Return, Pred(filter), 1));
    Ok(also(option, returned))
}

/// The option with a term its keyword names itself.
fn also(option: CastOption, term: impl IntoIterator<Item = CostTerm>) -> CastOption {
    let mut cost = option.cost().clone();
    cost.terms.extend(term);
    CastOption {
        price: cost.into(),
        ..option
    }
}

/// CR 702.74a, 702.109a, 702.152a, 702.185a: evoke, dash, blitz and warp, alternative costs
/// of a permanent spell with what follows from paying them. The keyword's own
/// triggered ability reads the option at `key`.
pub(in crate::compose) fn permanent_cost(
    keyword: &ast::KeywordInstance,
    block: u32,
    line: &SourceLine,
    key: impl Fn(CastKeyword) -> Result<CastOptionKey, Failure>,
) -> Result<(CastOption, Option<TriggeredAbility>), Failure> {
    use mtg_contracts::PermanentCompletion;
    Ok(match keyword.keyword.as_str() {
        "evoke" => (
            instead(keyword, CastKeyword::Evoke, line, None)?,
            Some(TriggeredAbility::evoke_sacrifice(
                block,
                key(CastKeyword::Evoke)?,
            )),
        ),
        "warp" => {
            let mut option = instead(keyword, CastKeyword::Warp, line, None)?;
            option.usable_from = vec![CastZone::Hand];
            option.completion = Some(PermanentCompletion::warp(block));
            (option, None)
        }
        "dash" => {
            let mut option = instead(keyword, CastKeyword::Dash, line, None)?;
            option.completion = Some(PermanentCompletion::dash(block));
            (option, None)
        }
        _ => {
            let mut option = instead(keyword, CastKeyword::Blitz, line, None)?;
            option.completion = Some(PermanentCompletion::blitz(block));
            let draw = TriggeredAbility::blitz_draw(block, key(CastKeyword::Blitz)?);
            (option, Some(draw))
        }
    })
}

/// CR 702.138a: a printed or granted escape cost exiles other cards.
fn escape_exile(what: &ast::ObjectRef) -> Result<(u32, kir::Things), Failure> {
    let reject = || unsupported("keyword", "keyword:escape:cost");
    let (filter, count) = costs::chosen_objects(what)
        .filter(|(_, n)| (2..=10).contains(n))
        .ok_or_else(reject)?;
    // "N other cards from your graveyard" (CR 109.1, 404.1).
    if present_fields(filter) != ["cls", "other", "zone"]
        || filter.cls != Some(ast::ObjectFilterCls::Card)
        || filter.other != Some(true)
        || !filter.zone.as_deref().is_some_and(costs::your_graveyard)
    {
        return Err(reject());
    }
    let exiled = kir::Things::new(kir::Act::Exile, Pred::default(), count)
        .from(kir::CostCardZone::Graveyard)
        .another(true);
    Ok((count, exiled))
}

/// CR 702.138a: "Escape—[mana], Exile [N] other cards from your
/// graveyard.", printed exactly; other escape costs reject.
pub(in crate::compose) fn escape(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<CastOption, Failure> {
    let reject = || unsupported("keyword", "keyword:escape:cost");
    let [ast::Cost::Mana(mana), ast::Cost::Exile(exile)] =
        keyword.cost.as_deref().unwrap_or_default()
    else {
        return Err(reject());
    };
    let (
        ast::CostMana {
            symbols,
            multiplier: None,
        },
        ast::CostExile { what, from: None },
    ) = (&**mana, &**exile)
    else {
        return Err(reject());
    };
    let (count, exiled) = escape_exile(what)?;
    if keyword.filter.is_some()
        || text
            != format!(
                "Escape\u{2014}{}, Exile {} other cards from your graveyard.",
                printed_mana(symbols),
                NUMBERS[count as usize - 2]
            )
    {
        return Err(reject());
    }
    let mana = crate::ingest::activation_mana(symbols, "keyword").map_err(|_| reject())?;
    Ok(escape_for(mana, exiled))
}

/// CR 702.138a: the escape option paying this.
fn escape_for(mana: kir::ManaPrice, exiled: kir::Things) -> CastOption {
    opening(
        alternative_paying(CastKeyword::Escape, mana, vec![CostTerm::Things(exiled)]),
        CastZone::Graveyard,
    )
}

/// CR 702.34a: flashback substitutes its exact printed alternative cost.
pub(in crate::compose) fn flashback(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<CastOption, Failure> {
    if single_mana(keyword).is_some() {
        let option = alternative(keyword, CastKeyword::Flashback, &line.text)?;
        return flashback_for(option.cost().clone());
    }
    let reject = || {
        unsupported(
            "keyword",
            "keyword:flashback:compound-graveyard-cast-payment",
        )
    };
    flashback_for(costs::keyword(keyword, line).map_err(|_| reject())?)
}

/// CR 702.34a: the flashback option paying this.
fn flashback_for(cost: Cost) -> Result<CastOption, Failure> {
    let reject = || {
        unsupported(
            "keyword",
            "keyword:flashback:compound-graveyard-cast-payment",
        )
    };
    match cost.terms.as_slice() {
        [] | [CostTerm::Life(_)] => {}
        // Keep the existing graveyard route's fixed sacrifice domain.
        [term] if term.things().is_some_and(|cost| {
            matches!(cost.act, kir::Act::Sacrifice | kir::Act::Tap)
                && !cost.excludes_source()
                && cost.together.is_none() && matches!(cost.count(), Some(1..=10))
                && (cost.act == kir::Act::Tap
                    || cost.filters().all(|filter| {
                        *filter == Pred::creatures()
                            || matches!(filter.0.as_slice(), [Atom::Subtype { subtype }] if kir::is_basic_land_type(subtype))
                    }))
        }) => {}
        _ => return Err(reject()),
    }
    let mut option = cast_option(Some(CastKeyword::Flashback), CastRole::Instead, cost);
    option.then = Some(CastDeparture::Exile);
    Ok(opening(option, CastZone::Graveyard))
}

/// CR 702.180a: "Harmonize [cost]" casts the card from its owner's graveyard,
/// tapping up to one untapped creature whose power the cost is reduced by.
pub(in crate::compose) fn harmonize(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<CastOption, Failure> {
    let tapped = kir::Things::new(kir::Act::Tap, Pred::creatures(), 1).number(kir::CostN::UpTo(1));
    let mut option = also(
        alternative(keyword, CastKeyword::Harmonize, text)?,
        [CostTerm::Things(tapped)],
    );
    option.less = Some(mtg_contracts::PaidReduction::Power);
    option.then = Some(CastDeparture::Exile);
    Ok(opening(option, CastZone::Graveyard))
}

/// CR 702.81a: retrace discards a land card.
pub(in crate::compose) fn retrace() -> CastOption {
    let land = Atom::Type {
        kind: CardKind::Land,
    };
    discard_to_cast(CastKeyword::Retrace, Pred(vec![land]))
}

/// CR 702.133a: jump-start discards any card, and the spell is exiled as it
/// leaves the stack.
pub(in crate::compose) fn jump_start() -> CastOption {
    CastOption {
        then: Some(CastDeparture::Exile),
        ..discard_to_cast(CastKeyword::JumpStart, Pred::default())
    }
}

/// A graveyard keyword as another card gives it: what the printed one is,
/// said of a card that need not print it.
pub(crate) struct Given {
    price: kir::PlayPrice,
    /// CR 702.34a, 702.133a: "if the resulting spell is an instant or sorcery
    /// spell".
    spell: Pred,
}

impl Given {
    /// Leave for `you` to cast `cards`, all in graveyards, with the keyword.
    /// `fixed`: a resolving effect names them once (CR 611.2c).
    pub(crate) fn permit(
        self,
        cards: kir::SetExpr,
        you: PlayerExpr,
        fixed: bool,
    ) -> kir::Permit {
        kir::Permit {
            price: Some(self.price),
            spell: self.spell,
            fixed,
            ..kir::Permit::new(cards, you, kir::PlayAction::Cast)
        }
    }
}

/// CR 113.10, 702.34a, 702.81a, 702.133a, 702.138a: a keyword that lets its
/// card be cast from a graveyard, given to a card by another. Its cost is the
/// stated one, or by `defined` the card's own mana cost and more. `None` for
/// any other ability.
pub(crate) fn given(ability: &ast::GainedAbility) -> Option<Result<Given, Failure>> {
    let (keyword, defined) = match ability {
        ast::GainedAbility::Keyword(one)
            if one.protection_attachment_exception.is_none() && one.variants_among.is_none() =>
        {
            (&*one.keyword, one.cost_definition.as_deref())
        }
        ast::GainedAbility::Quoted(quote) => match &*quote.ability {
            ast::Ability::Keywords(block) => match block.keywords.as_slice() {
                [one] => (one, None),
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    let row = match keyword.keyword.as_str() {
        "retrace" | "jump-start" | "flashback" | "escape" => given_row(keyword, defined),
        _ => return None,
    };
    Some(row.map(|option| {
        let kinds = vec![CardKind::Instant, CardKind::Sorcery];
        Given {
            spell: match option.then {
                Some(_) => Pred(vec![Atom::AnyType { kinds }]),
                None => Pred::default(),
            },
            price: kir::PlayPrice {
                role: option.role,
                keyword: option.keyword,
                price: option.price,
                then: option.then,
            },
        }
    }))
}

fn given_row(
    keyword: &ast::KeywordInstance,
    defined: Option<&ast::GrantedKeywordCost>,
) -> Result<CastOption, Failure> {
    let refuse = || unsupported("keyword", format!("keyword:{}:given", keyword.keyword));
    let name = keyword.keyword.as_str();
    if matches!(name, "retrace" | "jump-start") {
        return match (defined, parameters(keyword).is_empty()) {
            (None, true) if name == "retrace" => Ok(retrace()),
            (None, true) => Ok(jump_start()),
            _ => Err(refuse()),
        };
    }
    let (mana, more) = match defined {
        // CR 118.9: "equal to its mana cost [plus …]".
        Some(ast::GrantedKeywordCost {
            mana_cost_of: ast::LitEachRecipient::EachRecipient,
            reduced_by: None,
            additional,
        }) if parameters(keyword).is_empty() => {
            (ManaPrice::own(), additional.as_deref().unwrap_or_default())
        }
        None if parameters(keyword) == ["cost"] => match keyword.cost.as_deref() {
            Some([ast::Cost::Mana(mana), more @ ..]) if mana.multiplier.is_none() => {
                let mana = crate::ingest::activation_mana(&mana.symbols, "keyword");
                (mana.map_err(|_| refuse())?, more)
            }
            _ => return Err(refuse()),
        },
        _ => return Err(refuse()),
    };
    match (name, more) {
        ("flashback", []) => flashback_for(Cost::mana(mana)),
        ("escape", [ast::Cost::Exile(exile)]) if exile.from.is_none() => {
            Ok(escape_for(mana, escape_exile(&exile.what)?.1))
        }
        _ => Err(refuse()),
    }
}

/// CR 702.81a, 702.133a: retrace or jump-start casts the card from its
/// owner's graveyard for its own mana cost and one discarded card.
fn discard_to_cast(keyword: CastKeyword, discarded: Pred) -> CastOption {
    let discard = things(kir::Act::Discard, discarded, 1);
    let role = CastRole::Extra {
        required: true,
        repeat: false,
    };
    opening(
        cast_option(Some(keyword), role, Cost::of(None, vec![discard])),
        CastZone::Graveyard,
    )
}

/// CR 702.96a, 702.140a, 702.146a and the keywords below: a keyword that is
/// one alternative cost. The face gives overload, mutate and bestow their changed
/// program once its own is complete.
pub(in crate::compose) fn alternative_cost(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
    permanent: bool,
) -> Result<CastOption, Failure> {
    use kir::{
        HistoryAggregate, HistoryCast, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow,
    };
    let turn = |event, player| {
        let history = HistoryQuery {
            aggregate: HistoryAggregate::Exists {},
            ..HistoryQuery::count(HistoryWindow::Turn, event, player)
        };
        Some(history.compare(kir::Cmp::AtLeast, 1.into()))
    };
    // CR 702.76a, 702.173a: "if a player was dealt combat damage this turn by
    // a source that, at the time it dealt that damage, was under your control
    // and" had one of these.
    let struck = |quality: Atom| {
        let yours = Atom::ControlledBy {
            player: PlayerExpr::you(Context::Spell),
        };
        let event = HistoryEvent::Damage {
            source: Pred(vec![yours, quality]),
            kind: kir::DamageKindFilter::Combat,
            candidate: false,
        };
        turn(event, HistoryPlayer::Any)
    };
    let creature = Atom::Type {
        kind: CardKind::Creature,
    };
    let mut option = match keyword.keyword.as_str() {
        "overload" => alternative(keyword, CastKeyword::Overload, &line.text)?,
        "mutate" => alternative(keyword, CastKeyword::Mutate, &line.text)?,
        "bestow" => alternative(keyword, CastKeyword::Bestow, &line.text)?,
        "cleave" => alternative(keyword, CastKeyword::Cleave, &line.text)?,
        "disturb" => {
            let mut option = alternative(keyword, CastKeyword::Disturb, &line.text)?;
            option.becomes = Some(CastForm::Face(CardFace::Back));
            return Ok(opening(option, CastZone::Graveyard));
        }
        // CR 702.119a: "sacrificing a creature", less its mana value.
        "emerge" => {
            let mut option = also(
                alternative(keyword, CastKeyword::Emerge, &line.text)?,
                [things(kir::Act::Sacrifice, Pred::creatures(), 1)],
            );
            option.less = Some(mtg_contracts::PaidReduction::ManaValue);
            option
        }
        "spectacle" => instead(keyword, CastKeyword::Spectacle, line, None)?,
        "prowl" => instead(keyword, CastKeyword::Prowl, line, None)?,
        "surge" => instead(keyword, CastKeyword::Surge, line, None)?,
        "freerunning" => instead(keyword, CastKeyword::Freerunning, line, None)?,
        // CR 702.188a: "returning a tapped creature you control".
        "web-slinging" => {
            let tapped = vec![creature, Atom::Tapped];
            instead(keyword, CastKeyword::WebSlinging, line, Some(tapped))?
        }
        // CR 702.190a: "any time you could cast an instant during your
        // declare blockers step", returning "an unblocked creature you
        // control".
        "sneak" => {
            let unblocked = vec![
                creature,
                Atom::Attacking { defender: None },
                Atom::Unblocked,
            ];
            let mut option = instead(keyword, CastKeyword::Sneak, line, Some(unblocked))?;
            option.timing = Some(mtg_contracts::CastTiming::DeclareBlockers);
            option.completion = permanent.then(mtg_contracts::PermanentCompletion::sneak);
            option
        }
        // CR 702.187b: "from your graveyard if you discarded it this turn".
        "mayhem" => {
            let mut option = instead(keyword, CastKeyword::Mayhem, line, None)?;
            option.when = Some(HistoryQuery::own_discard().compare(kir::Cmp::AtLeast, 1.into()));
            return Ok(opening(option, CastZone::Graveyard));
        }
        _ => return Err(invalid("keyword", "missing alternative cost keyword name")),
    };
    option.when = match option.keyword {
        // CR 702.137a: "if an opponent lost life this turn", counting an
        // opponent who has since left the game (CR 800.4).
        Some(CastKeyword::Spectacle) => {
            turn(HistoryEvent::Life { gain: false }, HistoryPlayer::Opponents)
        }
        Some(CastKeyword::Prowl) => struck(Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            set: kir::SetExpr::source(),
        }),
        Some(CastKeyword::Freerunning) => struck(Atom::AnyOf {
            alternatives: vec![
                Pred(vec![Atom::Subtype {
                    subtype: "Assassin".into(),
                }]),
                Pred(vec![Atom::CommanderOf {
                    player: PlayerExpr::EachPlayer,
                }]),
            ],
        }),
        // CR 702.117a: "if you or one of your teammates has cast another
        // spell this turn"; Commander has no teams.
        Some(CastKeyword::Surge) => {
            let filter = HistoryCast {
                exclude_invocation: true,
                ..HistoryCast::default()
            };
            turn(HistoryEvent::Cast { filter }, HistoryPlayer::Controller)
        }
        _ => None,
    };
    Ok(option)
}

/// CR 702.42a, 702.120a: one qualified cost applies to the selected modes.
pub(in crate::compose) fn mode_cost(
    blocks: &[ast::Ability],
    lines: &[crate::ingest::SourceLine],
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    let mut found = None;
    for (block, line) in blocks.iter().zip(lines) {
        let ast::Ability::Keywords(block) = block else {
            continue;
        };
        let Some(keyword) = block
            .keywords
            .iter()
            .find(|keyword| matches!(keyword.keyword.as_str(), "entwine" | "escalate"))
        else {
            continue;
        };
        if found.is_some() || block.keywords.len() != 1 {
            return Err(unsupported("keyword", "keyword:mode-cost:multiple"));
        }
        found = mode_cost_instance(keyword, line)?;
    }
    Ok(found)
}

pub(in crate::compose) fn mode_cost_instance(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    use mtg_contracts::ModeCost;
    let name = match keyword.keyword.as_str() {
        "entwine" => "Entwine",
        "escalate" => "Escalate",
        _ => return Ok(None),
    };
    let path = "keywords[0].cost";
    let refuse = |kind: &str| unsupported(path, format!("cell:modal:mode_cost_term:{kind}"));
    let [printed] = keyword.cost.as_deref().unwrap_or_default() else {
        return Err(refuse(if keyword.cost.as_ref().is_none_or(Vec::is_empty) {
            "empty"
        } else {
            "multiple"
        }));
    };
    if parameters(keyword) != ["cost"] {
        return Err(unsupported(path, "keyword:mode-cost:printed"));
    }
    let cost = costs::keyword(keyword, line).map_err(|error| match printed {
        ast::Cost::Mana(_) => refuse("mana"),
        ast::Cost::Sacrifice(_) | ast::Cost::TapObjects(_) => {
            if error.path == "keyword" {
                return unsupported(path, "keyword:mode-cost:printed");
            }
            let what = match printed {
                ast::Cost::TapObjects(cost) => cost.what.as_ref(),
                ast::Cost::Sacrifice(cost) => cost.what.as_ref(),
                _ => unreachable!(),
            };
            let ast::ObjectRef::Filter(cohort) = what else {
                return refuse(if matches!(what, ast::ObjectRef::SelfObject(_)) {
                    "object_source"
                } else {
                    "filter"
                });
            };
            if cohort.group_constraints.iter().flatten().any(|constraint| {
                matches!(constraint, ast::Compared::Total(sum)
                    if sum.attribute == ast::ComparedRanksAttribute::Power)
            }) {
                return refuse("minimum_power");
            }
            if cohort.filter.other == Some(true) {
                return refuse("another");
            }
            if cohort.up_to.is_some() || fixed_count(&cohort.count).is_none_or(|count| count == 0) {
                return refuse("count");
            }
            refuse("filter")
        }
        ast::Cost::TapSelf(_) => refuse("tap_source"),
        ast::Cost::RemoveCounters(_) => refuse("remove_source_counters"),
        ast::Cost::Exile(cost) if matches!(*cost.what, ast::ObjectRef::SelfObject(_)) => {
            refuse("object_source")
        }
        other => refuse(&variant(other)),
    })?;
    ModeCost::validate(&cost).map_err(|reason| unsupported(path, reason))?;
    Ok(Some(match name {
        "Entwine" => ModeCost::All { cost },
        _ => ModeCost::EachBeyondFirst { cost },
    }))
}

/// CR 702.37a-b, 702.168a,e: morph, megamorph or disguise with one cost.
pub(in crate::compose) fn face_down(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<FaceDownCast, Failure> {
    let kind = match keyword.keyword.as_str() {
        "disguise" => FaceDownKind::Disguise,
        "morph" => FaceDownKind::Morph,
        "megamorph" => FaceDownKind::Megamorph,
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    let mut cost = costs::keyword_paid(keyword, Some(line))?;
    // CR 107.3a: it is announced as the card is turned face up.
    cost.x = (cost.xs() > 0).then_some(kir::CostX::Chosen { most: None });
    Ok(FaceDownCast { kind, cost })
}

/// CR 702.27a, 702.33a/c, 702.56a, 702.153a, 702.157a, 702.175a: the
/// keyword's one optional additional cost.
pub(in crate::compose) fn optional_cost(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<(CastKeyword, CastOption), Failure> {
    use CastKeyword::{
        Bargain, Buyback, Casualty, Conspire, Kicker, Offspring, Replicate, Squad, Teamwork,
    };
    let (named, repeat) = match keyword.keyword.as_str() {
        "buyback" => (Buyback, false),
        "kicker" => (Kicker, false),
        "multikicker" => (Kicker, true),
        "squad" => (Squad, true),
        "replicate" => (Replicate, true),
        "offspring" => (Offspring, false),
        "casualty" => (Casualty, false),
        "bargain" => (Bargain, false),
        "teamwork" => (Teamwork, false),
        "conspire" => (Conspire, false),
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    let cost = match named {
        Casualty => Cost::of(None, vec![casualty(keyword, &line.text)?]),
        Teamwork => Cost::of(None, vec![teamwork(keyword, &line.text)?]),
        Bargain if line.text == "Bargain" => Cost::of(None, vec![bargain()]),
        Bargain => return Err(unsupported("keyword", "keyword:bargain:printed")),
        Conspire if line.text == "Conspire" => Cost::of(None, vec![conspire()]),
        Conspire => return Err(unsupported("keyword", "keyword:conspire:printed")),
        _ => costs::keyword(keyword, line)?,
    };
    let role = CastRole::Extra {
        required: false,
        repeat,
    };
    let mut option = cast_option(Some(named), role, cost);
    option.then = (named == Buyback).then_some(CastDeparture::OwnerHand);
    Ok((named, option))
}

/// CR 113.10, 702.56a, 702.78a, 702.153a: conspire, casualty or replicate as
/// a permanent gives it to a spell, with the keyword's own trigger. With
/// `own_mana` "the replicate cost is equal to its mana cost". `None` for any
/// other keyword.
pub(crate) fn given_option(
    keyword: &ast::KeywordInstance,
    own_mana: bool,
    block: u32,
) -> Option<Result<kir::SpellOptionGift, Failure>> {
    let (named, repeat) = match keyword.keyword.as_str() {
        "replicate" => (CastKeyword::Replicate, true),
        "casualty" => (CastKeyword::Casualty, false),
        "conspire" => (CastKeyword::Conspire, false),
        _ => return None,
    };
    let refuse = || unsupported("keyword", format!("keyword:{}:given", named.wire_name()));
    let cost = || match (named, parameters(keyword).as_slice()) {
        (CastKeyword::Conspire, []) => Ok(Cost::of(None, vec![conspire()])),
        (CastKeyword::Casualty, ["amount"]) => Ok(Cost::of(
            None,
            vec![sacrifice_power(amount(keyword).ok_or_else(refuse)?)],
        )),
        (CastKeyword::Replicate, []) if own_mana => Ok(Cost::mana(ManaPrice::own())),
        (CastKeyword::Replicate, ["cost"]) => match keyword.cost.as_deref() {
            Some([ast::Cost::Mana(mana)]) => Ok(Cost::mana(
                mana_cost(&printed_mana(&mana.symbols)).map_err(|_| refuse())?,
            )),
            _ => Err(refuse()),
        },
        _ => Err(refuse()),
    };
    let role = CastRole::Extra {
        required: false,
        repeat,
    };
    Some(cost().map(|cost| {
        let option = cast_option(Some(named), role, cost);
        kir::SpellOptionGift {
            trigger: Some(triggered_cast::given_copies(&option, block)),
            option: Box::new(option),
            limit: None,
        }
    }))
}

/// CR 702.78a: "tap two untapped creatures you control that each share a
/// color with it".
fn conspire() -> CostTerm {
    let shares_color = kir::Atom::SharesValue {
        characteristic: kir::SharedCharacteristic::Color,
        set: kir::SetExpr::One {
            object: kir::Ref::Source,
        },
    };
    let mut filter = Pred::creatures();
    filter.0.push(shares_color);
    things(kir::Act::Tap, filter, 2)
}

fn things(act: kir::Act, filter: Pred, count: u32) -> CostTerm {
    CostTerm::Things(kir::Things::new(act, filter, count))
}

/// CR 702.166a: "sacrifice an artifact, enchantment, or token".
fn bargain() -> CostTerm {
    let one = |atom| Pred(vec![atom]);
    let kind = |kind| one(kir::Atom::Type { kind });
    let filter = Pred(vec![kir::Atom::AnyOf {
        alternatives: vec![
            kind(CardKind::Artifact),
            kind(CardKind::Enchantment),
            one(kir::Atom::Token),
        ],
    }]);
    things(kir::Act::Sacrifice, filter, 1)
}

/// CR 702.194a: "Teamwork N" taps creatures with total power N or more.
pub(super) fn teamwork(keyword: &ast::KeywordInstance, text: &str) -> Result<CostTerm, Failure> {
    let power = amount(keyword)
        .filter(|n| *n > 0 && parameters(keyword) == ["amount"] && text == format!("Teamwork {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:teamwork:printed"))?;
    Ok(CostTerm::Things(kir::Things::teamwork(power)))
}

/// CR 702.153a: "Casualty N" sacrifices a creature with power N or greater.
pub(super) fn casualty(keyword: &ast::KeywordInstance, text: &str) -> Result<CostTerm, Failure> {
    let power = amount(keyword)
        .filter(|n| parameters(keyword) == ["amount"] && text == format!("Casualty {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:casualty:printed"))?;
    Ok(sacrifice_power(power))
}

fn sacrifice_power(power: u32) -> CostTerm {
    let mut filter = Pred::creatures();
    filter.0.push(kir::Atom::Power {
        cmp: kir::Cmp::AtLeast,
        value: Amount::fixed(i64::from(power)),
        base: false,
    });
    things(kir::Act::Sacrifice, filter, 1)
}
