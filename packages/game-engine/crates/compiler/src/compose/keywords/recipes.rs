//! CR 702: one row for each keyword, saying what it prints, what can have it
//! and which ordinary abilities it stands for. A site that has a keyword,
//! printed, given, on a token or by a copy, only says where these go.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{Printed, Thing};
use KeywordAbility as K;
use mtg_contracts::{Keyword, KeywordHolder};

/// One keyword of a printed line, of an effect that gives it or of a token.
#[derive(Clone, Copy)]
pub(crate) struct Instance<'a> {
    pub keyword: &'a ast::KeywordInstance,
    pub holder: Holder,
    /// The printed block its abilities are labelled with.
    pub block: u32,
    /// Its own printed line; `None` where another ability names it.
    pub line: Option<&'a SourceLine>,
    /// The mana value of the card that prints it.
    pub mana_value: Option<&'a Quantity>,
}

impl Instance<'_> {
    pub(super) fn refuse(&self, why: &str) -> Failure {
        unsupported("keyword", format!("keyword:{}:{why}", self.keyword.keyword))
    }

    /// The printed fixed N.
    pub(super) fn n(&self) -> Result<u32, Failure> {
        amount(self.keyword).ok_or_else(|| self.refuse("amount"))
    }

    /// The printed N, or what "where X is" says of X (CR 107.3), read as its
    /// triggered ability resolves.
    pub(super) fn number(&self) -> Result<Amount, Failure> {
        match self.keyword.bindings.as_deref() {
            None => Ok(Amount::fixed(i64::from(self.n()?))),
            Some([bound]) if is_x(self.keyword) => crate::operands::lower_number(
                &mut Printed::within(Context::Triggered, &VarIds::default()),
                &bound.value,
            ),
            Some(_) => Err(self.refuse("amount")),
        }
    }

    /// Its cost, as an activated ability pays it.
    pub(super) fn cost(&self) -> Result<Cost, Failure> {
        costs::keyword_paid(self.keyword, self.line)
    }

    /// CR 118.12a: its cost, as one payment while its ability resolves.
    pub(super) fn payment(&self) -> Result<kir::Price, Failure> {
        self.cost()?;
        let costs = self.keyword.cost.as_deref().unwrap_or_default();
        let vars = VarIds::default();
        let mut at = crate::operands::Printed::within(Context::Triggered, &vars);
        costs::resolving(&mut at, costs, None, None).map_err(|_| self.refuse("resolving:cost"))
    }

    /// CR 702.6a: "Activate only ..." after its cost.
    pub(super) fn restriction(&self) -> Result<Option<ActivationRestriction>, Failure> {
        let restriction = self.keyword.restriction.as_deref();
        let no_player = |_: &str| Err(self.refuse("restriction"));
        match activation_restrictions::lower(None, restriction, &no_player)? {
            (SpellTiming::Instant, restriction) => Ok(restriction),
            _ => Err(self.refuse("restriction")),
        }
    }
}

/// One ordinary ability a keyword stands for.
pub(crate) enum Piece {
    Spell(kir::Node),
    Static(StaticAbility),
    Triggered(TriggeredAbility),
    Activated(ActivatedAbility),
}

/// What an object that has a keyword has.
#[derive(Default)]
pub(crate) struct Recipe {
    pub keywords: Vec<Keyword>,
    /// CR 702.16a: protection from anything but a colour.
    pub qualities: Vec<Pred>,
    pub pieces: Vec<Piece>,
}

impl Recipe {
    /// The names and each ability that comes with them, as an effect gives
    /// them. A kind of ability the effect can't give refuses the card.
    pub(crate) fn given(self) -> Result<(Vec<Keyword>, Vec<kir::GrantedAbility>), Failure> {
        let gap = |keywords: &[Keyword], piece: &str| {
            let name = keywords.first().map_or("protection", |k| k.name.name());
            unsupported("keyword", format!("keyword:{name}:given:{piece}"))
        };
        if !self.qualities.is_empty() {
            return Err(gap(&self.keywords, "quality"));
        }
        let pieces = (self.pieces.into_iter())
            .map(|piece| match piece {
                Piece::Spell(_) => Err(gap(&self.keywords, "spell")),
                Piece::Triggered(a) => Ok(kir::GrantedAbility::Triggered(a)),
                Piece::Activated(a) => Ok(kir::GrantedAbility::Activated(a)),
                Piece::Static(a) => match a.effect {
                    // CR 614.12: read as its holder enters.
                    kir::StaticEffect::EntersWithCounters { .. } => {
                        Ok(kir::GrantedAbility::Static(a))
                    }
                    _ => Err(gap(&self.keywords, "static")),
                },
            })
            .collect::<Result<_, _>>()?;
        Ok((self.keywords, pieces))
    }

