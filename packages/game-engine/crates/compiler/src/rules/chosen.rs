//! What a printed "choose a ..." names, and from what.
use super::verbs::{reads_only, step};
use super::*;
use kir::{CardTypeName, ChoiceDomain, ValueDomain};

/// CR 607.2d, 608.2d, 614.1c: who chooses the one value or player `effect`
/// names, and from what, for "as this enters, choose ..." and a resolving
/// "choose ..." alike. `None` when it is no such choice; `you` is its
/// controller.
pub(crate) fn chosen_domain<'a>(
    effect: &'a ast::Effect,
    you: &PlayerExpr,
) -> Result<Option<(&'a ast::PlayerRef, ChoiceDomain)>, Failure> {
    let refused = || step(effect.tag(), "options");
    let (who, read, domain): (_, &[&str], _) = match effect {
        // CR 205.3m: "a creature type other than Wall".
        ast::Effect::CreatureType(choice) => {
            let except = (choice.excluding.iter().flatten())
                .map(|name| kir::CreatureType::from_name(name))
                .collect::<Option<_>>()
                .ok_or_else(refused)?;
            let among = vec![];
            let domain = ValueDomain::CreatureType { among, except };
            (&choice.who, &["category", "who", "excluding"], domain)
        }
        // CR 105.4: one colour, "other than green" or of those listed.
        ast::Effect::Color(choice) => {
            let excluding = choice.excluding.iter().flatten();
            let mut except: Vec<_> = excluding.map(crate::operands::color).collect();
            if let Some(options) = &choice.options {
                let options: Vec<_> = options.iter().map(crate::operands::color).collect();
                let others = mtg_contracts::ManaProduction::COLORS
                    .into_iter()
                    .filter(|c| !options.contains(c));
                except = others.collect();
            }
            let domain = ChoiceDomain::color(except);
            reads_only(effect, &["category", "who", "excluding", "options"])?;
            return Ok(Some((&choice.who, domain)));
        }
        // CR 205.2a: a card type; CR 110.4: "permanent type" offers only the
        // types a permanent can have.
        ast::Effect::CardType(choice) => {
            let mut among = if choice.within.is_some() {
                CardTypeName::PERMANENT.to_vec()
            } else {
                CardTypeName::ALL.to_vec()
            };
            for name in choice.excluding.iter().flatten() {
                let except = card_type_name(name).ok_or_else(refused)?;
                among.retain(|kind| *kind != except);
            }
            let read = &["category", "who", "within", "excluding"];
            (&choice.who, read, ValueDomain::CardType { among })
        }
        // CR 205.3i, 305.6: a land type, or a basic one.
        ast::Effect::Variant20(choice) => {
            let domain = match choice.category {
                ast::EffectVariant20Category::BasicLandType => ValueDomain::basic_land_type(),
                ast::EffectVariant20Category::LandType => ValueDomain::LandType {
                    among: kir::LandType::all().collect(),
                },
            };
            (&choice.who, &["category", "who"], domain)
        }
        ast::Effect::Type(choice) => {
            let domain = listed_types(&choice.options).ok_or_else(refused)?;
            (&choice.who, &["category", "who", "options"], domain)
        }
        // CR 107.1: a whole number, zero or more.
        ast::Effect::Number(choice) => {
            let bound = |value: Option<i64>| value.map(u32::try_from).transpose();
            let domain = ValueDomain::Number {
                minimum: bound(choice.minimum).map_err(|_| refused())?.unwrap_or(0),
                maximum: bound(choice.maximum).map_err(|_| refused())?,
            };
            let read = &["category", "who", "minimum", "maximum"];
            (&choice.who, read, domain)
        }
        ast::Effect::Parity(choice) => (&choice.who, &["category", "who"], ValueDomain::Parity),
        // CR 201.4a: "a nonland card name", "other than a basic land card name".
        ast::Effect::CardName(choice) => {
            let filter = card_name_filter(choice).ok_or_else(refused)?;
            let read = &["category", "who", "filter", "excluding"];
            (&choice.who, read, ValueDomain::CardName { filter })
        }
        ast::Effect::ChooseObject(choice) => {
            let ast::AmountCounterCountOn::PlayerRef(player) = choice.what.as_ref() else {
                return Ok(None);
            };
            let players = match player.as_ref() {
                ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
                ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents_of(you.clone()),
                _ => return Ok(None),
            };
            // Each caller reads [`chosen_in_secret`].
            reads_only(effect, &["who", "what", "secret"])?;
            return Ok(Some((&choice.who, ChoiceDomain::player(players))));
        }
        _ => return Ok(None),
    };
    reads_only(effect, read)?;
    Ok(Some((who, ChoiceDomain::value(domain))))
}