    /// The changes of an effect that gives it: the names, then the abilities.
    pub(crate) fn changes(self) -> Result<Vec<kir::Change>, Failure> {
        let (keywords, abilities) = self.given()?;
        Ok(std::iter::once(kir::Change::AddKeywords { keywords })
            .chain((abilities.into_iter()).map(|ability| kir::Change::GrantAbility { ability }))
            .collect())
    }

    /// CR 111.3: a token has them as printed.
    pub(crate) fn on_token(self, token: &mut PrintedAbilities) -> Result<(), Failure> {
        if !self.qualities.is_empty() {
            return Err(unsupported("effects.token.keywords", "protection:quality"));
        }
        token.keywords.extend(self.keywords);
        for piece in self.pieces {
            match piece {
                Piece::Spell(_) => return Err(unsupported("keyword", "spell on token")),
                Piece::Static(a) => token.static_abilities.push(a),
                Piece::Triggered(a) => token.triggered.push(a),
                Piece::Activated(a) => token.activated.push(a),
            }
        }
        Ok(())
    }

    /// The card prints it.
    pub(in crate::compose) fn print(
        self,
        label: u32,
        definition: &mut Definition,
        labels: &mut SourceLabels,
        single_unpaid_spell: bool,
    ) -> Result<(), Failure> {
        definition.keywords.extend(self.keywords);
        definition.protection_qualities.extend(self.qualities);
        for piece in self.pieces {
            match piece {
                Piece::Spell(node) => {
                    let program = definition
                        .spell
                        .as_mut()
                        .filter(|_| single_unpaid_spell)
                        .ok_or_else(|| {
                            unsupported("keyword", "spell piece outside printed spell")
                        })?;
                    program.instructions.push(kernel(node, label));
                }
                Piece::Static(a) => {
                    definition.static_abilities.push(a);
                    labels.statics.push(label);
                }
                Piece::Triggered(a) => {
                    definition.triggered.push(a);
                    labels.triggered.push(label);
                }
                Piece::Activated(a) => {
                    definition.activated.push(a);
                    labels.activated.push(label);
                }
            }
        }
        Ok(())
    }
}

type Build = fn(&Instance<'_>) -> Result<Vec<Piece>, Failure>;

struct Row {
    /// The parameters it prints, by archived field name: one of these lists.
    parts: &'static [&'static [&'static str]],
    /// What its abilities call the object: "this permanent" or "this
    /// creature".
    holder: KeywordHolder,
    build: Option<Build>,
    /// It changes how its card is cast, or its characteristics: the printed
    /// block lowers it (`face::keywords_block`).
    casting: bool,
}

const NONE: &[&[&str]] = &[&[]];
const COST: &[&[&str]] = &[&["cost"]];
const FROM: &[&[&str]] = &[&["from"]];
const FILTER: &[&[&str]] = &[&["filter"]];
const NUMBER: &[&[&str]] = &[&["amount"]];
/// A number, or X and what it is.
const NUMBER_OR_X: &[&[&str]] = &[&["amount"], &["amount", "bindings"]];
const NUMBER_COST: &[&[&str]] = &[&["amount", "cost"]];

/// A keyword that is only its name.
const NAME: Row = Row {
    parts: NONE,
    holder: KeywordHolder::Any,
    build: None,
    casting: false,
};

/// A keyword the printed block lowers.
const fn casting(parts: &'static [&'static [&'static str]]) -> Row {
    Row {
        parts,
        casting: true,
        ..NAME
    }
}

/// A keyword of any object.
const fn any(parts: &'static [&'static [&'static str]], build: Build) -> Row {
    Row {
        parts,
        build: Some(build),
        ..NAME
    }
}

const fn permanent(parts: &'static [&'static [&'static str]], build: Build) -> Row {
    Row {
        holder: KeywordHolder::Permanent,
        ..any(parts, build)
    }
}

const fn creature(parts: &'static [&'static [&'static str]], build: Build) -> Row {
    Row {
        holder: KeywordHolder::Creature,
        ..any(parts, build)
    }
}

fn row(name: K) -> Option<Row> {
    Some(match name {
        K::Prototype => Row {
            holder: KeywordHolder::Creature,
            ..casting(&[&["cost", "prototype"]])
        },
        K::Toxic => Row {
            parts: NUMBER,
            holder: KeywordHolder::Creature,
            ..NAME
        },
        K::ReadAhead => permanent(NONE, read_ahead),
        K::HexproofFrom => Row {
            parts: FROM,
            holder: KeywordHolder::Permanent,
            ..NAME
        },
        K::Landwalk => Row {
            parts: FILTER,
            holder: KeywordHolder::Creature,
            ..NAME
        },
        _ if name.basic_landwalk_type().is_some() => Row {
            parts: &[&["filter"], &[]],
            ..NAME
        },
        _ if name.facts().whole || name.deck_construction() && name != K::PartnerWith => NAME,
        K::PartnerWith => any(&[&["pairedWith"]], partner_with),

        K::Dredge => any(NUMBER, |i| {
            let n = i.n()?;
            if n == 0 || i.line.is_none() {
                return Err(i.refuse("printed positive amount"));
            }
            Ok(vec![Piece::Static(StaticAbility::dredge(
                i64::from(n).into(),
            ))])
        }),
        K::Affinity => any(FILTER, affinity),
        K::SplitSecond => any(NONE, split_second),
        K::Undaunted => any(NONE, undaunted),
        K::Cascade | K::Demonstrate | K::Gravestorm | K::Storm => any(NONE, own_cast_trigger),

        K::Cycling => any(COST, cycling),
        K::Embalm | K::Eternalize => any(COST, graveyard_copy),
        K::Encore => any(COST, encore),
        K::Ninjutsu => any(COST, ninjutsu),
        K::Recover => any(COST, recover),
        K::Reinforce => any(NUMBER_COST, reinforce),
        K::Scavenge => any(COST, scavenge),
        K::Transmute => any(COST, transmute),
        K::Typecycling => any(&[&["cost", "filter"]], typecycling),

        K::Craft => permanent(&[&["cost", "materials"]], craft),
        K::Crew => permanent(NUMBER, crew),
        K::Saddle => permanent(NUMBER, saddle),
        K::Station => permanent(NONE, station),
        K::Equip => permanent(
            &[
                &["cost"],
                &["cost", "costModifications"],
                &["cost", "filter"],
                &["cost", "restriction"],
            ],
            equip,
        ),
        K::Reconfigure => permanent(COST, reconfigure),
        K::LevelUp | K::Outlast => permanent(COST, counter_activation),
        K::Unearth => permanent(COST, unearth),

        K::Bushido | K::Rampage | K::Afflict | K::Annihilator => creature(NUMBER, combat_trigger),
        K::BattleCry
        | K::Decayed
        | K::Dethrone
        | K::Flanking
        | K::Melee
        | K::Mentor
        | K::Myriad
        | K::Training => creature(NONE, combat_trigger),
        K::Firebending | K::Mobilize => creature(NUMBER_OR_X, combat_trigger),
        K::Frenzy | K::Poisonous | K::Renown => creature(NUMBER, combat_trigger),
        K::Ingest | K::Provoke => creature(NONE, combat_trigger),
        K::Exalted => permanent(NONE, combat_trigger),
        K::Prowess => creature(NONE, cast_trigger),
        K::Increment => permanent(NONE, cast_trigger),
        K::Extort => permanent(NONE, cast_trigger),
        K::Echo => permanent(COST, echo),
        K::CumulativeUpkeep => permanent(COST, cumulative_upkeep),
        K::Ward => permanent(COST, ward),

        K::Afterlife | K::Modular | K::Soulshift => permanent(NUMBER, death_trigger),
        K::Persist | K::Undying => permanent(NONE, death_trigger),
        K::Fabricate | K::Graft => permanent(NUMBER, entry_trigger),
        K::Bloodthirst => permanent(NUMBER, bloodthirst),
        K::Devour => permanent(
            &[&["amount"], &["filter", "amount"], &["amount", "filter"]],
            devour,
        ),
        K::Amplify => permanent(NUMBER, amplify),
        K::Backup => creature(NUMBER, backup),
        K::Champion => permanent(FILTER, champion),
        K::Riot | K::Unleash => permanent(NONE, counters_or),
        K::Tribute => permanent(NUMBER, tribute),
        K::Cipher => any(NONE, encoded),
        K::Soulbond => creature(NONE, entry_trigger),
        K::Evolve | K::Exploit | K::Ravenous => permanent(NONE, entry_trigger),
        K::ForMirrodin | K::JobSelect | K::LivingWeapon => permanent(NONE, token_equipment),
        K::Hideaway => permanent(NUMBER, entry_trigger),
        K::Sunburst => permanent(NONE, sunburst),
        K::UmbraArmor => permanent(NONE, umbra_armor),
        K::Vanishing => permanent(NUMBER, vanishing),
        K::Fading => permanent(NUMBER, fading),

        K::Suspend => Row {
            casting: true,
            // CR 702.62a: an effect can give it to an exiled card by name.
            ..any(&[&["amount", "cost"], &[]], suspended)
        },
        K::Aftermath
        | K::Bargain
        | K::Changeling
        | K::Conspire
        | K::Convoke
        | K::Delve
        | K::Devoid
        | K::Fuse
        | K::Improvise
        | K::JumpStart
        | K::Rebound
        | K::Retrace => casting(NONE),
        K::Casualty | K::Teamwork => casting(NUMBER),
        K::Gift => casting(&[&["gift"]]),
        K::Kicker => casting(&[&["cost"], &["additionalCosts"]]),
        K::Enchant => casting(&[&["filter"], &["enchantPlayer"]]),
        K::Awaken | K::Impending => casting(NUMBER_COST),
        // CR 702.187c: a land's has no cost.
        K::Mayhem => casting(&[&["cost"], &[]]),
        K::Bestow
        | K::Blitz
        | K::Buyback
        | K::Cleave
        | K::Dash
        | K::Disguise
        | K::Disturb
        | K::Emerge
        | K::Entwine
        | K::Escalate
        | K::Escape
        | K::Evoke
        | K::Flashback
        | K::Foretell
        | K::Freerunning
        | K::Harmonize
        | K::Madness
        | K::Megamorph
        | K::Miracle
        | K::Morph
        | K::Multikicker
        | K::Mutate
        | K::Offspring
        | K::Overload
        | K::Plot
        | K::Prowl
        | K::Replicate
        | K::Sneak
        | K::Spectacle
        | K::Squad
        | K::Surge
        | K::Warp
        | K::WebSlinging => casting(COST),
        // No row yet: the card is refused by name.
        _ => return None,
    })
}

/// The name of one instance. CR 702.14a, 702.11d: a landwalk's is that of
/// its land if that is one basic land type, and "hexproof from" is its own.
/// `None` for a name without a row and for protection, which is several.
pub(crate) fn named(keyword: &ast::KeywordInstance) -> Option<K> {
    match (keyword.keyword.as_str(), keyword.filter.as_deref()) {
        ("landwalk", Some(filter)) => basic_landwalk(filter).or(Some(K::Landwalk)),
        ("hexproof", _) if keyword.from.is_some() => Some(K::HexproofFrom),
        (name, _) => K::named(name).filter(|name| row(*name).is_some()),
    }
}

/// CR 702.14a,c, 305.6: "[basic land type]walk", landwalk for a land with one
/// basic land subtype.
fn basic_landwalk(filter: &ast::ObjectFilter) -> Option<K> {
    if present_fields(filter) != ["types", "subtypes"] || strings(&filter.types) != ["land"] {
        return None;
    }
    let [subtype] = strings(&filter.subtypes) else {
        return None;
    };
    K::named(&format!("{}walk", subtype.to_ascii_lowercase()))
}

/// CR 702.14a: the quality of a landwalk's land.
fn walked_land(filter: &ast::ObjectFilter) -> Option<Pred> {
    let mut atoms = match strings(&filter.types) {
        [land] if land == "land" => vec![],
        [a, b] if [a.as_str(), b] == ["land", "artifact"] => vec![Atom::Type {
            kind: CardKind::Artifact,
        }],
        _ => return None,
    };
    if (present_fields(filter).iter()).any(|field| {
        !matches!(
            *field,
            "types" | "subtypes" | "supertypes" | "non_supertypes"
        )
    }) {
        return None;
    }
    for supertype in strings(&filter.supertypes) {
        atoms.push(Atom::Supertype {
            supertype: kir::Supertype::named(supertype)
                .filter(|word| *word != kir::Supertype::Basic)?,
        });
    }
    match strings(&filter.non_supertypes) {
        [] => {}
        [basic] if basic == "basic" => atoms.push(Atom::isnt(Atom::Supertype {
            supertype: kir::Supertype::Basic,
        })),
        _ => return None,
    }
    match strings(&filter.subtypes) {
        [] => {}
        [subtype] => atoms.push(Atom::Subtype {
            subtype: subtype.clone(),
        }),
        _ => return None,
    }
    Some(Pred(atoms)).filter(|land| !land.is_empty())
}

/// CR 702.11d,g: hexproof from each printed quality, and the printed words.
/// A list of card types in one quality is one hexproof for each.
fn hexproof_from(from: &[ast::ProtectionScope]) -> Result<(Vec<Pred>, String), String> {
    if let [ast::ProtectionScope::Filter(scope)] = from
        && let Some(kinds) = alternatives(&scope.filter)
    {
        let mut qualities = vec![];
        for kind in kinds {
            qualities.push(
                Printed::event()
                    .describe(kind, Thing::Source)
                    .map_err(|_| "filter")?,
            );
        }
        let mut names = (qualities.iter())
            .map(|q| kir::nouns::quality(q).ok_or("unspellable_quality"))
            .collect::<Result<Vec<_>, _>>()?;
        let last = names.pop().ok_or("empty")?;
        let comma = if names.len() > 1 { "," } else { "" };
        let words = format!("{}{comma} and {last}", names.join(", "));
        return Ok((qualities, words));
    }
    let p = protection(from, true)?;
    if !p.dynamic.is_empty() {
        return Err("quality".into());
    }
    let colors = (p.keywords.iter()).filter_map(|k| k.fixed_protection_color());
    let colors = colors.map(|color| Pred(vec![Atom::Color { color }]));
    let words = p.words();
    Ok((colors.chain(p.qualities).collect(), words))
}

/// "A, B, or C" of a filter that says nothing else.
pub(super) fn alternatives(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    match present_fields(filter)[..] {
        ["all_of"] => match filter.all_of.as_deref()? {
            [one] => alternatives(one),
            _ => None,
        },
        ["any_of"] => filter.any_of.as_deref().filter(|any| any.len() > 1),
        _ => None,
    }
}

/// CR 702.6a: whether its one restriction is "once each turn".
pub(in crate::compose) fn once_each_turn(keyword: &ast::KeywordInstance) -> Option<()> {
    matches!(
        keyword.restriction.as_deref(),
        Some(ast::ActivationRestriction::OnceEachTurn(_))
    )
    .then_some(())
}

/// The printed words of a keyword whose quality its rule reads.
pub(in crate::compose) fn quality_phrase(keyword: &ast::KeywordInstance) -> Option<String> {
    match named(keyword)? {
        K::HexproofFrom => {
            let (_, words) = hexproof_from(keyword.from.as_deref()?).ok()?;
            Some(format!("hexproof from {words}"))
        }
        name @ K::Landwalk => Keyword {
            quality: Some(walked_land(keyword.filter.as_deref()?)?),
            ..name.into()
        }
        .words(),
        name => name.basic_landwalk_type().map(|_| name.name().into()),
    }
}

/// CR 113.10-11: a keyword named without any number, cost or quality but the
/// land of a landwalk.
pub(crate) fn alone(keyword: &ast::KeywordInstance) -> Option<K> {
    let name = named(keyword)?;
    let parts = parameters(keyword);
    (parts.is_empty() || name.basic_landwalk_type().is_some() && parts == ["filter"])
        .then_some(name)
}

/// Whether the printed block of `keyword` lowers it.
pub(in crate::compose) fn casts(keyword: &ast::KeywordInstance) -> bool {
    named(keyword).and_then(row).is_some_and(|row| row.casting)
}

/// What an object with this keyword has. Every site calls this, and nothing
/// else turns a printed name into a keyword.
pub(crate) fn expand(instance: &Instance<'_>) -> Result<Recipe, Failure> {
    for_face(instance, false)
}

pub(crate) fn for_face(instance: &Instance<'_>, spell: bool) -> Result<Recipe, Failure> {
    let keyword = instance.keyword;
    if keyword.keyword == "protection" {
        return protected(instance);
    }
    if let Some(reason) = missing_machinery(&keyword.keyword) {
        return Err(unsupported("keyword", reason));
    }
    let found = named(keyword).and_then(|name| Some((name, row(name)?)));
    let Some((name, row)) = found else {
        let name = &keyword.keyword;
        return Err(unsupported("keyword", format!("keyword:{name}")));
    };
    let parts = parameters(keyword);
    if !row.parts.contains(&parts.as_slice()) {
        let unread = (parts.iter()).find(|field| !row.parts.iter().any(|p| p.contains(field)));
        let field = unread.unwrap_or(&"missing_parameter");
        return Err(instance.refuse(&format!("field:{field}")));
    }
    // A fixed positive N; other amounts are not read. "X" is what
    // bloodthirst, or the line itself, defines it as.
    if keyword.amount.is_some()
        && keyword.bindings.is_none()
        && !(matches!(name, K::Bloodthirst | K::Reinforce) && is_x(keyword))
    {
        instance.n()?;
    }
    if spell && name == K::Ascend {
        return Ok(Recipe {
            pieces: vec![Piece::Spell(kir::Node::ascend())],
            ..Default::default()
        });
    }
    if name == K::Cipher && !spell {
        return Err(instance.refuse("spell"));
    }
    let holds = match row.holder {
        KeywordHolder::Any => true,
        KeywordHolder::Permanent => instance.holder.permanent,
        KeywordHolder::Creature => instance.holder.creature,
    };
    if !holds {
        return Err(instance.refuse("source"));
    }
    if name == K::Prototype && instance.line.is_none() {
        return Err(instance.refuse("printed_box_required"));
    }
    let mut pieces = match row.build {
        Some(build) => build(instance)?,
        None => vec![],
    };
    for piece in &mut pieces {
        if let Piece::Activated(ability) = piece {
            ability.keyword = Some(name);
        }
    }
    // Any other number is read by the abilities it stands for.
    let amount = match name.facts().adds_up {
        true => Some(Quantity::from(i64::from(instance.n()?))),
        false => None,
    };
    let one = |quality| Keyword {
        name,
        amount: amount.clone(),
        quality,
    };
    let quality = || instance.refuse("quality");
    let keywords = match (name, keyword.from.as_deref(), keyword.filter.as_deref()) {
        (K::HexproofFrom, Some(from), _) => {
            let (qualities, _) = hexproof_from(from).map_err(|_| quality())?;
            qualities.into_iter().map(|q| one(Some(q))).collect()
        }
        (K::Landwalk, _, Some(land)) => {
            vec![one(Some(walked_land(land).ok_or_else(quality)?))]
        }
        _ => vec![one(None)],
    };
    let keywords = if spell && name == K::Cipher {
        Vec::new()
    } else {
        keywords
    };
    Ok(Recipe {
        keywords,
        qualities: vec![],
        pieces,
    })
}

/// CR 702.16a,g: the colours are keywords of their own.
fn protected(instance: &Instance<'_>) -> Result<Recipe, Failure> {
    let refuse = |why: &str| instance.refuse(why);
    if parameters(instance.keyword) != ["from"] {
        return Err(refuse("field:missing_parameter"));
    }
    let from = instance.keyword.from.as_deref().unwrap_or_default();
    let p = protection(from, true).map_err(|why| refuse(&why))?;
    if !p.dynamic.is_empty() {
        return Err(refuse("static-grant-only"));
    }
    Ok(Recipe {
        keywords: p.keywords.into_iter().map(Keyword::from).collect(),
        qualities: p.qualities,
        pieces: vec![],
    })
}

/// CR 702.99a. The trigger belongs to the host. Its grantor is the
/// particular card in exile, including after the trigger has been stacked.
fn encoded(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Amount, Node, Past, Permit, PlayPrice, Ref, SetExpr, Verb};
    let you = PlayerExpr::you(Context::Triggered);
    let copy = Node::Do(Verb::CopyCard {
        what: SetExpr::One {
            object: Ref::Grantor,
        },
        count: Amount::fixed(1),
    })
    .keep(0);
    let permit = Permit::cast_one(
        SetExpr::Past {
            of: Past::Step { id: 0 },
            reached: Some(kir::ZoneExpr::Exile),
            filter: Pred::default(),
        },
        you.clone(),
        PlayPrice::free(),
    );
    let offer = Node::Optional {
        chooser: you,
        up_to: false,
        node: Box::new(Node::Seq(vec![copy, Node::Do(Verb::Play { permit })])),
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(offer, i.block));
    let event = EventPattern::DealsDamage {
        source: Pred::source(),
        dealer: kir::DamageDealer::Permanent,
        kind: kir::DamageKindFilter::Combat,
        recipient: Some(PlayerExpr::EachPlayer),
        permanent_recipient: None,
    };
    let grant = kir::Change::GrantAbility {
        ability: kir::GrantedAbility::Triggered(trigger_on(event, program)),
    };
    Ok(vec![
        Piece::Spell(Node::encode_choice()),
        Piece::Static(StaticAbility {
            functioning_zone: FunctioningZone::Exile,
            effect: kir::StaticEffect::continuous(kir::Scope::encoded_host(), vec![grant]),
        }),
    ])
}