/// "Secretly choose": only the player who chose knows the answer.
pub(crate) fn chosen_in_secret(effect: &ast::Effect) -> bool {
    matches!(effect, ast::Effect::ChooseObject(choice) if choice.secret.is_some())
}

fn card_name_filter(
    choice: &ast::EffectCardName,
) -> Option<mtg_contracts::card_names::CardNameFilter> {
    let mut filter = mtg_contracts::card_names::CardNameFilter::default();
    if let Some(printed) = choice.filter.as_deref() {
        for field in crate::operands::present_fields(printed) {
            match field {
                "cls" if printed.cls == Some(ast::ObjectFilterCls::Card) => {}
                "types" => {
                    let [kind] = printed.types.as_deref()? else {
                        return None;
                    };
                    filter.card_type = Some(crate::operands::spelled(kind)?);
                }
                "non_types" => {
                    let kinds = printed.non_types.iter().flatten();
                    filter.without = kinds
                        .map(|kind| crate::operands::spelled(kind))
                        .collect::<Option<_>>()?;
                }
                "non_supertypes" => filter.not_basic_land = basic(&printed.non_supertypes),
                _ => return None,
            }
        }
        // "A nonbasic land card name" says both.
        if filter.not_basic_land && filter.card_type != Some(CardTypeName::Land)
            || printed.non_supertypes.is_some() && !filter.not_basic_land
        {
            return None;
        }
    }
    if let Some(except) = choice.excluding.as_deref() {
        let fields = crate::operands::present_fields(except);
        if fields != ["types", "cls", "supertypes"]
            || !basic(&except.supertypes)
            || !matches!(except.types.as_deref(), Some([kind])
                if crate::operands::spelled::<CardTypeName>(kind) == Some(CardTypeName::Land))
        {
            return None;
        }
        filter.not_basic_land = true;
    }
    Some(filter)
}

fn basic(supertypes: &Option<Vec<String>>) -> bool {
    matches!(supertypes.as_deref(), Some([only])
        if crate::operands::spelled::<kir::Supertype>(only) == Some(kir::Supertype::Basic))
}

fn card_type_name(name: &str) -> Option<CardTypeName> {
    crate::operands::spelled(name)
}

/// "Choose artifact, creature, or land", "choose Island or Swamp": one of the
/// types the card lists, all of one kind.
fn listed_types(options: &[ast::EffectTypeOptionsItem]) -> Option<ValueDomain> {
    fn all<T>(
        options: &[ast::EffectTypeOptionsItem],
        family: ast::EffectTypeOptionsItemType,
        read: impl Fn(&str) -> Option<T>,
    ) -> Option<Vec<T>> {
        let each = |option: &ast::EffectTypeOptionsItem| {
            (option.r#type == family).then(|| read(&option.value))?
        };
        options.iter().map(each).collect()
    }
    use ast::EffectTypeOptionsItemType::{CardType, Subtype};
    if let Some(among) = all(options, CardType, card_type_name) {
        return Some(ValueDomain::CardType { among });
    }
    if let Some(among) = all(options, Subtype, kir::LandType::from_name) {
        return Some(ValueDomain::LandType { among });
    }
    let among = all(options, Subtype, kir::CreatureType::from_name)?;
    let except = vec![];
    Some(ValueDomain::CreatureType { among, except })
}
