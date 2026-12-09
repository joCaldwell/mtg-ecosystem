//! Rust account of AST-local references: the general block prover.
//!
//! **Supported.** Every parsed face of the card, with one archived line per
//! ability block, each block a spell, activated, triggered, static, chapter,
//! loyalty or keyword block built only from the typed variants
//! [`unadmitted`] admits; each variant's fields are its lowerer's, which
//! reads the complete instruction or rejects. Each reference resolves
//! locally, from the AST and the printed text alone:
//!
//! | AST reference | Account | Rules |
//! | --- | --- | --- |
//! | `this`/`self` | the source | CR 201.5 |
//! | `target`, `target-player`/`-opponent`, `any-target` | a target slot, one per distinct selection in printed order | CR 115.1, 601.2c |
//! | a filter, `each`, `all`, zone cards, a commander; each/an opponent, each other player (no teams: each opponent), a player, a controller or owner relation | an evaluated selection | CR 102.2, 102.3, 109.4, 608.2h |
//! | `you`, and "you"/"your" in a control, owner, turn or phase relation | the block's controller | CR 109.5 |
//! | every cost's payer; `{T}`'s source; a milled or discarded-hand cost's zone owner | the controller; the source | CR 118.1, 601.2h, 602.2b |
//! | an unprinted creator or recipient of tokens, counters or a zone move; your (next) turn | the controller | CR 109.5, 111.2 |
//! | "other"/"another" | the source | CR 109.2, 201.5 |
//! | `{Q}`'s source; a "you attack" trigger's attacker | the source; the controller | CR 107.6, 508.1 |
//! | an announced `{X}` of an activation cost; another `{X}` or X of a sentence that says "where X is" | the announced X; the bound value | CR 107.3a, 107.3m |
//! | a ward cost's payer | the player whose spell or ability targets the source | CR 702.21a |
//! | an entry static's filter; what happens as the permanent enters | the static's controller; the entering controller | CR 109.5, 614.12 |
//! | "under its owner's control", "its owner's library" | the moved object's owner | CR 110.2a |
//! | defending player | the attacker's defending player | CR 506.2, 508.1b |
//! | "they" in the object of an each-player or each-opponent instruction | that instruction's own player, read per member | CR 608.2c |
//! | a cost to attack's payer and counted attackers, read whole by its lowerer | the attacking creatures' controller | CR 508.1d, 508.1h |
//! | an ability a static grants in quotes | its own block's account, scoped to it | CR 113.10 |
//! | "it"/"that"/"them" | the one antecedent below | CR 608.2c |
//!
//! A pronoun's antecedent is the direct object of an earlier instruction,
//! the trigger's object, a blocker a "becomes blocked by" trigger names,
//! the cast spell a trigger describes when the noun restates its class, or
//! the source (CR 603.2, 608.2c). It is read within its mode (CR 700.2);
//! a condition's objects (CR 603.4), the step's own selection under its
//! chooser (CR 701.21a) and a cost's objects (CR 601.2h, 602.2b) yield to
//! the instructions' objects; a noun restating card types prefers the
//! antecedent described with them; an instant or sorcery spell is never
//! "them" or a permanent's noun; "that card" is the card a permanent was
//! (CR 109.2, 608.2h); "it" after "from among them" is the selected card,
//! and "one" of the cards a search found leaves "the other" as the rest
//! (CR 608.2c, 701.23a).
//! "It's still a land." completes the sentence that added the type
//! (CR 205.1b), and a token's restated characteristics fold into its
//! creation (CR 111.4).
//!
//! The controller role is the block's: a spell's controller, a static
//! ability's controller, or (activated, triggered, chapter, loyalty and
//! activated or triggered keyword abilities, CR 702) the ability's.
//!
//! **Rejected shapes reject the card**, located at `account` with their
//! reason: a variant outside the admitted ones (`vocabulary:<field>=<tag>`),
//! an instruction outside a step list or self-replacement (`scope:<field>`)
//! or an unread keyword printing (`keyword:<field>`); another pronoun, or a
//! relation field's player word (`relation:<field>=<word>`); a
//! nested ability other than a quoted grant, or a delayed or reflexive
//! trigger whose instructions take unproved relations or bound values;
//! only a reflexive body after fixed mana payment or the source's death-event
//! exile may name its own targets (CR 603.7, 603.12). A pronoun inside a delayed trigger whose event
//! has an object (CR 603.7c); more than one binding or an unannounced X; a
//! keyword cost of a static keyword; a payer chosen at resolution ("unless
//! any player pays"); intrinsic payment choices; an entry, alternative-cost
//! or permission static that names its player. "Other" excludes the source
//! only in a permanent's ability (CR 110.4), before any instruction or other
//! named object, while the source has not left (CR 400.7); in a cost, only
//! as a sacrifice cost's own exclusion. A pronoun with no antecedent above,
//! or more than one, rejects, as does one named in its own instruction's
//! amount; the account names none once an instruction has moved an object
//! (CR 400.7). Objects an instruction introduces ("create a token", "mill
//! three cards") are candidates for the instructions after it; a keyword
//! action that prints no noun for its objects (scry, investigate)
//! introduces none (CR 207.2a). After a cost moved the source, "it" names the source
//! only as a damage source, by its last known information (CR 608.2h).
//! "If you do"/"If you don't" follows exactly one optional instruction of
//! the preceding sentence (CR 608.2c-d); "If you do" also follows a bare
//! mandatory sacrifice, which may find nothing to sacrifice (CR 701.21a;
//! Victimize). A move or introduced object hides earlier antecedents only
//! within its own mode (CR 700.2). "That many" after one player's discard
//! counts the cards that instruction discarded (CR 608.2c; Tolarian Winds,
//! Heartwarming Redemption). The first instruction of an ordinary trigger
//! can name the event's amount if its checked pattern supplies one. Another
//! mention after that reader keeps its antecedent. An each-player producer
//! needs per-player results.
//!
//! "That player" names one player (CR 603.2, 603.10a, 608.2c, 608.2h):
//!
//! - the trigger's player, such as the one a combat-damage trigger dealt
//!   damage to (Balefire Dragon);
//! - the controller of an ungrouped opponent-controlled event object, as it
//!   was at the event (Massacre Wurm, Assault Intercessor, Polluted Bonds,
//!   Sardian Avenger);
//! - the controller of an opponent-controlled target or the owner of an
//!   opponent's graveyard card, read from last known information (Dalek
//!   Drone, Volatile Fault, Carrion Locust);
//! - the player an earlier "the owner of target permanent" named (Chaos
//!   Warp).
//!
//! Two of these at once, or a per-player "each opponent … that player",
//! rejects. An object a move put into a library is hidden (CR 400.2) and
//! is no later instruction's or card test's antecedent. Each alternative of
//! "this creature or another creature … enters/dies" proves the same
//! event-object role at its printed subject.
//!
//! **Proof.** Steps are every step's effect, structural effects scoped as
//! members, nested abilities, iterations, replacements or continuous
//! effects. Spans read the printed line at its top-level clause boundaries
//! (outside quotes and parentheses): an ability word's label (CR 207.2c);
//! a cost through its colon (CR 602.1), a trigger condition through its
//! first clause comma, past list commas and an intervening "if" (CR 603.1,
//! 603.4), chapter numerals (CR 715.2b); one sentence per effect, with
//! "Spend this mana only …", "If that mana is spent …", "It can't be
//! regenerated." and an "… instead" self-replacement completing the
//! sentence before them and activation or trigger limits belonging to the
//! block's other fields; and one modal bullet per option (CR 700.2).
//! Keyword lines must spell their keywords
//! ([`printed_keywords`](super::printed_keywords)). The words of a clause
//! are the pinned grammar's reading of it; the proof checks the clause
//! structure the account certifies. A text, count or keyword line that
//! disagrees with the AST rejects.
//!
//! **Use.** Composition takes this account for every card; a declined card
//! rejects with no fallback.
use super::*;
use crate::resolution::{AbilityPaths, mode_split};
use crate::resolution::{
    BlockResolutionSpans, ControllerRole, LitBullet, LitSelection, PlayerRelation, RefEntry,
    RefEntryDerived, RefEntryDerivedDerived, RefEntryEvaluated, RefEntryRef, ResolvedRef,
    ResolvedRefAnnouncedX, ResolvedRefAttachedTo, ResolvedRefBoundVar, ResolvedRefController,
    ResolvedRefEventObject, ResolvedRefEventPlayer, ResolvedRefLinkedResult, ResolvedRefSource,
    ResolvedRefStepResult, ResolvedRefTarget, SpanCertificate, SpanFields, SpanSegment,
    SpanSegmentFields, SpanSegmentTrivia, StepResultRole, entry_path,
};
use crate::rules::{each_other_player, listed_player_group};

mod discourse;
mod object_evidence;
use discourse::{Anaphor, Candidate, Named, PlayerAnaphor, PlayerRow, Pronoun};

/// The account Rust proves for `card` with each face's typed abilities,
/// decoded once, or the located shape it declines, which rejects the card.
pub(super) fn account(
    card: &CardSource,
) -> Result<(resolution::Resolution, Vec<Vec<ast::Ability>>), Failure> {
    let mut faces = Vec::with_capacity(card.faces.len());
    let mut abilities = Vec::with_capacity(card.faces.len());
    for (index, (source, face)) in card.faces.iter().enumerate() {
        super::probe::at_face(index);
        let blocks = match face_account(source, face)? {
            Ok((blocks, typed)) => {
                abilities.push(typed);
                blocks
            }
            Err(Decline(reason)) => {
                return Err(unsupported("account", format!("account:{reason}")));
            }
        };
        faces.push(resolution::FaceResolution {
            source_face_index: i64::try_from(index).expect("card face index fits i64"),
            blocks: Some(blocks),
        });
    }
    super::probe::proved();
    let account = resolution::CardResolution {
        artifact_kind: resolution::LitOracleResolution::OracleResolution,
        schema_version: ast::Int,
        faces,
    };
    #[cfg(test)]
    crate::reference_trace::record_proved_account(|| {
        serde_json::to_value(&account).expect("account is serializable")
    });
    Ok((resolution::Resolution::proved(account), abilities))
}

type FaceAccount = (Vec<resolution::BlockResolution>, Vec<ast::Ability>);

fn face_account(source: &SourceFace, face: &ParseResult) -> Result<Proof<FaceAccount>, Failure> {
    if !face.ok || face.lines.iter().any(|line| !line.ok) {
        return Ok(Err(no("face:unparsed")));
    }
    let Ok(typed) = decode::<Vec<ast::Ability>>(face.abilities.get(), "abilities") else {
        return Ok(Err(no("face:abilities")));
    };
    if typed.len() != face.lines.len() {
        return Ok(Err(no("face:line-count")));
    }
    let permanent = permanent(&source.type_line);
    let entry_choices = entry_choices(&typed);
    let cost_sacrifice = cost_sacrifice(&typed);
    let linked_exile = linked_exile::pair(&typed);
    let linked_reads: Vec<_> = (0..typed.len())
        .map(|block| linked_exile::read_operands(&typed, block))
        .collect();
    let mut blocks = Vec::with_capacity(typed.len());
    for (block, (typed, line)) in typed.iter().zip(&face.lines).enumerate() {
        super::probe::at_block(block);
        if let ast::Ability::Triggered(ability) = typed
            && matches!(ability.trigger.as_ref(), ast::Trigger::Attacks(attack) if attack.grouping.is_some())
        {
            // A grouped attack needs a defending-seat group before its body
            // can refer to the attackers. Report the unread event field first.
            super::events::typed_fields(&ability.trigger)?;
        }
        // CR 106.6: a mana ability's spending rider in one of the exact
        // forms the mana-rider lowerer reads whole ("that spell can't be
        // countered") is read without its references; its steps stay in
        // the block's step map.
        // CR 508.1h: so is an attack-cost rule in the form its lowerer
        // reads whole.
        let omit = crate::resolution::closed_subtree(typed);
        let mut paths = AbilityPaths::new(typed);
        let attached_attack = attached_player::whole_operands(typed);
        let mut whole = attached_attack.clone();
        whole.extend(omit.map(str::to_owned));
        whole.extend(crate::rules::cast_keyword_operands(typed));
        if linked_exile.is_some_and(|(_, leave)| leave == block) {
            whole.extend(linked_exile::RETURN_OPERANDS.map(str::to_owned));
        }
        whole.extend(linked_reads[block].iter().cloned());
        for operand in &whole {
            paths.omit_subtree(operand);
        }
        let tree = Tree::new_omitting(typed, &whole);
        if let Err(decline) = unadmitted(&tree) {
            return Ok(Err(decline));
        }
        let linked: Vec<_> = entry_choices
            .iter()
            .filter(|c| c.block != block)
            .cloned()
            .collect();
        let mut refs = match refs(
            &paths,
            &tree,
            &line.node_starts,
            permanent,
            source.mana_cost.contains("{X}"),
            &linked,
            cost_sacrifice.as_ref(),
        ) {
            Ok(refs) => refs,
            Err(decline) => return Ok(Err(decline)),
        };
        // CR 508.3a: these complete operands name the declaring opponent
        // when the event is an attack on the Aura's enchanted player.
        refs.extend(
            attached_attack
                .into_iter()
                .filter(|path| path.starts_with("/effects/") && path.ends_with("/who"))
                .map(|path| {
                    reference_entry(
                        path,
                        kernel_player_ref(mtg_contracts::kir::EventPlayerRole::AttackingOpponent),
                    )
                }),
        );
        refs.sort_by(|a, b| entry_path(a).cmp(entry_path(b)));
        if let Err(decline) = source_nouns(&paths, &source.type_line, permanent) {
            return Ok(Err(decline));
        }
        let fields = SpanFields::new(typed);
        let spans = match spans(typed, &fields, &line.text) {
            Ok(spans) => spans,
            Err(decline) => return Ok(Err(decline)),
        };
        if let Err(decline) = printed_symbols(&fields, &tree, line, &spans, &paths, &refs) {
            return Ok(Err(decline));
        }
        if let Err(reason) = super::printed::action_operands(typed, &line.text, &spans) {
            return Ok(Err(no(&reason)));
        }
        if let ast::Ability::Keywords(block) = typed
            && !printed_keywords::proved(block, line)?
        {
            let reason = block
                .keywords
                .iter()
                .find_map(keywords::unproved_form)
                .unwrap_or_else(|| "keywords:unspelled".into());
            return Ok(Err(no(&reason)));
        }
        blocks.push(resolution::BlockResolution {
            refs,
            steps: resolution::step_entries(typed)?,
            spans: Box::new(spans),
        });
    }
    Ok(Ok((blocks, typed)))
}

/// A choice an instruction makes: its block, step and category.
#[derive(Clone)]
struct Choice {
    block: usize,
    step: String,
    category: String,
}

/// CR 614.12, 607.2d: the choices "as this enters" abilities make, which the
/// face's other abilities name as "the chosen" value. A static group's
/// sentences ("This land enters tapped. As it enters, choose a color") are
/// one block, so an "as this enters" member is an entry block too.
fn entry_choices(abilities: &[ast::Ability]) -> Vec<Choice> {
    let entry = |effect: &ast::StaticEffect| match effect {
        ast::StaticEffect::AsEnters(_) => true,
        ast::StaticEffect::Group(group) => group
            .effects
            .iter()
            .any(|member| matches!(member, ast::StaticEffect::AsEnters(_))),
        _ => false,
    };
    let mut choices = vec![];
    for (block, ability) in abilities.iter().enumerate() {
        if let ast::Ability::Static(static_ability) = ability
            && entry(&static_ability.effect)
        {
            let evidence = ScalarEvidence::new(ability);
            choices.extend(evidence.made.into_iter().map(|(step, category)| Choice {
                block,
                step,
                category: category.to_owned(),
            }));
        }
    }
    choices
}

/// CR 601.2b, 601.2h, 118.8: the one object a spell's additional cost
/// records, when the face's additional costs are exactly one mandatory term
/// and it sacrifices one selected permanent. Any other term, or more than
/// one, records no single object "the sacrificed creature" can name.
fn cost_sacrifice(abilities: &[ast::Ability]) -> Option<Choice> {
    let mut terms = abilities.iter().enumerate().flat_map(|(block, ability)| {
        let (costs, optional) = match ability {
            ast::Ability::AdditionalCost(cost) => (cost.costs.as_slice(), cost.optional.is_some()),
            _ => (&[][..], false),
        };
        costs
            .iter()
            .enumerate()
            .map(move |(index, cost)| (block, index, cost, optional))
    });
    let (block, index, cost, optional) = terms.next()?;
    if terms.next().is_some() || optional || !object_evidence::selects_sacrifice(Some(cost), None) {
        return None;
    }
    Some(Choice {
        block,
        step: format!("/costs/{index}/what"),
        category: "sacrifice".into(),
    })
}

/// "The chosen" value a carrier names (CR 607.2d).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Chosen<'a> {
    /// The chosen type, of whichever type category the choice made.
    Type,
    /// The chosen value of one category.
    Value(Option<&'a str>),
}

/// Whether "the chosen" value names a choice of `category`.
fn names_choice(chosen: Chosen<'_>, category: &str) -> bool {
    match chosen {
        Chosen::Type => category.ends_with("type"),
        Chosen::Value(named) => named == Some(category),
    }
}

/// The typed facts a block's archived strings establish: each instruction
/// that chooses a value (CR 607.2d) with its category, each "the chosen"
/// carrier, and each mana cost or production that prints `{X}`.
struct ScalarEvidence<'a> {
    made: BTreeMap<String, &'a str>,
    named: BTreeMap<String, Chosen<'a>>,
    x_symbols: BTreeSet<String>,
}

impl<'a> ScalarEvidence<'a> {
    fn new(ability: &'a ast::Ability) -> Self {
        let mut choosers = BTreeSet::new();
        ability.visit_operands(|path, node| {
            if let ast::AbilityNode::Effect(effect) = node
                && effect.tag() == "choose-value"
            {
                choosers.insert(path.to_owned());
            }
        });
        let mut made = BTreeMap::new();
        let mut kinds = BTreeMap::new();
        let mut categories = BTreeMap::new();
        let mut x_symbols = BTreeSet::new();
        ability.visit_scalars(|path, value, place| {
            let Some((parent, key)) = path.rsplit_once('/') else {
                return;
            };
            match place {
                ast::ScalarPlace::Member if key == "category" => {
                    if choosers.contains(parent) {
                        made.insert(parent.to_owned(), value);
                    }
                    categories.insert(parent.to_owned(), value);
                }
                ast::ScalarPlace::Member if key == "choice" => {
                    let chosen = match value {
                        "chosen-type" => Some(true),
                        "chosen-value" => Some(false),
                        _ => None,
                    };
                    if let Some(chosen) = chosen {
                        kinds.insert(parent.to_owned(), chosen);
                    }
                }
                ast::ScalarPlace::ListItem if value == "X" => {
                    if let Some(carrier) = parent.strip_suffix("/symbols") {
                        x_symbols.insert(carrier.to_owned());
                    }
                }
                _ => {}
            }
        });
        let named = kinds
            .into_iter()
            .map(|(path, chosen_type)| {
                let chosen = if chosen_type {
                    Chosen::Type
                } else {
                    Chosen::Value(categories.get(&path).copied())
                };
                (path, chosen)
            })
            .collect();
        Self {
            made,
            named,
            x_symbols,
        }
    }
}

/// CR 201.5, 700.7: "this <noun>" names the source, whatever qualities it
/// has when the instruction is performed. Which object the phrase
/// identifies is decided here, once, from the face's own type line
/// (CR 205.2-205.3): the noun is one of its card types or subtypes, or
/// "permanent" on a permanent face (CR 110.4). A noun that says more than
/// identity keeps its own reader: "spell", "card" (CR 108.2), "token",
/// "emblem" and "ability" (CR 113.1c). Any other noun (a type the card
/// gives itself, another face's type, a misparse) is no proof that the
/// phrase is the source. A quoted ability's "this" is its holder
/// (CR 113.10), whose types the face does not print.
fn source_nouns(paths: &AbilityPaths<'_>, type_line: &str, permanent: bool) -> Proof<()> {
    let words = || type_line.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\''));
    for (path, node) in paths.nodes() {
        let ast::AbilityNode::Object(ast::ObjectRef::This(this)) = node else {
            continue;
        };
        if in_quoted(path) {
            continue;
        }
        let noun = this.noun.as_str();
        let names = matches!(noun, "spell" | "card" | "token" | "emblem" | "ability")
            || (noun == "permanent" && permanent)
            || words().any(|word| word.eq_ignore_ascii_case(noun));
        if !names {
            return Err(no("ref:source-noun"));
        }
    }
    Ok(())
}

/// CR 113.10: `path` is inside an ability a static grants in quotes.
fn in_quoted(path: &str) -> bool {
    path.match_indices("/ability")
        .map(|(at, found)| &path[..at + found.len()])
        .filter(|prefix| path[prefix.len()..].is_empty() || path[prefix.len()..].starts_with('/'))
        .any(quoted_at)
}

/// CR 110.4: a permanent card's main types (before its subtypes).
fn permanent(type_line: &str) -> bool {
    let main = type_line
        .split('—')
        .next()
        .and_then(|t| t.split(" - ").next())
        .unwrap_or_default();
    let words = || main.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    words().any(|word| {
        matches!(
            word,
            "Artifact" | "Battle" | "Creature" | "Enchantment" | "Land" | "Planeswalker"
        )
    }) && !words().any(|word| matches!(word, "Instant" | "Sorcery"))
}

/// Why the account names no proof for a block: the located shape it declines.
#[derive(Debug)]
struct Decline(String);
type Proof<T> = Result<T, Decline>;

fn no(reason: &str) -> Decline {
    Decline(reason.to_owned())
}

/// "It's still a land.": the restated types of an animated object.
fn restates_types(sentence: &str) -> bool {
    let Some(body) = sentence.strip_suffix('.') else {
        return false;
    };
    let card_type = body
        .strip_prefix("It's still a ")
        .or_else(|| body.strip_prefix("It's still an "))
        .or_else(|| body.strip_prefix("They're still ")?.strip_suffix('s'));
    card_type.is_some_and(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase()))
}

/// "It has flying.", "They have "…"", "Its power is …": the restated
/// characteristics of a created token.
fn restates_token(sentence: &str) -> bool {
    sentence.starts_with("It has ")
        || sentence.starts_with("They have ")
        || sentence.starts_with("Its power ")
        || sentence.starts_with("Their power ")
}

/// "They have "…"": only quoted abilities.
fn quotes_only(sentence: &str) -> bool {
    fn tail(text: &str) -> Option<&str> {
        let (_, tail) = text.strip_prefix('"')?.split_once('"')?;
        Some(tail)
    }
    let Some(body) = sentence
        .strip_prefix("It has ")
        .or_else(|| sentence.strip_prefix("They have "))
    else {
        return false;
    };
    let Some(rest) = tail(body) else {
        return false;
    };
    let rest = if let Some(second) = rest.strip_prefix(" and ") {
        tail(second)
    } else {
        Some(rest)
    };
    matches!(rest, Some("" | "." | "\"" | ".\""))
}

/// Whether exactly one step adds card types to an object's own.
fn adds_types(sentence: &ast::Sentence) -> bool {
    sentence
        .steps
        .iter()
        .filter(|step| {
            let ast::Effect::ModifyCharacteristics(step) = step else {
                return false;
            };
            step.modifiers.iter().any(|modifier| {
                matches!(modifier, ast::ResolvingCharacteristicModifier::Types(types)
                if types.change.card_types.as_ref()
                    .is_some_and(|types| types.operation == ast::TypeChangeCardTypesOperation::Add))
            })
        })
        .count()
        == 1
}

/// The one step of a sentence that creates a token.
fn created_token(sentence: &ast::Sentence) -> Option<usize> {
    one_step(sentence, |step| matches!(step, ast::Effect::CreateToken(_)))
}

fn one_step(sentence: &ast::Sentence, predicate: impl Fn(&ast::Effect) -> bool) -> Option<usize> {
    let mut matching = sentence
        .steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| predicate(step).then_some(index));
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

fn source() -> ResolvedRef {
    ResolvedRef::Source(Box::new(ResolvedRefSource {}))
}

fn target_ref(slot: i64) -> ResolvedRef {
    ResolvedRef::Target(Box::new(ResolvedRefTarget { slot }))
}

use mtg_contracts::kir::EventObjectRole;

fn event_object(role: EventObjectRole) -> ResolvedRef {
    ResolvedRef::EventObject(Box::new(ResolvedRefEventObject {
        role: crate::resolution::object_role_label(role).into(),
    }))
}

fn event_members(role: EventObjectRole, antecedent: &str) -> ResolvedRef {
    ResolvedRef::EventMembers(Box::new(resolution::vocabulary::ResolvedRefEventMembers {
        role: resolution::object_role_label(role).into(),
        antecedent: antecedent.into(),
    }))
}

fn event_player_ref(role: &str) -> ResolvedRef {
    ResolvedRef::EventPlayer(Box::new(ResolvedRefEventPlayer { role: role.into() }))
}

fn kernel_player_ref(role: mtg_contracts::kir::EventPlayerRole) -> ResolvedRef {
    event_player_ref(resolution::player_role_label(role))
}

/// The printed number of the objects an instruction names: `Some(true)` for
/// one ("a land", "up to one"), `Some(false)` for a group ("all creatures",
/// "up to two"), `None` where the text does not fix it.
fn printed_number(object: &ast::ObjectRef) -> Option<bool> {
    match object {
        ast::ObjectRef::All(_) => Some(false),
        ast::ObjectRef::Filter(chosen) => match chosen.count.as_ref() {
            ast::Amount::Fixed(fixed) => Some(fixed.value == 1),
            _ => None,
        },
        _ => None,
    }
}

fn step_result(step: impl Into<String>, role: StepResultRole) -> ResolvedRef {
    ResolvedRef::StepResult(Box::new(ResolvedRefStepResult {
        step: step.into(),
        role,
    }))
}

fn bound_var(id: &str) -> ResolvedRef {
    ResolvedRef::BoundVar(Box::new(ResolvedRefBoundVar { id: id.into() }))
}

fn announced_x() -> ResolvedRef {
    ResolvedRef::AnnouncedX(Box::new(ResolvedRefAnnouncedX {}))
}

fn reference_entry(path: String, reference: ResolvedRef) -> RefEntry {
    RefEntry::Ref(Box::new(RefEntryRef {
        path,
        scope: None,
        r#ref: Box::new(reference),
    }))
}

fn path_and_scope(entry: &mut RefEntry) -> (&mut String, &mut Option<String>) {
    match entry {
        RefEntry::Ref(row) => (&mut row.path, &mut row.scope),
        RefEntry::Derived(row) => (&mut row.path, &mut row.scope),
        RefEntry::Evaluated(row) => (&mut row.path, &mut row.scope),
    }
}

/// Root the instruction and binding paths a reference names at its grant.
fn reroot(reference: &mut ResolvedRef, at: &str) {
    let path = match reference {
        ResolvedRef::StepResult(result) => &mut result.step,
        ResolvedRef::LinkedResult(result) => &mut result.step,
        ResolvedRef::BoundVar(binding) => &mut binding.id,
        _ => return,
    };
    path.insert_str(0, at);
}

/// The block's typed walk in field order: each object's path, the field it
/// fills and its members (its archived words and its member objects), and
/// the typed nodes at each path.
struct Tree<'a> {
    objects: Vec<Object<'a>>,
    at: BTreeMap<String, usize>,
    nodes: BTreeMap<String, Vec<ast::AbilityNode<'a>>>,
}

struct Object<'a> {
    path: String,
    field: Option<String>,
    members: Vec<Member<'a>>,
}

enum Member<'a> {
    /// An archived string at its own path, and the field that prints it.
    Word {
        path: String,
        field: String,
        value: &'a str,
    },
    Object(usize),
}

/// The object that holds `path` and the field it fills; a list's items
/// fill the list's field.
fn holder(path: &str) -> Option<(&str, &str)> {
    let mut list = path;
    while let Some((head, last)) = list.rsplit_once('/')
        && !last.is_empty()
        && last.bytes().all(|b| b.is_ascii_digit())
    {
        list = head;
    }
    list.rsplit_once('/')
}

impl<'a> Tree<'a> {
    /// The walk of `ability`, without the subtree at `omit`.
    fn new(ability: &'a ast::Ability, omit: Option<&str>) -> Self {
        Self::new_omitting(
            ability,
            &omit.map(str::to_owned).into_iter().collect::<Vec<_>>(),
        )
    }

    fn new_omitting(ability: &'a ast::Ability, omit: &[String]) -> Self {
        let omitted = |path: &str| {
            omit.iter().any(|omit| {
                path.strip_prefix(omit)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        };
        let mut events = vec![];
        ability.visit_tree(|path, event| {
            if !omitted(path) && !matches!(event, ast::TreeEvent::Node(ast::AbilityNode::Step(_))) {
                events.push((path.to_owned(), event));
            }
        });
        // A node printed as a bare word ("x") is a word of its holder.
        let words: BTreeSet<&str> = events
            .iter()
            .filter(|(_, event)| matches!(event, ast::TreeEvent::Scalar(..)))
            .map(|(path, _)| path.as_str())
            .collect();
        let mut tree = Tree {
            objects: vec![Object {
                path: String::new(),
                field: None,
                members: vec![],
            }],
            at: BTreeMap::from([(String::new(), 0)]),
            nodes: BTreeMap::new(),
        };
        for (path, event) in &events {
            match *event {
                ast::TreeEvent::Node(node) => {
                    tree.nodes.entry(path.clone()).or_default().push(node);
                    if !words.contains(path.as_str()) {
                        tree.object(path);
                    }
                }
                ast::TreeEvent::Scalar(value, _) => {
                    let Some((parent, field)) = holder(path) else {
                        continue;
                    };
                    let parent = tree.object(parent);
                    tree.objects[parent].members.push(Member::Word {
                        path: path.clone(),
                        field: field.to_owned(),
                        value,
                    });
                }
            }
        }
        tree
    }

    fn object(&mut self, path: &str) -> usize {
        if let Some(&index) = self.at.get(path) {
            return index;
        }
        let (parent, field) = holder(path).unwrap_or(("", path));
        let parent = self.object(parent);
        let index = self.objects.len();
        self.objects.push(Object {
            path: path.to_owned(),
            field: Some(field.to_owned()),
            members: vec![],
        });
        self.at.insert(path.to_owned(), index);
        self.objects[parent].members.push(Member::Object(index));
        index
    }

    fn nodes(&self, path: &str) -> impl Iterator<Item = ast::AbilityNode<'a>> + '_ {
        self.nodes.get(path).into_iter().flatten().copied()
    }

    /// Whether the walk reaches `path`.
    fn filled(&self, path: &str) -> bool {
        self.at.contains_key(path)
    }

    /// The word an object prints as its own `name` field.
    fn word(&self, object: usize, name: &str) -> Option<&'a str> {
        let object = &self.objects[object];
        object.members.iter().find_map(|member| match member {
            Member::Word { path, field, value }
                if field == name
                    && path
                        .strip_prefix(object.path.as_str())
                        .and_then(|rest| rest.strip_prefix('/'))
                        == Some(name) =>
            {
                Some(*value)
            }
            _ => None,
        })
    }
}

/// The block shapes the account proves, by typed variant: a block or
/// quoted ability of a kind below, and instructions, static effects,
/// triggers, conditions, costs, amounts and durations of the variants
/// below, each instruction a member of a step list or a self-replacement's
/// original or replacing instruction. Any other variant declines as
/// `vocabulary:<field>=<tag>`, an instruction elsewhere as `scope:<field>`,
/// and a keyword's alternative, prototype, gift, companion, pairing, craft
/// or variable printing as `keyword:<field>`. A variant's fields are the
/// lowerers': each reads its complete instruction or rejects.
fn unadmitted(tree: &Tree<'_>) -> Proof<()> {
    for (path, nodes) in &tree.nodes {
        for node in nodes {
            // The blocker probe may take the decline and keep scanning; the
            // account then returns the first decline it took.
            if let Err(Decline(reason)) = admitted_node(tree, path, node)
                && !super::probe::collect(&reason)
            {
                return Err(Decline(reason));
            }
        }
    }
    match super::probe::first_collected() {
        Some(reason) => Err(Decline(reason)),
        None => Ok(()),
    }
}

fn admitted_node(tree: &Tree<'_>, path: &str, node: &ast::AbilityNode<'_>) -> Proof<()> {
    use ast::AbilityNode as N;
    let tag = |field: &str| {
        let word = tree
            .at
            .get(path)
            .and_then(|&object| tree.word(object, field));
        Decline(format!("vocabulary:{field}={}", word.unwrap_or("?")))
    };
    match *node {
        N::Ability(ability) if !admitted_ability(ability) => return Err(tag("kind")),
        N::Effect(effect) => {
            instruction_position(tree, path)?;
            if !admitted_effect(effect) && !hand_choice(tree, path, effect) {
                return Err(tag("effect"));
            }
        }
        N::StaticEffect(effect) if !admitted_static(effect) => return Err(tag("static")),
        N::Trigger(ast::Trigger::Variant37(phase))
            if !matches!(
                phase.phase,
                ast::PhaseName::Combat
                    | ast::PhaseName::DrawStep
                    | ast::PhaseName::EndOfCombat
                    | ast::PhaseName::EndStep
                    | ast::PhaseName::PostcombatMain
                    | ast::PhaseName::PrecombatMain
                    | ast::PhaseName::SecondMain
                    | ast::PhaseName::Upkeep
            ) =>
        {
            return Err(tag("phase"));
        }
        N::Trigger(trigger) if !admitted_trigger(trigger) => return Err(tag("trigger")),
        N::Condition(condition) if !admitted_condition(condition) => {
            return Err(tag("condition"));
        }
        N::Cost(cost) if !admitted_cost(cost) => return Err(tag("cost")),
        N::Amount(amount) if !admitted_amount(amount) => return Err(tag("amount")),
        N::Duration(duration) if !admitted_duration(duration) => {
            return Err(tag("duration"));
        }
        N::Keyword(keyword) => keyword_printing(keyword)?,
        _ => {}
    }
    Ok(())
}

/// An instruction is a step of a sentence or of a grouping instruction,
/// a sentence's "Otherwise" steps (CR 608.2c; each lowerer that reads
/// them proves its own shape, and every other one rejects the field),
/// a self-replacement's original or replacing instruction (or a step of
/// either's sequence), or an option of a choice between instructions (CR
/// 608.2d; its lowerer proves each option's shape); one anywhere else
/// declines as `scope:<field>`.
fn instruction_position(tree: &Tree<'_>, path: &str) -> Proof<()> {
    use ast::AbilityNode as N;
    let Some((parent, field)) = holder(path) else {
        return Ok(());
    };
    let instruction = |at: &str| tree.nodes(at).any(|node| matches!(node, N::Effect(_)));
    let outer = holder(parent).map(|(_, outer)| outer);
    let proved = match field {
        "steps" => {
            tree.nodes(parent)
                .any(|node| matches!(node, N::Sentence(_) | N::Effect(_)))
                || matches!(outer, Some("original" | "instead"))
                || (outer == Some("otherwise")
                    && holder(parent).is_some_and(|(sentence, _)| {
                        tree.nodes(sentence)
                            .any(|node| matches!(node, N::Sentence(_)))
                    }))
        }
        "original" | "instead" => instruction(parent),
        "options" => tree
            .nodes(parent)
            .any(|node| matches!(node, N::Effect(ast::Effect::Choice(_)))),
        _ => false,
    };
    if proved {
        return Ok(());
    }
    let field = if field == "steps" {
        outer.unwrap_or(field)
    } else {
        field
    };
    Err(Decline(format!("scope:{field}")))
}

fn admitted_ability(ability: &ast::Ability) -> bool {
    use ast::Ability as A;
    matches!(
        ability,
        A::Activated(_)
            | A::AdditionalCost(_)
            | A::Chapter(_)
            | A::Keywords(_)
            | A::Loyalty(_)
            | A::Spell(_)
            | A::Static(_)
            | A::Triggered(_)
    )
}

fn admitted_effect(effect: &ast::Effect) -> bool {
    use ast::Effect as E;
    match effect {
        E::Variant25(change) => matches!(change.effect, ast::EffectVariant25Effect::Transform),
        E::CreateReplacement(replacement) => crate::rules::move_exile(replacement).is_ok(),
        E::Variant53(status) => matches!(status.effect, ast::EffectVariant53Effect::BecomeMonarch),
        E::Variant37(phase) => phase.effect == ast::EffectVariant37Effect::PhaseOut,
        _ => matches!(
            effect,
            E::AddMana(_)
                | E::AdditionalLandPlays(_)
                | E::Amass(_)
                | E::Become(_)
                | E::UntapStepSuppression(_)
                | E::Cant(_)
                | E::CardType(_)
                | E::Choice(_)
                | E::Color(_)
                | E::CombatRule(_)
                | E::CopyStackObject(_)
                | E::CopyCard(_)
                | E::ChooseNewTargets(_)
                | E::ChangeTargets(_)
                | E::Counter(_)
                | E::CreateDelayedTrigger(_)
                | E::CreateReflexiveTrigger(_)
                | E::CreateToken(_)
                | E::CreatureType(_)
                | E::Damage(_)
                | E::DeclareTarget(_)
                | E::Destroy(_)
                | E::Detain(_)
                | E::Discard(_)
                | E::Discover(_)
                | E::Draw(_)
                | E::Exile(_)
                | E::ExileUntil(_)
                | E::Fight(_)
                | E::FlipCoin(_)
                | E::ChooseRandom(_)
                | E::RollDice(_)
                | E::ForEach(_)
                | E::GainAbilities(_)
                | E::GainControl(_)
                | E::GrantCastKeyword(_)
                | E::ModifySpellsCast(_)
                | E::GrantPlayPermission(_)
                | E::GetCounters(_)
                | E::LookAt(_)
                | E::LoseAbilities(_)
                | E::Mill(_)
                | E::Modal(_)
                | E::ModifyCharacteristics(_)
                | E::MoveZone(_)
                | E::OptionalGroup(_)
                | E::PayCost(_)
                | E::PlayCard(_)
                | E::PlayerRule(_)
                | E::PreventDamage(_)
                | E::Prohibit(_)
                | E::MultiplyPt(_)
                | E::Pump(_)
                | E::PutCounters(_)
                | E::Regenerate(_)
                | E::RemoveCounters(_)
                | E::RepeatProcess(_)
                | E::ReturnToHand(_)
                | E::Reveal(_)
                | E::Sacrifice(_)
                | E::ScanLibrary(_)
                | E::Search(_)
                | E::SelfReplacement(_)
                | E::SetPt(_)
                | E::Shuffle(_)
                | E::ShuffleIntoLibrary(_)
                | E::Simultaneous(_)
                | E::Variant52(_)
                | E::Variant99(_)
                | E::Variant104(_)
                | E::AddPhases(_)
                | E::Vote(_)
                | E::Variant105(_)
                | E::Variant111(_)
        ),
    }
}

/// CR 402.3, 608.2d: "choose ... from it" among the cards of a whole hand
/// an earlier step of the same instruction list revealed or looked at
/// (`rules::verbs::choose_object`). Every other choice of objects stays
/// unadmitted.
fn hand_choice(tree: &Tree<'_>, path: &str, effect: &ast::Effect) -> bool {
    let ast::Effect::ChooseObject(choice) = effect else {
        return false;
    };
    let ast::AmountCounterCountOn::ObjectRef(what) = choice.what.as_ref() else {
        return false;
    };
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        return false;
    };
    if !matches!(
        selection.filter.from_among.as_deref(),
        Some(ast::ObjectRef::It(_) | ast::ObjectRef::Them(_))
    ) {
        return false;
    }
    let Some((list, at)) = step_position(path) else {
        return false;
    };
    tree.nodes.iter().any(|(other, nodes)| {
        step_position(other).is_some_and(|(other, before)| other == list && before < at)
            && nodes
                .iter()
                .any(|node| matches!(node, ast::AbilityNode::Effect(effect) if object_evidence::inspects_hand(effect)))
    })
}

/// The instruction list and (sentence, step) position of a step path.
fn step_position(path: &str) -> Option<(&str, (u32, u32))> {
    let (list, rest) = path.rsplit_once("/effects/")?;
    let (sentence, step) = rest.split_once("/steps/")?;
    Some((list, (sentence.parse().ok()?, step.parse().ok()?)))
}

/// A reveal or look whose cards are one whole hand.
fn admitted_static(effect: &ast::StaticEffect) -> bool {
    use ast::StaticEffect as S;
    matches!(
        effect,
        S::AdditionalLandPlays(_)
            | S::AdditionalTriggers(_)
            | S::AlternativeCost(_)
            | S::AsEnters(_)
            | S::BeginOnBattlefield(_)
            | S::Cant(_)
            | S::CastSpellAbilities(_)
            | S::CdaPt(_)
            | S::CdaTypes(_)
            | S::CombatRule(_)
            | S::Conditional(_)
            | S::Control(_)
            | S::CostModification(_)
            | S::EntersTapped(_)
            | S::EntersWithCounters(_)
            | S::EntryChoice(_)
            | S::EntryCopy(_)
            | S::Group(_)
            | S::Modify(_)
            | S::PlayPermission(_)
            | S::PlayerCombatRule(_)
            | S::PlayerRule(_)
            | S::PreventDamage(_)
            | S::Reveal(_)
            | S::RedirectDamage(_)
            | S::Prohibit(_)
            | S::Replacement(_)
            | S::UntapStepSuppression(_)
            | S::UntapDuringStep(_)
            | S::UntapStepLimit(_)
    )
}

fn admitted_trigger(trigger: &ast::Trigger) -> bool {
    if matches!(trigger, ast::Trigger::TapsForMana(_)) {
        return true;
    }
    use ast::Trigger as T;
    match trigger {
        T::Variant25(change) => {
            matches!(change.trigger, ast::TriggerVariant25Trigger::BecomesTapped)
        }
        T::Variant33(change) => {
            matches!(change.trigger, ast::TriggerVariant33Trigger::TurnedFaceUp)
        }
        _ => matches!(
            trigger,
            T::AnyOf(_)
                | T::EventGated(_)
                | T::Attacks(_)
                | T::AttacksAndIsntBlocked(_)
                | T::BecomesBlocked(_)
                | T::BecomesTarget(_)
                | T::Blocks(_)
                | T::Cast(_)
                | T::Copy(_)
                | T::CounterChange(_)
                | T::Cycle(_)
                | T::DealsDamage(_)
                | T::Dies(_)
                | T::Discards(_)
                | T::Draws(_)
                | T::Enters(_)
                | T::FirstEachTurn(_)
                | T::GainsLife(_)
                | T::IsAttacked(_)
                | T::IsDealtDamage(_)
                | T::Leaves(_)
                | T::PhaseInTurn(_)
                | T::PlayerAttacks(_)
                | T::Plays(_)
                | T::PutIntoGraveyard(_)
                | T::Sacrifices(_)
                | T::Variant37(_)
        ),
    }
}

fn admitted_condition(condition: &ast::Condition) -> bool {
    use ast::Condition as C;
    matches!(
        condition,
        C::Attacked(_)
            | C::CardsInHand(_)
            | C::CastCount(_)
            | C::CombatActionHistory(_)
            | C::Compare(_)
            | C::Conditions(_)
            | C::Control(_)
            | C::ControlCount(_)
            | C::ControlsSubset(_)
            | C::Count(_)
            | C::DamageHistory(_)
            | C::Designation(_)
            | C::IsFilter(_)
            | C::Kicked(_)
            | C::LifeChange(_)
            | C::LifeTotal(_)
            | C::ManaSpentToCast(_)
            | C::Not(_)
            | C::NotYourTurn(_)
            | C::OpponentCount(_)
            | C::Pays(_)
            | C::PlayerActionHistory(_)
            | C::PrecedingAction(_)
            | C::Remains(_)
            | C::Status(_)
            | C::TurnOf(_)
            | C::VoteResult(_)
            | C::Variant28(_)
            | C::WasCast(_)
            | C::YouDo(_)
            | C::YouDont(_)
            | C::YourTurn(_)
            | C::ZoneChangeHistory(_)
    )
}

fn admitted_cost(cost: &ast::Cost) -> bool {
    use ast::Cost as C;
    matches!(
        cost,
        C::Discard(_)
            | C::Return(_)
            | C::Blight(_)
            | C::Exile(_)
            | C::Mana(_)
            | C::PayLife(_)
            | C::PutCounters(_)
            | C::RemoveCounters(_)
            | C::Reveal(_)
            | C::Sacrifice(_)
            | C::TapObjects(_)
            | C::TapSelf(_)
    )
}

fn admitted_amount(amount: &ast::Amount) -> bool {
    use ast::Amount as A;
    matches!(
        amount,
        A::Attribute(_)
            | A::AttributeExtremum(_)
            | A::AttributeSum(_)
            | A::CastCount(_)
            | A::Chosen(_)
            | A::Count(_)
            | A::CounterCount(_)
            | A::Devotion(_)
            | A::DiceResult(_)
            | A::DistinctCount(_)
            | A::Fixed(_)
            | A::Half(_)
            | A::KickerCount(_)
            | A::LifeChange(_)
            | A::LifeTotal(_)
            | A::ManaSpent(_)
            | A::ManaSymbols(_)
            | A::Minus(_)
            | A::OpponentCount(_)
            | A::PlayerCount(_)
            | A::Plus(_)
            | A::Product(_)
            | A::StartingLifeTotal(_)
            | A::ThatMuch(_)
            | A::Twice(_)
            | A::Variant(_)
            | A::VoteCount(_)
            | A::X(_)
            | A::TargetCount(_)
    )
}

fn admitted_duration(duration: &ast::Duration) -> bool {
    use ast::Duration as D;
    matches!(
        duration,
        D::AsLongAs(_) | D::EndOfTurn(_) | D::EndOfCombat(_) | D::ThisTurn(_) | D::YourNextTurn(_)
    )
}

/// CR 702: a keyword printing the account reads is its name, costs,
/// restriction, amount, bindings and protection or enchant filters; its
/// other printings (an alternative cost's additional costs, a prototype,
/// a gift, a companion condition, a pairing, craft materials, variable
/// constraints, an enchanted player) decline. Cost modifications decline
/// in the walk, with their keyword's position.
fn keyword_printing(keyword: &ast::KeywordInstance) -> Proof<()> {
    let ast::KeywordInstance {
        keyword: _,
        cost: _,
        cost_modifications: _,
        restriction: _,
        amount: _,
        bindings: _,
        from: _,
        filter: _,
        variable_constraints,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = keyword;
    for (field, printed) in [
        ("additional-costs", additional_costs.is_some()),
        ("companion", companion.is_some()),
        (
            "enchant-player:attachment-host",
            enchant_player.is_some_and(|host| {
                host != ast::KeywordInstanceEnchantPlayer::Player || keyword.keyword != "enchant"
            }),
        ),
        ("gift", gift.is_some()),
        ("materials", materials.is_some()),
        ("paired-with", paired_with.is_some()),
        ("prototype", prototype.is_some()),
        ("variable-constraints", variable_constraints.is_some()),
    ] {
        if printed {
            return Err(Decline(format!("keyword:{field}")));
        }
    }
    Ok(())
}

/// CR 113.10: an ability a static grants in quotes.
fn quoted_at(path: &str) -> bool {
    path.strip_suffix("/ability")
        .and_then(|grant| grant.rsplit_once('/'))
        .is_some_and(|(list, index)| {
            list.ends_with("/abilities")
                && !index.is_empty()
                && index.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Whether a node is an ability, and whether it is a block kind with a
/// scope of its own (CR 113.10).
fn ability_node(node: ast::AbilityNode<'_>) -> Option<bool> {
    use ast::{Ability, AbilityNode};
    match node {
        AbilityNode::Ability(ability) => Some(matches!(
            ability,
            Ability::Activated(_)
                | Ability::AdditionalCost(_)
                | Ability::Chapter(_)
                | Ability::Keywords(_)
                | Ability::Loyalty(_)
                | Ability::Spell(_)
                | Ability::Static(_)
                | Ability::Triggered(_)
        )),
        AbilityNode::SolvedAbility(_)
        | AbilityNode::AnchorAbility(_)
        | AbilityNode::StaticAbility(_)
        | AbilityNode::TriggeredAbility(_) => Some(true),
        _ => None,
    }
}

/// CR 614.1c, 614.12: replacement effects that modify how a permanent
/// enters; "you" is the player under whose control it will enter.
fn enters_replacement(effect: &ast::StaticEffect) -> bool {
    matches!(
        effect,
        ast::StaticEffect::AsEnters(_)
            | ast::StaticEffect::EntersTapped(_)
            | ast::StaticEffect::EntersWithCounters(_)
            | ast::StaticEffect::EntryChoice(_)
            | ast::StaticEffect::EntryCopy(_)
    )
}

/// What a relation word names, by the field that prints it.
#[derive(Clone, Copy)]
enum Relation {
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

/// `opening_hand`: the block is an opening-hand reveal, whose delayed
/// trigger may name the game's first turn (CR 103.6b).
fn relation(field: &str, word: &str, opening_hand: bool) -> Relation {
    match (field, word) {
        ("turn", "first") if opening_hand => Relation::Unrelated,
        ("control" | "controller" | "own", "you")
        | ("during" | "owner" | "turn" | "whose", "your") => Relation::Controller,
        ("owner", "its-owner") => Relation::ZoneOwner,
        ("to" | "controller", "owner") => Relation::MovedOwner,
        ("control", "opponent") | ("owner", "an-opponent") | ("whose", "each-opponent") => {
            Relation::Derived(PlayerRelation::Opponents)
        }
        ("control", "not-you") => Relation::Derived(PlayerRelation::OtherPlayers),
        ("owner", "their") => Relation::Their,
        ("control" | "owner", "that-player") => Relation::ThatPlayer,
        // Words of these fields that name no player of the block: this
        // turn, the next turn, any or every player's, a damage recipient.
        // A prohibition's "during [whose] turn" names its player in
        // `whose`, which this account reads.
        ("during", "this-combat" | "this-turn" | "this-game" | "last-turn" | "turn")
        | ("owner", "all-opponents" | "all-players" | "any" | "each-player")
        | ("to", "any" | "any-target" | "each" | "object" | "player" | "your")
        | ("turn", "next")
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
enum KeywordCost {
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

fn keyword_cost(keyword: &str) -> KeywordCost {
    match keyword {
        "aura swap" | "commander ninjutsu" | "craft" | "cumulative upkeep" | "cycling" | "echo"
        | "embalm" | "encore" | "equip" | "eternalize" | "fortify" | "level up" | "ninjutsu"
        | "outlast" | "reconfigure" | "recover" | "reinforce" | "scavenge" | "transfigure"
        | "transmute" | "typecycling" | "unearth" => KeywordCost::Ability,
        // CR 601.2b, 601.2f-h: the player casting the card pays an
        // alternative or additional cost a keyword prints.
        "buyback" | "dash" | "entwine" | "escalate" | "escape" | "evoke" | "flashback"
        | "kicker" | "multikicker" | "overload" | "spectacle" | "disturb" => {
            KeywordCost::Payer(ControllerRole::ProspectiveCaster)
        }
        // CR 116.2c, 702.37c: turning a face-down permanent up is the
        // special-action player's.
        "megamorph" | "morph" => KeywordCost::Payer(ControllerRole::SpecialActionPlayer),
        // CR 702.21a: ward's cost is paid by the player whose spell or
        // ability targets the permanent.
        "ward" => KeywordCost::Ward,
        _ => KeywordCost::Static,
    }
}

/// The block's first instruction, or the first member of it.
fn first_instruction(step: &str) -> bool {
    let Some(mut rest) = step.strip_prefix("/effects/0/steps/0") else {
        return false;
    };
    while let Some(member) = rest.strip_prefix("/steps/0") {
        rest = member;
    }
    rest.is_empty()
}

/// A field of an instruction itself, or the object its damage recipient
/// names.
fn direct(path: &str) -> bool {
    let Some(step) = step_of(path) else {
        return false;
    };
    let rest = &path[step.len()..];
    rest == "/to/ref" || rest.strip_prefix('/').is_some_and(letters)
}

/// CR 400.7: an instruction acts on the object at `path`, not reading its
/// facts. A damage source performs the instruction (CR 113.7a).
fn acts_on(path: &str) -> bool {
    direct(path) && !path.ends_with("/source")
}

/// An instruction's own operand, also of an instruction a delayed trigger
/// of this block makes.
fn operand(path: &str) -> bool {
    let mut rest = path;
    let mut instruction = false;
    while let Some(step) = step_of(rest) {
        rest = &rest[step.len()..];
        instruction = true;
    }
    let Some(key) = rest.strip_prefix('/') else {
        return false;
    };
    // A play permission's or a resolution cast's own operands (CR 608.2g).
    let key = key
        .strip_prefix("permission/")
        .or_else(|| key.strip_prefix("instruction/"))
        .unwrap_or(key);
    instruction && letters(key)
}

fn letters(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphabetic())
}

/// CR 109.5: the player "you" names in the part of the block being walked.
type You = ControllerRole;

/// CR 118.12a: who pays the costs being walked, when not the controller.
#[derive(Clone)]
enum Payer {
    Ref(ResolvedRef),
    /// The player accounted at a condition's printed `who`, read once the
    /// block's player anaphors are resolved.
    As(String),
}

/// A row the walk copies from another path's accounted player once the
/// block's player anaphors are resolved: a cost's payer, or a member
/// instruction's player printed as its group's subject.
#[derive(Clone)]
struct RowCopy {
    to: String,
    from: String,
    /// A payer must be one named player (CR 118.12a).
    payer: bool,
}

#[derive(Clone)]
struct Walker<'a> {
    paths: &'a AbilityPaths<'a>,
    tree: &'a Tree<'a>,
    kind: &'a str,
    /// The trigger, whose discriminant is the role of its event object.
    trigger: Option<&'a ast::Trigger>,
    /// The trigger matches one or more objects at once.
    grouped: bool,
    /// CR 608.2c: each accounted node's printed start (`None` when the
    /// printed evidence does not locate it).
    starts: &'a BTreeMap<String, Option<usize>>,
    /// The block's player mentions, in walk order.
    player_rows: Vec<PlayerRow>,
    /// The block's player anaphors, resolved after the walk, in walk order.
    player_anaphors: Vec<PlayerAnaphor>,
    /// Rows copied from another path once the anaphors are resolved.
    copies: Vec<RowCopy>,
    /// The instructions of delayed triggers: a derived player there is
    /// unproved (CR 603.7c).
    delayed: Vec<String>,
    /// The face's entry choices other blocks make.
    linked: &'a [Choice],
    /// The one object the face's spell additional cost records.
    cost_sacrifice: Option<&'a Choice>,
    /// The choices this block's instructions made so far.
    choices: Vec<Choice>,
    /// The block's typed choices, chosen-value carriers and `{X}` symbols.
    evidence: &'a ScalarEvidence<'a>,
    permanent: bool,
    /// The block's X is announced with it.
    x_announced: bool,
    /// The sentence binding that defines X ("where X is ..."), in scope.
    bound_x: Option<String>,
    /// A keyword cost's or a condition's payer other than a controller.
    payer: Option<Payer>,
    /// The source moves to another zone outside its trigger.
    moved: bool,
    /// An instruction, not a cost, moves the source: a later read of it is
    /// unproved until results are mentions (CR 400.7, 608.2h).
    instruction_moved: bool,
    /// The trigger is the source leaving the battlefield.
    left: bool,
    named: Vec<(Named, String)>,
    event_objects: Vec<(String, EventObjectRole)>,
    /// The selections the block's sacrifices choose (CR 701.21a).
    sacrificed: Vec<String>,
    /// The instructions that moved an object they named, in order.
    moves: Vec<String>,
    /// The objects instructions moved into a library, and those
    /// instructions (CR 400.2, 608.2h).
    hidden: Vec<(ResolvedRef, String)>,
    /// The instructions inside a step that introduced objects, which are
    /// candidates only after their own instruction (CR 608.2c).
    introduced: Vec<String>,
    /// A cost moved the source.
    source_moved: bool,
    /// The block is an opening-hand reveal (CR 103.6b).
    opening_hand: bool,
    mentioned: bool,
    /// The trigger's subject is the source itself (CR 603.2).
    source_event: bool,
    /// Instructions whose objects a later selection was drawn from.
    refined: Vec<String>,
    /// CR 608.2c, 608.2d: (pool, choice) where "you choose ... from it"
    /// chose among an instruction's objects in place; after the choice,
    /// "that card" names the chosen cards, not the pool.
    chosen: Vec<(String, String)>,
    /// Members walked ahead of a later-ranked sibling that holds an object
    /// ([`Walker::ordered`]): the printed order between them is unproved.
    unordered: usize,
    /// The printed subjects of the steps that group the instructions being
    /// walked, innermost last.
    subjects: Vec<(String, &'a ast::PlayerRef)>,
    /// Target slots whose description names permanents (CR 109.2).
    permanent_targets: Vec<i64>,
    /// The object of a "kicked" condition.
    kicked: Option<String>,
    /// The accounted references of quoted abilities the block grants.
    granted: Vec<RefEntry>,
    slots: Vec<String>,
    out: Vec<RefEntry>,
}

/// CR 700.2: whether the objects of an instruction at `at` can be what
/// `path`'s reference names: an instruction in another mode of the same
/// modal choice cannot, even when that mode ran first.
fn in_scope(at: &str, path: &str) -> bool {
    let (mode, _) = mode_split(at);
    let Some(options) = mode.rfind("/options/") else {
        return true;
    };
    let within = |prefix: &str| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    within(mode) || !within(&mode[..options + "/options".len()])
}

/// CR 608.2c-d: "If you do"/"If you don't" refers to the one optional
/// instruction of the preceding sentence: a sentence of instructions, bare or
/// (for "if you do") under its own "if" condition, exactly one of them
/// optional and none decided by another player. "If
/// you do" after a bare mandatory sacrifice ("Sacrifice a creature. If you
/// do, ...") refers to whether that sacrifice was performed.
fn decisions_linked(paths: &AbilityPaths<'_>) -> bool {
    paths.nodes().all(|(path, node)| {
        let ast::AbilityNode::Sentence(sentence) = node else {
            return true;
        };
        let Some((who, outcome)) = sentence
            .condition
            .as_deref()
            .and_then(super::control::decision_read)
        else {
            return true;
        };
        let Some((list, _)) = path.rsplit_once('/') else {
            return true;
        };
        if !(list == "/effects" || list.ends_with("/effects")) {
            return true;
        }
        let Some(prior) = prior_sentence(path).and_then(|prior| paths.sentence(&prior)) else {
            return false;
        };
        // CR 608.2d: a separately printed decider is read only by a
        // sentence that names its player (checked where it lowers).
        decider_field(prior, outcome).is_some()
            && prior
                .steps
                .iter()
                .all(|step| step.modifiers().decided_by.is_none_or(|_| who.is_some()))
    })
}

/// The sentence printed just before the sentence at `path`.
fn prior_sentence(path: &str) -> Option<String> {
    let (list, index) = path.rsplit_once('/')?;
    let prior = index.parse::<usize>().ok()?.checked_sub(1)?;
    Some(format!("{list}/{prior}"))
}

/// CR 118.12, 608.2c: the one decision of `prior` that a following "if
/// [player] does / doesn't / can't" sentence reads, as the sentence-relative
/// path of its printed decider: an "unless [player] pays" condition's payer
/// (CR 118.12a), the chooser of its one optional step (CR 608.2d), or the
/// player of a lone mandatory sacrifice whose performance "if [they] do"
/// reads (CR 701.21a).
fn decider_field(
    prior: &ast::Sentence,
    outcome: ast::PlayerFilterPrecedingAction,
) -> Option<String> {
    let ast::Sentence {
        condition,
        condition_kind,
        condition_position: None,
        otherwise: None,
        bindings: None,
        after_conditional: None,
        steps,
    } = prior
    else {
        return None;
    };
    let mut optional = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step.modifiers().optional);
    match (condition.as_deref(), condition_kind) {
        (Some(ast::Condition::Pays(_)), Some(ast::SentenceConditionKind::Unless)) => {
            return optional.next().is_none().then(|| "condition/who".into());
        }
        (None, None) => {}
        // CR 608.2c: "If C, you may X. If you do, ..." reads X's decision,
        // which a failed C never offered; only "does" reads through it.
        (Some(condition), Some(ast::SentenceConditionKind::If))
            if outcome == ast::PlayerFilterPrecedingAction::Performed
                && !matches!(condition, ast::Condition::Pays(_))
                && super::control::decision_read(condition).is_none() => {}
        _ => return None,
    }
    let (index, step) = match (optional.next(), optional.next(), steps.as_slice()) {
        (Some(one), None, _) => one,
        (None, _, [step @ ast::Effect::Sacrifice(sacrifice)])
            if condition.is_none()
                && sacrifice.optional.is_none()
                && one_decider(&sacrifice.who)
                && outcome == ast::PlayerFilterPrecedingAction::Performed =>
        {
            (0, step)
        }
        _ => return None,
    };
    let field = match step.modifiers().decided_by {
        Some(_) => "decidedBy",
        None => "who",
    };
    Some(format!("steps/{index}/{field}"))
}

/// CR 118.12: a decision has one decider; a group of players ("each
/// player sacrifices") records none.
fn one_decider(player: &ast::PlayerRef) -> bool {
    use ast::PlayerRef as P;
    match player {
        P::You(_)
        | P::ThatPlayer(_)
        | P::ThePlayer(_)
        | P::They(_)
        | P::Controller(_)
        | P::Owner(_)
        | P::DefendingPlayer(_) => true,
        P::TargetOpponent(target) => target.count.is_none(),
        P::TargetPlayer(target) => target.count.is_none(),
        _ => false,
    }
}

/// Whether `path` is a mention in the trigger event. CR 603.2: the objects
/// and players a "while" gate names are what its condition checks, as an
/// intervening "if"'s are (CR 603.4), not objects of the event.
fn event_mention(path: &str) -> bool {
    path.starts_with("/trigger") && !path.starts_with("/trigger/gate/")
}

/// CR 603.2: the exact printed fields that name a role in each
/// alternative. A reference can read only a role supplied by every branch.
fn trigger_object_mentions(trigger: &ast::Trigger, at: &str) -> Vec<(String, EventObjectRole)> {
    use EventObjectRole as Role;
    use ast::Trigger as T;
    if let T::EventGated(gated) = trigger {
        return trigger_object_mentions(&gated.event, &format!("{at}/event"));
    }
    if let T::AnyOf(any) = trigger {
        if any.grouping.is_some() {
            return Vec::new();
        }
        let branches: Vec<_> = any
            .events
            .iter()
            .enumerate()
            .map(|(index, event)| trigger_object_mentions(event, &format!("{at}/events/{index}")))
            .collect();
        let common = |role| {
            branches
                .iter()
                .all(|branch| branch.iter().any(|(_, candidate)| *candidate == role))
        };
        return branches
            .iter()
            .flatten()
            .filter(|(_, role)| common(*role))
            .cloned()
            .collect();
    }
    let fields: &[(&str, Role)] = match trigger {
        T::Enters(_) => &[("what", Role::Entered)],
        T::Dies(_) => &[("what", Role::Died)],
        T::PutIntoGraveyard(put)
            if matches!(
                *put.from,
                ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
            ) =>
        {
            &[("what", Role::Died)]
        }
        T::Leaves(_) => &[("what", Role::LeftBattlefield)],
        T::Sacrifices(_) => &[("what", Role::Sacrificed)],
        T::Cast(_) | T::Copy(_) => &[("what", Role::CastSpell)],
        T::TapsForMana(_) => &[("what", Role::ManaProducer)],
        T::Attacks(_) => &[("what", Role::Attacked)],
        T::PlayerAttacks(attack)
            if attack.per == ast::TriggerPlayerAttacksPer::Attacker && attack.with.is_some() =>
        {
            &[("with", Role::Attacked)]
        }
        T::IsDealtDamage(_) => &[("what", Role::Damaged)],
        T::Blocks(event) if event.blocking.is_some() => &[("blocking", Role::CombatCounterpart)],
        T::BecomesBlocked(event) if event.by.is_some() => &[("by", Role::CombatCounterpart)],
        T::DealsDamage(event)
            if matches!(
                event.to.as_deref(),
                Some(ast::TriggerDealsDamageTo::ObjectRef(_))
            ) && event.grouping.is_none()
                && event.recipients.is_none() =>
        {
            &[("what", Role::DealtDamage), ("to", Role::Damaged)]
        }
        T::DealsDamage(_) => &[("what", Role::DealtDamage)],
        _ => &[],
    };
    fields
        .iter()
        .map(|(field, role)| (format!("{at}/{field}"), *role))
        .collect()
}

/// CR 603.2, 608.2c: the participants the printed event actually names.
fn trigger_player_mentions(
    paths: &AbilityPaths<'_>,
    trigger: &ast::Trigger,
    at: &str,
) -> Vec<PlayerRow> {
    use ast::{PlayerRef, Trigger, TriggerDealsDamageTo, TriggerVariant37Whose, TurnOwner};
    use mtg_contracts::kir::EventPlayerRole as Role;
    let named = |who: &PlayerRef| matches!(who, PlayerRef::APlayer(_) | PlayerRef::AnOpponent(_));
    if let Trigger::EventGated(gated) = trigger {
        return trigger_player_mentions(paths, &gated.event, &format!("{at}/event"));
    }
    // CR 603.2c: one alternative occurred, so a participant every branch
    // names is one player ("whenever an opponent casts or copies …, they").
    // Each branch's mention names it, and a participant only some branches
    // name is no mention.
    if let Trigger::AnyOf(any) = trigger {
        if any.grouping.is_some() {
            return Vec::new();
        }
        let branches: Vec<_> = any
            .events
            .iter()
            .enumerate()
            .map(|(index, event)| {
                trigger_player_mentions(paths, event, &format!("{at}/events/{index}"))
            })
            .collect();
        let common = |named: &Result<Candidate, &'static str>| {
            named.is_ok()
                && branches
                    .iter()
                    .all(|branch| branch.iter().any(|row| row.named == *named))
        };
        return branches
            .iter()
            .flatten()
            .filter(|row| common(&row.named))
            .cloned()
            .collect();
    }
    let participant = match trigger {
        Trigger::TapsForMana(tap) if tap.who.as_deref().is_some_and(named) => {
            Some(("who", Role::ActivatingPlayer))
        }
        Trigger::Cast(cast) if named(&cast.who) => Some(("who", Role::Caster)),
        Trigger::Copy(copy) if named(&copy.who) => Some(("who", Role::Caster)),
        // CR 116.2a: the player who played the land.
        Trigger::Plays(plays) if named(&plays.who) => Some(("who", Role::Caster)),
        Trigger::Draws(draws) if named(&draws.who) => Some(("who", Role::DrawingPlayer)),
        Trigger::PlayerAttacks(attack) if named(&attack.who) => {
            Some(("who", Role::AttackingPlayer))
        }
        // CR 508.1b, 508.5: the player is the direct destination of the
        // attack. A planeswalker's controller is not that destination.
        Trigger::Attacks(attack)
            if matches!(attack.whom.as_deref(), Some([ast::AmountCounterCountOn::PlayerRef(who)])
                if named(who) && super::events::attack_player(who).is_some()) =>
        {
            Some(("whom/0", Role::DefendingPlayer))
        }
        Trigger::DealsDamage(damage)
            if damage.recipients.is_none()
                && damage.to.as_deref() == Some(&TriggerDealsDamageTo::Any) =>
        {
            Some(("to", Role::DamagedPlayer))
        }
        Trigger::Variant37(phase)
            if matches!(
                &*phase.whose,
                TriggerVariant37Whose::TurnOwner(TurnOwner::EachPlayer | TurnOwner::EachOpponent)
            ) =>
        {
            Some(("whose", Role::ActivePlayer))
        }
        _ => None,
    };
    // CR 603.2, 603.10a: the event description itself can name its
    // object's controller as the event occurred.
    let controller = (paths
        .filter(&format!("{at}/what/filter"))
        .is_some_and(|filter| filter.control == Some(ast::ObjectFilterControl::Opponent))
        && !trigger.grouped())
    .then_some(("what", Role::ControllerOfEventObject));
    participant
        .into_iter()
        .chain(controller)
        .map(|(field, role)| PlayerRow {
            at: format!("{at}/{field}"),
            named: Ok(Candidate::Named(kernel_player_ref(role))),
            member: false,
        })
        .collect()
}

/// CR 608.2h: the player a target object's description relates to it: the
/// opponent who controls a target permanent, or who owns a target card in
/// their graveyard.
fn target_relation(target: &ast::ObjectRefTarget) -> Option<PlayerRelation> {
    let filter = &target.filter;
    if filter.control == Some(ast::ObjectFilterControl::Opponent) {
        return Some(PlayerRelation::Controller);
    }
    filter
        .zone
        .as_deref()
        .filter(|zone| {
            zone.zone == ast::Zone::Graveyard
                && matches!(
                    zone.owner.as_deref(),
                    Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::AnOpponent)
                )
        })
        .map(|_| PlayerRelation::Owner)
}

fn controller(role: You) -> ResolvedRef {
    ResolvedRef::Controller(Box::new(ResolvedRefController { role }))
}

/// The block's reference account, sorted by path.
fn refs(
    paths: &AbilityPaths<'_>,
    tree: &Tree<'_>,
    starts: &BTreeMap<String, Option<usize>>,
    permanent: bool,
    x_cost: bool,
    linked: &[Choice],
    cost_sacrifice: Option<&Choice>,
) -> Proof<Vec<RefEntry>> {
    let typed = paths.ability("").ok_or_else(|| no("block:kind"))?;
    let kind = typed.tag();
    let static_effect = match typed {
        ast::Ability::Static(block) => Some(&*block.effect),
        _ => None,
    };
    let role = match kind {
        "spell" => ControllerRole::SpellController,
        // CR 108.4a, 109.5: a permission to play the card itself works
        // from a zone where it has no controller; "you" is its owner.
        "static"
            if matches!(static_effect, Some(ast::StaticEffect::PlayPermission(_)))
                && matches!(
                    object_evidence::reference(paths, "/effect/permission/what"),
                    Some(object_evidence::Reference::Source)
                ) =>
        {
            ControllerRole::CardOwner
        }
        "static" => ControllerRole::StaticController,
        // CR 601.2b, 601.2f-h: the player casting the spell announces and
        // pays its additional costs.
        "additional-cost" => ControllerRole::ProspectiveCaster,
        "activated" | "triggered" | "chapter" | "loyalty" | "keywords" => {
            ControllerRole::AbilityController
        }
        _ => return Err(no("block:kind")),
    };
    let trigger = paths.trigger("/trigger");
    let evidence = ScalarEvidence::new(typed);
    // CR 107.3a, 601.2b, 602.2b: X in a spell's mana cost or an activated
    // ability's cost is announced as the spell or ability is put on the stack.
    // CR 107.3m: an entering permanent's replacement effect or
    // enters-the-battlefield trigger that refers to X uses the X of the spell
    // that became it.
    let entering = match kind {
        "static" => static_effect.is_some_and(enters_replacement),
        "triggered" => {
            matches!(trigger, Some(ast::Trigger::Enters(_)))
                && matches!(
                    object_evidence::reference(paths, "/trigger/what"),
                    Some(object_evidence::Reference::Source)
                )
        }
        _ => false,
    };
    let x_announced = match kind {
        "spell" => x_cost,
        "activated" => evidence.x_symbols.iter().any(|carrier| {
            carrier
                .strip_prefix("/costs/")
                .is_some_and(|cost| cost.parse::<usize>().is_ok())
        }),
        _ => permanent && x_cost && entering,
    };
    let event_objects = trigger.map_or_else(Vec::new, |trigger| {
        trigger_object_mentions(trigger, "/trigger")
    });
    // A cast's printed spell filter can be an ObjectFilter rather than
    // an ObjectRef. It still names the cast spell (CR 601.2i).
    let named = event_objects
        .iter()
        .filter(|(path, role)| {
            matches!(role, EventObjectRole::CastSpell | EventObjectRole::Attacked)
                && paths.object(path).is_none()
        })
        .map(|(path, role)| {
            (
                Named::TriggerRole {
                    role: *role,
                    alias: false,
                },
                path.clone(),
            )
        })
        .collect();
    let mut walker = Walker {
        paths,
        tree,
        kind,
        trigger,
        grouped: trigger.is_some_and(ast::Trigger::grouped),
        starts,
        player_rows: match typed {
            ast::Ability::Triggered(block) => {
                trigger_player_mentions(paths, &block.trigger, "/trigger")
            }
            _ => vec![],
        },
        player_anaphors: vec![],
        copies: vec![],
        delayed: vec![],
        linked,
        cost_sacrifice,
        choices: vec![],
        evidence: &evidence,
        permanent,
        x_announced,
        bound_x: None,
        payer: None,
        moved: object_evidence::moves_source(paths, true),
        instruction_moved: object_evidence::moves_source(paths, false),
        left: trigger.is_some_and(object_evidence::departure),
        named,
        event_objects,
        sacrificed: vec![],
        moves: vec![],
        hidden: vec![],
        introduced: vec![],
        source_moved: false,
        opening_hand: matches!(typed, ast::Ability::Static(block)
            if matches!(*block.effect, ast::StaticEffect::Reveal(_))),
        mentioned: false,
        source_event: false,
        refined: vec![],
        chosen: vec![],
        unordered: 0,
        subjects: vec![],
        permanent_targets: vec![],
        kicked: None,
        granted: vec![],
        slots: vec![],
        out: vec![],
    };
    if !decisions_linked(paths) {
        return Err(no("decision:unlinked"));
    }
    walker.walk(0, role)?;
    walker.resolve_players()?;
    // CR 113.10: a quoted granted ability's references belong to its own
    // scope (`walker.granted`). A keyword grant's operands ("protection
    // from its own colors") and a cost change's `abilities` scope are not
    // quoted bodies and stay in the block's.
    if walker.out.iter().any(|row| in_quoted(entry_path(row))) {
        return Err(no("scope:granted-ability"));
    }
    walker.out.append(&mut walker.granted);
    let mut out = walker.out;
    out.sort_by(|a, b| entry_path(a).cmp(entry_path(b)));
    Ok(out)
}

/// Whether `path` lies in an instruction after the step at `step`: a later
/// sentence, or a later step of its sentence. Within one mode the order is
/// the mode's own sentences' (CR 700.2, 608.2c).
fn after(step: &str, path: &str) -> bool {
    let ((step_mode, step_local), (path_mode, path_local)) = (mode_split(step), mode_split(path));
    if !step_mode.is_empty() && step_mode == path_mode {
        return after(step_local, path_local);
    }
    let sentence = |p: &str| Some(index(p.strip_prefix("/effects/")?)?.0);
    // Step indices from the sentence down: a later step, a member of a
    // later step, or the step itself; not a step before it or the group
    // that contains it.
    let indices = |p: &str| -> Vec<usize> {
        p.split('/')
            .skip(2)
            .filter_map(|key| key.parse().ok())
            .collect()
    };
    match (sentence(step), sentence(path), step_of(path)) {
        (Some(s), Some(p), _) if p != s => p > s,
        (Some(_), Some(_), Some(at)) => {
            // A containing group's indices are a prefix, so they sort first.
            indices(at) >= indices(step)
        }
        _ => false,
    }
}

/// The instruction at `path`: a sentence's step, or a member step of a
/// step that groups instructions.
/// Whether `path` lies in the object operand of an instruction whose
/// player is "each player" or "each opponent".
fn step_of(path: &str) -> Option<&str> {
    let (_, sentence) = index(path.strip_prefix("/effects/")?)?;
    let (_, mut rest) = index(sentence.strip_prefix("/steps/")?)?;
    while let Some((_, member)) = rest.strip_prefix("/steps/").and_then(index) {
        rest = member;
    }
    Some(&path[..path.len() - rest.len()])
}

/// The step before `step` in its own sentence's step list.
fn previous_step(step: &str) -> Option<String> {
    let (list, index) = step.rsplit_once("/steps/")?;
    let index: usize = index.parse().ok()?;
    Some(format!("{list}/steps/{}", index.checked_sub(1)?))
}

/// The list index that starts `path`, and the rest of the path.
fn index(path: &str) -> Option<(usize, &str)> {
    let end = path
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(path.len());
    Some((path[..end].parse().ok()?, &path[end..]))
}

impl<'a> Walker<'a> {
    fn refer(&mut self, path: String, reference: ResolvedRef) {
        self.out.push(reference_entry(path, reference));
    }

    fn derive(&mut self, path: String, relation: PlayerRelation, of: ResolvedRef) {
        self.out.push(RefEntry::Derived(Box::new(RefEntryDerived {
            path,
            scope: None,
            derived: Box::new(RefEntryDerivedDerived {
                relation,
                of: Box::new(of),
            }),
        })));
    }

    /// The decider a decision condition's subject at `path` names (see
    /// [`decider_field`]): the player accounted at the decider's printed
    /// path, an accounted object's controller or owner evaluated there
    /// included (CR 608.2h). `None` when `path` is no such subject or the
    /// decider has no accounted player.
    fn decision_subject(&self, path: &str) -> Option<Candidate> {
        let sentence = path.strip_suffix("/condition/who")?;
        let condition = self.paths.condition(&format!("{sentence}/condition"))?;
        let (Some(_), outcome) = super::control::decision_read(condition)? else {
            return None;
        };
        let prior = prior_sentence(sentence)?;
        let decider = format!(
            "{prior}/{}",
            decider_field(self.paths.sentence(&prior)?, outcome)?
        );
        let of = format!("{decider}/of");
        self.out.iter().find_map(|entry| match entry {
            RefEntry::Ref(r) if r.path == decider && r.scope.is_none() => {
                Some(Candidate::Named((*r.r#ref).clone()))
            }
            RefEntry::Derived(d) if d.path == decider && d.scope.is_none() => Some(
                Candidate::Related(d.derived.relation, (*d.derived.of).clone()),
            ),
            RefEntry::Evaluated(e) if e.path == decider && e.scope.is_none() => {
                let relation = match self.paths.player(&decider)? {
                    ast::PlayerRef::Controller(_) => PlayerRelation::Controller,
                    ast::PlayerRef::Owner(_) => PlayerRelation::Owner,
                    _ => return None,
                };
                self.out.iter().find_map(|entry| match entry {
                    RefEntry::Ref(r) if r.path == of && r.scope.is_none() => {
                        Some(Candidate::Related(relation, (*r.r#ref).clone()))
                    }
                    _ => None,
                })
            }
            _ => None,
        })
    }

    /// A player mention at `at`: what it names, or why this account
    /// cannot name it. The first mention recorded at a path stands.
    fn player_row(&mut self, at: &str, named: Result<Candidate, &'static str>) {
        if !self.negated(at) && !self.player_rows.iter().any(|row| row.at == at) {
            self.player_rows.push(PlayerRow {
                at: at.to_owned(),
                named,
                member: false,
            });
        }
    }

    /// The member of a group the instruction at `at` evaluates.
    fn member_row(&mut self, at: &str) {
        if !self.negated(at) && !self.player_rows.iter().any(|row| row.at == at) {
            self.player_rows.push(PlayerRow {
                at: at.to_owned(),
                named: Ok(Candidate::Named(bound_var(at))),
                member: true,
            });
        }
    }

    /// A player inside a negated condition ("if there is no monarch") is
    /// no mention: a negation introduces nothing a later phrase can name.
    fn negated(&self, at: &str) -> bool {
        let mut path = at;
        while let Some((parent, _)) = path.rsplit_once('/') {
            if matches!(self.paths.condition(parent), Some(ast::Condition::Not(_))) {
                return true;
            }
            path = parent;
        }
        false
    }

    fn player_anaphor(&mut self, path: &str, pronoun: Pronoun) {
        self.player_anaphors.push(PlayerAnaphor {
            path: path.to_owned(),
            pronoun,
        });
    }

    fn pay(&mut self, at: String, payer: &Payer) {
        match payer {
            Payer::Ref(payer) => self.refer(at, payer.clone()),
            Payer::As(from) => self.copies.push(RowCopy {
                to: at,
                from: from.clone(),
                payer: true,
            }),
        }
    }

    /// CR 608.2c: resolves the block's player anaphors in walk order, each
    /// seeing those before it, then copies the rows that repeat them.
    fn resolve_players(&mut self) -> Proof<()> {
        for index in 0..self.player_anaphors.len() {
            let candidate = self.player_antecedent(&self.player_anaphors[index])?;
            let path = self.player_anaphors[index].path.clone();
            match candidate {
                Candidate::Named(ResolvedRef::EventPlayer(player))
                    if resolution::player_role(&player.role)
                        == Some(mtg_contracts::kir::EventPlayerRole::ControllerOfEventObject)
                        && self.delayed.iter().any(|d| path.starts_with(d.as_str())) =>
                {
                    return Err(no("scope:nested-ability"));
                }
                Candidate::Named(player) => self.refer(path, player),
                // CR 603.7c: a delayed trigger's derived player is unproved.
                Candidate::Related(..)
                    if self.delayed.iter().any(|d| path.starts_with(d.as_str())) =>
                {
                    return Err(no("scope:nested-ability"));
                }
                Candidate::Related(relation, of) => self.derive(path, relation, of),
            }
        }
        self.player_anaphors.clear();
        for copy in std::mem::take(&mut self.copies) {
            let rows: Vec<RefEntry> = self
                .out
                .iter()
                .filter_map(|entry| {
                    let rest = entry_path(entry).strip_prefix(copy.from.as_str())?;
                    if !(rest.is_empty() || rest.starts_with('/')) {
                        return None;
                    }
                    let mut row = entry.clone();
                    *path_and_scope(&mut row).0 = format!("{}{rest}", copy.to);
                    Some(row)
                })
                .collect();
            // CR 118.12a: a payer is one named player.
            if copy.payer
                && !matches!(rows.as_slice(),
                    [RefEntry::Ref(row)] if row.path == copy.to && row.scope.is_none())
            {
                return Err(no("payer:condition"));
            }
            self.out.extend(rows);
        }
        Ok(())
    }

    fn evaluated(&mut self, path: String) {
        self.out
            .push(RefEntry::Evaluated(Box::new(RefEntryEvaluated {
                path,
                scope: None,
                evaluated: LitSelection::Selection,
            })));
    }

    /// "Its controller may search their library, put that card onto the
    /// battlefield, then shuffle": a member instruction's player printed as
    /// its group's subject is that subject's player, accounted as the
    /// group's `who` was.
    fn repeats_subject(&mut self, path: &str, field: Option<&str>) -> bool {
        let Some((subject, who)) = self.subjects.last() else {
            return false;
        };
        let Some(group) = subject.strip_suffix("/who") else {
            return false;
        };
        if !matches!(field, Some("who" | "owner"))
            || self.paths.player(path) != Some(*who)
            || !path.starts_with(&format!("{group}/steps/"))
        {
            return false;
        }
        if self.player_anaphors.iter().any(|a| a.path == *subject) {
            let from = subject.clone();
            self.copies.push(RowCopy {
                to: path.to_owned(),
                from,
                payer: false,
            });
            return true;
        }
        let copies: Vec<_> = self
            .out
            .iter()
            .filter_map(|entry| {
                let rest = entry_path(entry).strip_prefix(subject.as_str())?;
                if !(rest.is_empty() || rest.starts_with('/')) {
                    return None;
                }
                let mut copy = entry.clone();
                *path_and_scope(&mut copy).0 = format!("{path}{rest}");
                Some(copy)
            })
            .collect();
        if copies.is_empty() {
            return false;
        }
        self.out.extend(copies);
        true
    }

    /// The references of a quoted ability at `path`, granted by the static
    /// at its parent: its controller, targets, relations, bound values and
    /// selections are scoped to the ability; "this" is the object the grant
    /// gives it to, scoped to the grant; the card's name is the granting
    /// static's own source, unscoped (CR 201.5a); evaluated selections, event
    /// objects and instruction results need no scope.
    fn quoted(&mut self, path: &str) -> Proof<()> {
        let grant = path.strip_suffix("/ability").unwrap_or(path);
        let typed = self
            .paths
            .ability(path)
            .ok_or_else(|| no("scope:granted-ability"))?;
        let tree = Tree::new(typed, None);
        // Its printed starts, at its own paths.
        let starts: BTreeMap<String, Option<usize>> = self
            .starts
            .iter()
            .filter_map(|(at, start)| {
                let rest = at.strip_prefix(path)?;
                (rest.is_empty() || rest.starts_with('/')).then(|| (rest.to_owned(), *start))
            })
            .collect();
        let inner = AbilityPaths::new(typed);
        let rows = refs(&inner, &tree, &starts, true, false, &[], None)?;
        // CR 201.5a: inside the quotation the card's name is the object that
        // grants the ability, and "this <noun>" the object that has it
        // (CR 113.7). A pronoun for the source is bound to those mentions,
        // which must all be one of the two.
        let mentioned = |at: &str| match inner.node(at) {
            Some(ast::AbilityNode::Object(ast::ObjectRef::SelfObject(_))) => Some(true),
            Some(ast::AbilityNode::Object(ast::ObjectRef::This(_))) => Some(false),
            _ => None,
        };
        // CR 107.5, 107.6: {T} and {Q} name the object that has the ability.
        let cost_source = |at: &str| {
            at.strip_suffix("/source")
                .and_then(|cost| cost.strip_prefix("/costs/"))
                .is_some_and(|index| index.bytes().all(|b| b.is_ascii_digit()))
                .then_some(false)
        };
        let source_rows = || {
            rows.iter().filter_map(|entry| match entry {
                RefEntry::Ref(row) if matches!(&*row.r#ref, ResolvedRef::Source(_)) => {
                    Some(row.path.as_str())
                }
                _ => None,
            })
        };
        let mut mentions = source_rows().filter_map(mentioned);
        // `Some(true)`: every mention names the grantor. With no mention, an
        // implied source is the object that has the ability (CR 113.7);
        // mixed mentions leave a pronoun unbound.
        let pronoun = match mentions.next() {
            None => Some(false),
            Some(first) => mentions.all(|kind| kind == first).then_some(first),
        };
        for mut entry in rows {
            // Its references and scopes are paths in the granting block.
            let implicit_scope = match &mut entry {
                RefEntry::Ref(row) => {
                    reroot(&mut row.r#ref, path);
                    match &*row.r#ref {
                        ResolvedRef::Source(_) => match mentioned(&row.path)
                            .or_else(|| cost_source(&row.path))
                            .or(pronoun)
                        {
                            Some(true) => None,
                            Some(false) => Some(grant),
                            None => return Err(no("scope:quoted-antecedent")),
                        },
                        ResolvedRef::Controller(_)
                        | ResolvedRef::Target(_)
                        | ResolvedRef::BoundVar(_) => Some(path),
                        ResolvedRef::StepResult(result)
                            if matches!(
                                result.role,
                                StepResultRole::Selection | StepResultRole::Remainder
                            ) =>
                        {
                            Some(path)
                        }
                        // CR 702.21a: ward's payer is of the ward trigger's event.
                        ResolvedRef::EventPlayer(event) if event.role == "becomes-target" => {
                            Some(path)
                        }
                        _ => None,
                    }
                }
                RefEntry::Derived(row) => {
                    // A relation of the grantor has no scope to evaluate in.
                    if matches!(&*row.derived.of, ResolvedRef::Source(_)) && pronoun != Some(false)
                    {
                        return Err(no("scope:quoted-antecedent"));
                    }
                    reroot(&mut row.derived.of, path);
                    Some(path)
                }
                RefEntry::Evaluated(_) => None,
            };
            let (inner, scope) = path_and_scope(&mut entry);
            inner.insert_str(0, path);
            if let Some(at) = scope {
                at.insert_str(0, path);
            } else {
                *scope = implicit_scope.map(str::to_owned);
            }
            self.granted.push(entry);
        }
        Ok(())
    }

    fn target(&mut self, path: &str) -> Proof<i64> {
        let Some(id) = self.paths.selection_id(path).filter(|id| !id.is_empty()) else {
            return Err(no("target:no-selection"));
        };
        let slot = match self.slots.iter().position(|s| s == id) {
            Some(slot) => slot,
            None => {
                self.slots.push(id.to_owned());
                self.slots.len() - 1
            }
        };
        i64::try_from(slot).map_err(|_| no("target:slot"))
    }

    fn walk(&mut self, index: usize, you: You) -> Proof<()> {
        let tree = self.tree;
        let object = &tree.objects[index];
        let (path, field) = (object.path.as_str(), object.field.as_deref());
        let effect = self.paths.effect(path);
        if let Some(ast::Effect::OptionalGroup(group)) = effect {
            self.subjects.push((format!("{path}/who"), &group.who));
            let walked = self.object(index, you);
            self.subjects.pop();
            return walked;
        }
        if self.repeats_subject(path, field) {
            return Ok(());
        }
        // CR 603.12: a reflexive body chooses targets on its own stack
        // entry. Keep its slots and antecedents local to that ability. It
        // is a whole sentence after the one it reads; the compiler links
        // the two (`compose::control::peel`) and names a spell source's
        // rejection (CR 603.7d).
        if matches!(effect, Some(ast::Effect::CreateReflexiveTrigger(_))) {
            let sentence = path
                .strip_prefix("/effects/")
                .and_then(|rest| rest.strip_suffix("/steps/0"))
                .and_then(|index| index.parse::<usize>().ok());
            if !matches!(
                self.kind,
                "triggered" | "chapter" | "activated" | "loyalty" | "spell"
            ) || sentence.is_none_or(|index| index == 0)
            {
                return Err(no("scope:nested-ability"));
            }
            let mut body = self.clone();
            body.slots.clear();
            body.player_rows.clear();
            body.player_anaphors.clear();
            body.copies.clear();
            body.permanent_targets.clear();
            body.named.retain(|(named, at)| {
                matches!(named, Named::TriggerRole { .. })
                    || (matches!(named, Named::Source) && at == "/trigger/what")
            });
            let before = body.out.len();
            body.object(index, you)?;
            body.resolve_players()?;
            let inner = format!("{path}/effects/");
            for mut entry in body.out.drain(before..) {
                if entry_path(&entry).starts_with(&inner) {
                    match &mut entry {
                        RefEntry::Ref(row) => match row.r#ref.as_ref() {
                            // CR 603.7e: the reflexive ability's source is
                            // the creating ability's. Where the trigger's
                            // event object is that source (CR 603.2), it
                            // names it.
                            ResolvedRef::EventObject(event) if self.is_event_source(event) => {
                                *row.r#ref = source()
                            }
                            ResolvedRef::Controller(_)
                            | ResolvedRef::EventObject(_)
                            | ResolvedRef::Source(_) => {}
                            ResolvedRef::Target(_)
                                if self.paths.selection_id(&row.path).is_some() => {}
                            _ => return Err(no("scope:nested-ability")),
                        },
                        // CR 603.7d, 603.12: its controller is the creating
                        // ability's, so a relation of that player holds.
                        RefEntry::Derived(row)
                            if matches!(row.derived.of.as_ref(), ResolvedRef::Controller(_)) => {}
                        // CR 608.2c: a set the body itself evaluates as it
                        // resolves.
                        RefEntry::Evaluated(_) => {}
                        _ => return Err(no("scope:nested-ability")),
                    }
                    *path_and_scope(&mut entry).1 = Some(path.to_owned());
                }
                self.out.push(entry);
            }
            return Ok(());
        }
        // CR 603.7: a delayed ability may name objects from the enclosing
        // ability, with independent targets and bindings still unproved.
        if let Some(ast::Effect::CreateDelayedTrigger(delayed)) = effect {
            let (before, slots) = (self.out.len(), self.slots.len());
            self.delayed.push(format!("{path}/"));
            self.object(index, you)?;
            let inner = format!("{path}/");
            // CR 603.3d, 603.7: a target announced by the creating ability
            // to identify what it watches is fixed at registration. It is
            // separate from any target of the delayed ability itself.
            let new_targets = &self.slots[slots..];
            let child_targets = !new_targets.is_empty()
                && (delayed.trigger_targets.is_none()
                    || self.out[before..].iter().any(|entry| {
                        let at = entry_path(entry);
                        at.strip_prefix(&inner)
                            .is_some_and(|rest| !rest.starts_with("trigger/"))
                            && self
                                .paths
                                .selection_id(at)
                                .is_some_and(|id| new_targets.iter().any(|target| target == id))
                    }));
            if child_targets
                || self.out[before..].iter().any(|entry| {
                    entry_path(entry).starts_with(&inner)
                        && match entry {
                            RefEntry::Derived(row) => {
                                !self.delayed_result_owner(path, delayed, row, before)
                            }
                            RefEntry::Ref(row) => {
                                matches!(&*row.r#ref, ResolvedRef::BoundVar(_))
                            }
                            RefEntry::Evaluated(_) => false,
                        }
                })
            {
                return Err(no("scope:nested-ability"));
            }
            return Ok(());
        }
        self.object(index, you)
    }

    /// CR 603.4, 603.7c: the delayed event is in scope for its own
    /// intervening condition and body. The registration header is
    /// evaluated in the enclosing ability.
    fn delayed_body<'p>(
        &self,
        path: &'p str,
    ) -> Option<(&'p str, &ast::EffectCreateDelayedTrigger)> {
        path.rmatch_indices('/').find_map(|(end, _)| {
            let rest = &path[end..];
            if !rest.starts_with("/effects/") && !rest.starts_with("/condition/") {
                return None;
            }
            let at = &path[..end];
            match self.paths.effect(at) {
                Some(ast::Effect::CreateDelayedTrigger(delayed)) => Some((at, delayed.as_ref())),
                _ => None,
            }
        })
    }

    /// CR 110.2a, 400.7j, 603.7c: a return may read the owner of the
    /// very object result it moves. Other derived reads stay unproved.
    fn delayed_result_owner(
        &self,
        path: &str,
        delayed: &ast::EffectCreateDelayedTrigger,
        owner: &RefEntryDerived,
        before: usize,
    ) -> bool {
        let [sentence] = delayed.effects.as_slice() else {
            return false;
        };
        let [ast::Effect::MoveZone(movement)] = sentence.steps.as_slice() else {
            return false;
        };
        let step = format!("{path}/effects/0/steps/0");
        if movement.to.zone != ast::Zone::Battlefield || owner.path != format!("{step}/controller")
        {
            return false;
        }
        let what = format!("{step}/what");
        self.out[before..]
            .iter()
            .any(|object| entry_path(object) == what && owner.owns_objects_result(object))
    }

    /// CR 608.2c: the order the walk reads an object's members in, so that
    /// a reference follows the objects it may name: a sentence's
    /// instructions before its condition ("unless its controller pays"),
    /// an instruction's objects before its duration ("for as long as it
    /// remains tapped"), the counters and objects it counts ("for each
    /// artifact they control") and a prevented damage's source ("dealt to
    /// it by creatures blocking it"). The count is the deferred members
    /// that trail; their printed order against the rest is unproved, so an
    /// "other" set walked ahead of one holding an object declines.
    fn ordered(&self, index: usize) -> (Vec<&'a Member<'a>>, usize) {
        let tree = self.tree;
        let object = &tree.objects[index];
        let sentence = self.paths.sentence(&object.path).is_some();
        let counters = matches!(
            self.paths.effect(&object.path),
            Some(ast::Effect::PutCounters(_))
        );
        let rank = |member: &Member<'_>| match member {
            Member::Object(child) => {
                let child = &tree.objects[*child];
                match child.field.as_deref() {
                    Some("steps") if sentence => 0,
                    // CR 608.2c: the group a selection is made "from among"
                    // exists before the selection drawn from it.
                    Some("fromAmong") => 0,
                    Some("count") if counters => 2,
                    Some("forEach" | "by") => 2,
                    _ if tree
                        .nodes(&child.path)
                        .any(|node| matches!(node, ast::AbilityNode::Duration(_))) =>
                    {
                        2
                    }
                    _ => 1,
                }
            }
            Member::Word { .. } => 1,
        };
        let mut members: Vec<_> = object.members.iter().collect();
        members.sort_by_key(|member| rank(member));
        let deferred = members.iter().filter(|member| rank(member) == 2).count();
        (members, deferred)
    }

    /// Whether the subtree at `path` prints a reference to an object other
    /// than the source, which would make it context for "other".
    fn mentions(&self, path: &str) -> bool {
        let below = format!("{path}/");
        self.tree.objects.iter().any(|object| {
            (object.path == path || object.path.starts_with(&below))
                && object_evidence::reference(self.paths, &object.path).is_some_and(|reference| {
                    !matches!(reference, object_evidence::Reference::Source)
                })
        })
    }

    /// A relation word at `path`, printed in `field`.
    fn word(&mut self, path: &str, field: &str, word: &str, you: You) -> Proof<()> {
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
        match relation(field, word, self.opening_hand) {
            Relation::Controller => {
                let you = controller(you);
                self.refer(path.to_owned(), you);
            }
            Relation::Derived(relation) => {
                let of = controller(you);
                self.derive(path.to_owned(), relation, of);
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

    /// CR 608.2c, 609.3: the named players come from the preceding action
    /// on the same group. Only a mandatory single discard or sacrifice
    /// proves that a live player who didn't act couldn't act.
    fn player_result_antecedent(
        &self,
        path: &str,
        filtered: &ast::PlayerRefFiltered,
        read: crate::rules::card_result::PlayerResultRead,
    ) -> Proof<String> {
        use crate::rules::card_result::PlayerResultRead::{Drew, Unable};
        use ast::{Effect as E, PlayerRef as P};
        let base = filtered.base.as_ref();
        if !matches!(base, P::EachPlayer(_) | P::EachOpponent(_)) {
            return Err(no("player_result:group"));
        }
        let Some((prior, effect)) = self.paths.prior_player_step(path).map_err(no)? else {
            return Err(no("player_result:unproved"));
        };
        let selects_one = |object: &ast::ObjectRef| {
            matches!(object, ast::ObjectRef::Filter(selection)
                if matches!(selection.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
                    && selection.up_to.is_none()
                    && selection.group_constraints.is_none()
                    && selection.random.is_none())
        };
        let subject = match (read, effect) {
            (Drew, E::Draw(draw)) if draw.optional.is_none() => draw.who.as_ref(),
            (Unable, E::Discard(discard))
                if discard.optional.is_none()
                    && discard.random.is_none()
                    && discard.for_each.is_none()
                    && matches!(discard.what.as_ref(), ast::CostDiscardWhat::ObjectRef(object)
                        if selects_one(object)) =>
            {
                discard.who.as_ref()
            }
            (Unable, E::Sacrifice(sacrifice))
                if sacrifice.optional.is_none() && selects_one(&sacrifice.what) =>
            {
                sacrifice.who.as_ref()
            }
            // CR 614.6, 614.15: a replacement that substitutes an
            // instruction can erase an action the player was able to take.
            // A destination redirect keeps the committed ZoneAction.
            (Unable, E::SelfReplacement(_)) => {
                return Err(no("player_result:replacement_substitutes_action"));
            }
            _ => return Err(no("player_result:unsupported_producer")),
        };
        if subject != base {
            return Err(no("player_result:group"));
        }
        Ok(prior)
    }

    /// CR 603.2, 608.2c, 608.2h–i: a settled quantity in the same
    /// sequence takes precedence over a recorded trigger amount. A step
    /// that consumes "that many" carries its antecedent forward. The step's
    /// own actual could differ (for example, when a replacement doubles
    /// the counters placed).
    fn quantity_antecedent(&self, path: &str) -> Proof<String> {
        // This proves the lexical producer. The lowered event pattern must
        // supply its amount before the body can read it.
        let event = self.kind == "triggered" && self.trigger.is_some() && !self.grouped;
        if event && step_of(path).is_some_and(first_instruction) {
            return Ok("/trigger".to_owned());
        }
        let Some((prior, effect)) = self.paths.prior_quantity_step(path).map_err(no)? else {
            // CR 601.2h, 602.2b: a chosen removal in the activation's
            // printed costs has already paid its quantity when this first
            // instruction reads it. The cost lowerer checks the bounds,
            // source and counter kind of the accounted term.
            if self.kind == "activated" && step_of(path).is_some_and(first_instruction) {
                let mut removals = self.paths.nodes().filter_map(|(at, node)| {
                    let (_, rest) = index(at.strip_prefix("/costs/")?)?;
                    let ast::AbilityNode::Cost(ast::Cost::RemoveCounters(remove)) = node else {
                        return None;
                    };
                    let ast::CostRemoveCountersCount::Amount(count) = remove.count.as_ref() else {
                        return None;
                    };
                    (rest.is_empty() && matches!(count.as_ref(), ast::Amount::Chosen(_)))
                        .then_some(at)
                });
                if let Some(cost) = removals.next() {
                    return if removals.next().is_none() {
                        Ok(cost.to_owned())
                    } else {
                        Err(no("amount:quantity:ambiguous"))
                    };
                }
            }
            return Err(no("amount:quantity:unproved"));
        };

        let mut mentions = Vec::new();
        effect.visit_operands(|relative, node| {
            if matches!(node, ast::AbilityNode::Amount(ast::Amount::ThatMuch(_))) {
                mentions.push(format!("{prior}{relative}"));
            }
        });
        if !mentions.is_empty() {
            let mut antecedent = None;
            for mention in mentions {
                let Some(producer) = self.out.iter().find_map(|entry| match entry {
                    RefEntry::Ref(row) if row.path == mention && row.scope.is_none() => {
                        match row.r#ref.as_ref() {
                            ResolvedRef::StepResult(result)
                                if result.role == StepResultRole::Quantity =>
                            {
                                Some(result.step.as_str())
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                }) else {
                    return Err(no("amount:quantity:unproved"));
                };
                if antecedent
                    .replace(producer)
                    .is_some_and(|first| first != producer)
                {
                    return Err(no("amount:quantity:ambiguous"));
                }
            }
            let producer = antecedent.expect("a quantity mention was found");
            self.quantity_member_scope(producer, path)?;
            return Ok(producer.to_owned());
        }

        let ast::Effect::Discard(discard) = effect else {
            return Err(no("amount:quantity:unsupported-producer"));
        };
        use ast::PlayerRef as P;
        let who = discard.who.as_ref();
        if discard.starting_with.is_some()
            || discard.for_each.is_some()
            || discard.for_each_beyond.is_some()
            || discard.for_each_vote.is_some()
        {
            return Err(no("amount:quantity:unsupported-producer"));
        }
        self.quantity_member_scope(&prior, path)?;
        if !(matches!(
            who,
            P::You(_)
                | P::TargetPlayer(_)
                | P::TargetOpponent(_)
                | P::ThatPlayer(_)
                | P::EachPlayer(_)
                | P::EachOpponent(_)
        )) || discard.optional.is_some()
            || discard.decided_by.is_some()
            || discard.duration.is_some()
        {
            return Err(no("amount:quantity:unproved"));
        }
        Ok(prior)
    }

    /// CR 608.2e: a discard's actual belongs to the same member in the
    /// following action. The stable domains here retain their membership
    /// across the sequence, apart from players leaving the game.
    fn quantity_member_scope(&self, producer: &str, reader: &str) -> Proof<()> {
        use ast::PlayerRef as P;

        let from = self.paths.player(&format!("{producer}/who"));
        if !matches!(
            from,
            Some(
                P::EachPlayer(_)
                    | P::EachOpponent(_)
                    | P::EachOpponentOf(_)
                    | P::Group(_)
                    | P::ThosePlayers(_)
                    | P::YourTeam(_)
                    | P::Filtered(_)
            )
        ) {
            return Ok(());
        }
        let to = step_of(reader).and_then(|step| self.paths.player(&format!("{step}/who")));
        if matches!(
            (from, to),
            (Some(P::EachPlayer(_)), Some(P::EachPlayer(_)))
                | (Some(P::EachOpponent(_)), Some(P::EachOpponent(_)))
        ) {
            Ok(())
        } else {
            Err(no("amount:quantity:per-member"))
        }
    }

    fn source_event_role(&self) -> Option<EventObjectRole> {
        if !self.source_event {
            return None;
        }
        self.event_objects
            .iter()
            .find(|(path, _)| path == "/trigger/what")
            .map(|(_, role)| *role)
    }

    fn is_event_source(&self, event: &ResolvedRefEventObject) -> bool {
        self.source_event_role()
            .is_some_and(|role| crate::resolution::object_role_label(role) == event.role)
    }

    fn object(&mut self, index: usize, mut you: You) -> Proof<()> {
        use ast::{AbilityNode, ObjectRef};
        use object_evidence::{self as evidence, Reference};

        let tree = self.tree;
        let object = &tree.objects[index];
        let (path, field) = (object.path.as_str(), object.field.as_deref());
        if matches!(self.paths.condition(path), Some(ast::Condition::Kicked(_))) {
            self.kicked = Some(format!("{path}/what"));
        }
        let cost = self.paths.cost(path);
        let effect = self.paths.effect(path);
        if evidence::selects_sacrifice(cost, effect) {
            self.sacrificed.push(format!("{path}/what"));
        }
        if !path.is_empty() {
            // CR 113.10: an ability a static grants in quotes is accounted
            // as its own block, scoped to it.
            if field == Some("ability")
                && quoted_at(path)
                && tree.nodes(path).any(|node| ability_node(node).is_some())
            {
                return self.quoted(path);
            }
            // CR 113.10: a nested ability has its own scope.
            if tree
                .nodes(path)
                .any(|node| ability_node(node) == Some(true))
            {
                return Err(no("scope:nested-ability"));
            }
        }
        if let Some(category) = self.evidence.made.get(path) {
            self.choices.push(Choice {
                block: 0,
                step: path.to_owned(),
                category: (*category).to_owned(),
            });
        }
        // CR 607.2d: "the chosen" value is the one choice of its kind this
        // block made, else the one its entry ability made.
        if let Some(&chosen) = self.evidence.named.get(path)
            && object.members.iter().all(|member| {
                matches!(member, Member::Word { field, .. }
                    if matches!(field.as_str(), "choice" | "category" | "which"))
            })
            && tree
                .word(index, "which")
                .is_none_or(|which| which == "chosen")
        {
            let own: Vec<_> = self
                .choices
                .iter()
                .filter(|c| names_choice(chosen, &c.category))
                .collect();
            let entry = match own.as_slice() {
                [choice] => step_result(&choice.step, StepResultRole::Choice),
                [] => match self
                    .linked
                    .iter()
                    .filter(|c| names_choice(chosen, &c.category))
                    .collect::<Vec<_>>()
                    .as_slice()
                {
                    [choice] => ResolvedRef::LinkedResult(Box::new(ResolvedRefLinkedResult {
                        block: i64::try_from(choice.block).map_err(|_| no("choice:block"))?,
                        step: choice.step.clone(),
                        role: StepResultRole::Choice,
                    })),
                    [] => return Err(no("choice:unmade")),
                    _ => return Err(no("choice:ambiguous")),
                },
                _ => return Err(no("choice:ambiguous")),
            };
            self.refer(path.to_owned(), entry);
            return Ok(());
        }
        let static_effect = tree.nodes(path).find_map(|node| match node {
            AbilityNode::StaticEffect(effect) => Some(effect),
            _ => None,
        });
        let rider_entry = tree
            .nodes(path)
            .any(|node| matches!(node, AbilityNode::RiderEntry(_)));
        // CR 109.5, 118.9, 601.2b: "you" of an alternative cost is the
        // player casting the spell; CR 614.12, 707.9: of an entry copy, the
        // player the permanent enters under.
        match static_effect {
            Some(ast::StaticEffect::AlternativeCost(_)) => you = ControllerRole::ProspectiveCaster,
            Some(ast::StaticEffect::EntryCopy(_)) => you = ControllerRole::EnteringController,
            _ => {}
        }
        // CR 109.5, 614.12: the permanents a static's entry replacement
        // applies to are filtered from its controller's view; only what
        // happens as one enters is its entering controller's.
        let applies_to = you;
        if static_effect.is_some_and(enters_replacement) || rider_entry {
            you = ControllerRole::EnteringController;
        }
        let holds_static = static_effect.is_some() || rider_entry;
        if tree.nodes(path).any(|node| {
            matches!(node, AbilityNode::Ability(ast::Ability::Activated(block))
                if block.variable_definitions.is_some())
        }) {
            return Err(no("binding:variables"));
        }
        let scope = (self.bound_x.clone(), self.payer.clone());
        // CR 107.3: "where X is ..." defines X for its own sentence.
        let bindings: Vec<_> = object
            .members
            .iter()
            .filter_map(|member| match member {
                Member::Object(child) => Some(*child),
                Member::Word { .. } => None,
            })
            .filter(|child| tree.objects[*child].field.as_deref() == Some("bindings"))
            .collect();
        let bound_words = object
            .members
            .iter()
            .any(|member| matches!(member, Member::Word { field, .. } if field == "bindings"));
        if bound_words {
            return Err(no("binding:shape"));
        }
        if !bindings.is_empty() {
            match bindings.as_slice() {
                [binding]
                    if tree.word(*binding, "variable") == Some("x") && self.bound_x.is_none() =>
                {
                    self.bound_x = Some(format!("{path}/bindings/0"));
                }
                _ => return Err(no("binding:shape")),
            }
        }
        let amount = tree.nodes(path).find_map(|node| match node {
            AbilityNode::Amount(amount) => Some(amount),
            _ => None,
        });
        if matches!(amount, Some(ast::Amount::ThatMuch(_))) {
            let producer = self.quantity_antecedent(path)?;
            self.refer(
                path.to_owned(),
                step_result(producer, StepResultRole::Quantity),
            );
        }
        let amount_x = matches!(amount, Some(ast::Amount::X(_)))
            || tree.nodes(&format!("{path}/amount")).any(|node| {
                matches!(
                    node,
                    AbilityNode::KeywordAmount(ast::KeywordInstanceAmount::X)
                        | AbilityNode::LoyaltyCostAmount(ast::AbilityLoyaltyCostAmount::X)
                )
            });
        if amount_x {
            let entry = match (&self.bound_x, self.x_announced) {
                (Some(id), false) => bound_var(id),
                (None, true) => announced_x(),
                _ => return Err(no("binding:x-unannounced")),
            };
            self.refer(path.to_owned(), entry);
        }
        if self.evidence.x_symbols.contains(path) {
            // CR 107.3a, 107.3m: an activation cost's X is announced with
            // it; another {X} is the value its sentence's "where X is"
            // defines.
            let entry = match (
                &self.bound_x,
                self.kind == "activated" && field == Some("costs"),
            ) {
                (None, true) => announced_x(),
                (Some(id), false) => bound_var(id),
                _ => return Err(no("binding:x-symbol")),
            };
            for member in &object.members {
                if let Member::Word { path, field, value } = member
                    && field == "symbols"
                    && *value == "X"
                {
                    self.refer(path.clone(), entry.clone());
                }
            }
        }
        if field == Some("keywords")
            && let Some(keyword) = tree.nodes(path).find_map(|node| match node {
                AbilityNode::Keyword(keyword) => Some(keyword),
                _ => None,
            })
        {
            let class = keyword_cost(&keyword.keyword);
            if keyword.cost_modifications.is_some() {
                return Err(no("keyword:cost-modification"));
            }
            if class == KeywordCost::Static && keyword.cost.is_some() {
                return Err(no(
                    keywords::missing_machinery(&keyword.keyword).unwrap_or("keyword:static-cost")
                ));
            }
            you = match class {
                KeywordCost::Ward => {
                    self.payer = Some(Payer::Ref(event_player_ref("becomes-target")));
                    ControllerRole::AbilityController
                }
                KeywordCost::Payer(role) => role,
                KeywordCost::Ability => ControllerRole::AbilityController,
                KeywordCost::Static => ControllerRole::StaticController,
            };
        }
        // CR 400.7: a moved object is a new object; a source a cost moved
        // is known only by its last known information (CR 608.2h).
        if cost.is_some_and(evidence::cost_moves_source) {
            self.source_moved = true;
        }
        let in_trigger = event_mention(path);
        let role = self
            .event_objects
            .iter()
            .find(|(at, _)| at == path)
            .map(|(_, role)| *role);
        let printed_ref = tree.word(index, "ref");
        let reference = evidence::reference(self.paths, path);
        // CR 109.2, 603.2: a pronoun for the source names no other object.
        let mut names_source = false;
        if let Some(reference) = reference {
            match reference {
                Reference::Source => {
                    names_source = true;
                    self.source_event |= path == "/trigger/what";
                    // CR 603.2, 603.6c: the event names the source; the
                    // source a trigger mentions otherwise is still the source.
                    // In a union the event's object may be another.
                    let named = match role {
                        // A condition gates this one printed subject, which
                        // remains the explicit source (CR 201.5, 603.4).
                        Some(_) if path == "/trigger/event/what" => Named::Source,
                        Some(role) => Named::TriggerRole {
                            role,
                            alias: path == "/trigger/what",
                        },
                        None => Named::Source,
                    };
                    self.named.push((named, path.to_owned()));
                    // CR 113.7a, 608.2h, 603.10a: a source that left through
                    // its own trigger event is read by its last known
                    // information, and can still deal damage. An instruction
                    // acting on it acts on the object it became, which the
                    // trigger finds as its event's object (CR 400.7, 400.7e);
                    // the acting lowerer decides whether it can.
                    if self.left
                        && !in_trigger
                        && acts_on(path)
                        && let Some(role) = self.source_event_role()
                    {
                        self.refer(path.to_owned(), event_object(role));
                    } else {
                        self.refer(path.to_owned(), source());
                    }
                }
                // CR 115.4: "any target" is a target.
                Reference::Object(object @ (ObjectRef::Target(_) | ObjectRef::AnyTarget(_))) => {
                    let slot = self.target(path)?;
                    // CR 109.2: a description without "card" or a zone
                    // names a permanent on the battlefield.
                    if matches!(
                        object,
                        ObjectRef::Target(target)
                            if matches!(target.filter.cls, None | Some(ast::ObjectFilterCls::Permanent))
                                && target.filter.zone.is_none()
                    ) && !self.permanent_targets.contains(&slot)
                    {
                        self.permanent_targets.push(slot);
                    }
                    if let ObjectRef::Target(target) = object
                        && !in_trigger
                        && let Some(relation) = target_relation(target)
                    {
                        self.player_row(path, Ok(Candidate::Related(relation, target_ref(slot))));
                    }
                    self.refer(path.to_owned(), target_ref(slot));
                    let named = if in_trigger {
                        Named::UnprovedTriggerObject
                    } else {
                        Named::Target(slot)
                    };
                    self.named.push((named, path.to_owned()));
                }
                // CR 301.5f, 303.4m: what the source is attached to. A
                // source that its trigger event or a cost moved names its
                // last-known host (CR 113.7a, 608.2h); one an instruction
                // moves is unproved.
                Reference::Object(ObjectRef::Variant29(_) | ObjectRef::Fortified(_)) => {
                    if self.instruction_moved {
                        return Err(no("attached:source-moved"));
                    }
                    self.refer(
                        path.to_owned(),
                        ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {})),
                    );
                    let named = match role {
                        Some(role) => Named::TriggerRole {
                            role,
                            alias: path == "/trigger/what",
                        },
                        // A trigger's host subject with no event-object
                        // role is unproved for a later pronoun: "it" is the
                        // object that acted (CR 603.2), while the words
                        // "enchanted/equipped" read the current host (CR
                        // 301.5f, 303.4m), another object once the Aura or
                        // Equipment is attached elsewhere (CR 701.3a).
                        None if in_trigger => Named::UnprovedTriggerObject,
                        // An explicitly attached host names that host even
                        // when the pattern supplies no event-object role.
                        None => Named::Attached,
                    };
                    self.named.push((named, path.to_owned()));
                }
                Reference::Object(object) if evidence::evaluated(object) => {
                    self.evaluated(path.to_owned());
                    let named = match role {
                        Some(role) => Named::TriggerRole { role, alias: false },
                        None if in_trigger => Named::UnprovedTriggerObject,
                        None => Named::Selection,
                    };
                    self.named.push((named, path.to_owned()));
                }
                // CR 702.33d: "if it was kicked" asks of the source, the
                // permanent the kicked spell became.
                Reference::Object(ObjectRef::It(_))
                    if self.source_event && self.kicked.as_deref() == Some(path) =>
                {
                    self.refer(path.to_owned(), source());
                    names_source = true;
                }
                Reference::Object(ObjectRef::It(_) | ObjectRef::That(_) | ObjectRef::Them(_))
                | Reference::EntryObject => {
                    let (it, one, description) = match reference {
                        Reference::Object(ObjectRef::That(that)) => {
                            (false, that.plural.is_none(), Some(that.filter.as_ref()))
                        }
                        Reference::Object(ObjectRef::Them(_)) => (false, false, None),
                        _ => (true, true, None),
                    };
                    let cls = description.and_then(|filter| filter.cls);
                    let types = description
                        .and_then(|filter| filter.types.as_deref())
                        .unwrap_or_default();
                    let named = match self.cast_spell(path) {
                        Some(cast) => step_result(cast, StepResultRole::Objects),
                        None => self.antecedent(&Anaphor {
                            path,
                            it,
                            one,
                            cls,
                            types,
                            described: description.is_some_and(|filter| {
                                cls.is_some()
                                    || !types.is_empty()
                                    || filter
                                        .all_of
                                        .as_ref()
                                        .is_some_and(|group| !group.is_empty())
                                    || filter
                                        .any_of
                                        .as_ref()
                                        .is_some_and(|group| !group.is_empty())
                            }),
                        })?,
                    };
                    // CR 608.2c: "reveal a card from among them" ("put one
                    // of them") selects one of the instruction's objects,
                    // or of the cards a search found (CR 701.23a).
                    if (path.ends_with("/fromAmong") || path.ends_with("/pool"))
                        && let ResolvedRef::StepResult(result) = &named
                        && (result.role == StepResultRole::Objects
                            || (result.role == StepResultRole::Selection
                                && result.step.ends_with("/for")))
                    {
                        self.refined.push(result.step.clone());
                        if let Some(choice) = step_of(path)
                            && matches!(
                                self.paths.effect(choice),
                                Some(ast::Effect::ChooseObject(_))
                            )
                        {
                            self.chosen.push((result.step.clone(), choice.to_owned()));
                        }
                    }
                    names_source = matches!(named, ResolvedRef::Source(_))
                        || matches!(&named, ResolvedRef::EventObject(event) if self.is_event_source(event));
                    self.refer(path.to_owned(), named);
                }
                // CR 608.2c: "the rest" are the objects of the one group a
                // selection was drawn from that the selection left, as the
                // remainder of the instruction that moves them.
                Reference::Object(ObjectRef::Rest(rest))
                    if rest.of.is_none() && rest.exclude.is_none() =>
                {
                    // CR 608.2c-d: after "choose N ... at random", the
                    // objects of its pool the pick left.
                    let step = step_of(path).ok_or_else(|| no("rest:step"))?;
                    let pick = previous_step(step).filter(|pick| {
                        matches!(self.paths.effect(pick), Some(ast::Effect::ChooseRandom(_)))
                    });
                    let group = match pick {
                        Some(pick) => pick,
                        None => {
                            let [_] = self.refined.as_slice() else {
                                return Err(no("rest:group"));
                            };
                            step.to_owned()
                        }
                    };
                    self.refer(
                        path.to_owned(),
                        step_result(group, StepResultRole::Remainder),
                    );
                }
                // CR 701.21a: "the sacrificed creature" is the one object
                // the block's sacrifice selected. CR 601.2b, 601.2h: in a
                // spell, it may instead be the one object the spell's
                // additional cost recorded, an earlier block of the face.
                Reference::Object(ObjectRef::Related(related))
                    if resolution::contextual_sacrifice(related) =>
                {
                    let cost = self.cost_sacrifice.filter(|_| self.kind == "spell");
                    let reference = match (self.sacrificed.as_slice(), cost) {
                        ([step], None) => {
                            if !step.starts_with("/costs/")
                                && !step_of(step).is_some_and(|s| {
                                    s != step_of(path).unwrap_or_default() && after(s, path)
                                })
                            {
                                return Err(no("related:sacrificed"));
                            }
                            step_result(step, StepResultRole::Selection)
                        }
                        ([], Some(cost)) => {
                            ResolvedRef::LinkedResult(Box::new(ResolvedRefLinkedResult {
                                block: i64::try_from(cost.block).map_err(|_| no("cost:block"))?,
                                step: cost.step.clone(),
                                role: StepResultRole::Selection,
                            }))
                        }
                        _ => return Err(no("related:sacrificed")),
                    };
                    self.refer(path.to_owned(), reference);
                }
                // CR 115.1d, 608.2c: "Choose two target creature cards ...
                // return the chosen cards": the one target group the block
                // declared, which the target proof ties to its occurrence.
                Reference::Object(ObjectRef::ChoiceResult(choice))
                    if choice.which == ast::ObjectFilterChosenColorWhich::Chosen =>
                {
                    let declared: Vec<i64> = self
                        .named
                        .iter()
                        .filter_map(|(named, at)| match named {
                            Named::Target(slot)
                                if step_of(at).is_some_and(|step| {
                                    matches!(
                                        self.paths.effect(step),
                                        Some(ast::Effect::DeclareTarget(_))
                                    ) && after(step, path)
                                }) =>
                            {
                                Some(*slot)
                            }
                            _ => None,
                        })
                        .collect();
                    let [slot] = declared.as_slice() else {
                        return Err(no("ref:choice-result"));
                    };
                    self.refer(path.to_owned(), target_ref(*slot));
                }
                // "They gain haste": a recipient pronoun is "them".
                Reference::Recipient => {
                    let named = self.antecedent(&Anaphor {
                        path,
                        it: false,
                        one: false,
                        cls: None,
                        types: &[],
                        described: false,
                    })?;
                    self.refer(path.to_owned(), named);
                    return Ok(());
                }
                // CR 614.1a: this static replacement's affected object is
                // the object named in the replaced move.
                Reference::Object(ObjectRef::ReplacementEventObject(_))
                    if let Some(affected) = self
                        .paths
                        .ability("")
                        .and_then(|block| affected_move(block, path)) =>
                {
                    self.refer(path.to_owned(), affected);
                }
                // CR 614.1a: the folded "exile it instead" exiles the spell
                // the preceding resolution cast made.
                Reference::Object(ObjectRef::ReplacementEventObject(_))
                    if let Some(step) =
                        path.strip_suffix("/replacement/replace/effects/0/steps/0/what")
                        && let Some(cast) =
                            self.cast_spell(&format!("{step}/replacement/event/what")) =>
                {
                    self.refer(path.to_owned(), step_result(cast, StepResultRole::Objects));
                }
                Reference::Object(ObjectRef::ReplacementEventObject(_))
                    if let Some(affected) = self.installed_move_target(path) =>
                {
                    self.refer(path.to_owned(), affected);
                }
                // CR 707.12: "the copy" / "the copies" are the objects of
                // the one earlier copy-card step of this mode.
                Reference::Object(ObjectRef::CopyResult(_)) => {
                    let copy = self.copy_card_step(path)?;
                    self.refer(path.to_owned(), step_result(&copy, StepResultRole::Objects));
                }
                _ => return Err(Decline(format!("ref:{}", printed_ref.unwrap_or("object")))),
            }
        } else if printed_ref == Some("affected-object")
            && self.member_of("/effect/scope/spells", path)
        {
            // CR 601.2f: "for each target" of a cost rule counts the
            // targets of each spell the rule adjusts.
            self.refer(path.to_owned(), bound_var("/effect/scope/spells"));
        } else if let Some(printed) = printed_ref {
            return Err(Decline(format!("ref:{printed}")));
        } else if let Some(printed) = tree.word(index, "player") {
            use ast::PlayerRef as P;
            let Some(player) = self.paths.player(path) else {
                return Err(Decline(format!("player:{printed}")));
            };
            let in_trigger = event_mention(path);
            match player {
                P::You(_) => {
                    let you = controller(you);
                    self.refer(path.to_owned(), you);
                }
                P::TargetPlayer(_) | P::TargetOpponent(_) => {
                    let slot = self.target(path)?;
                    self.refer(path.to_owned(), target_ref(slot));
                    self.named.push((Named::Player, path.to_owned()));
                    self.player_row(path, Ok(Candidate::Named(target_ref(slot))));
                }
                // CR 608.2c: "the owner of target permanent" is one player
                // a later "that player" or "they" may name.
                P::Controller(_) | P::Owner(_)
                    if !in_trigger
                        && matches!(
                            self.paths.object(&format!("{path}/of")),
                            Some(ObjectRef::Target(_))
                        ) =>
                {
                    self.evaluated(path.to_owned());
                    let relation = if matches!(player, P::Owner(_)) {
                        PlayerRelation::Owner
                    } else {
                        PlayerRelation::Controller
                    };
                    let slot = self.target(&format!("{path}/of"))?;
                    self.player_row(path, Ok(Candidate::Related(relation, target_ref(slot))));
                }
                // CR 608.2c: a player chosen or evaluated as the
                // instruction resolves needs a bound variable; a trigger's
                // player other than its event's has no accounted role.
                P::APlayer(_) | P::AnOpponent(_) | P::Controller(_) | P::Owner(_) => {
                    self.evaluated(path.to_owned());
                    let code = if in_trigger {
                        "ref:unrepresented"
                    } else {
                        "ref:evaluated"
                    };
                    self.player_row(path, Err(code));
                }
                // A member of the group an instruction evaluates is in
                // scope only within that instruction.
                P::EachOpponent(_) | P::EachPlayer(_) => {
                    self.evaluated(path.to_owned());
                    self.member_row(path);
                }
                P::EachOpponentOf(_) => {
                    self.evaluated(path.to_owned());
                    self.member_row(path);
                }
                P::Group(group) if listed_player_group(group) => {
                    self.evaluated(path.to_owned());
                    self.member_row(path);
                }
                // CR 502.3: "each other player's untap step" is every player
                // but the static's controller, fixed by the typed untap
                // static; its "you" is the static's controller.
                P::Filtered(filtered)
                    if filtered.random.is_none()
                        && matches!(*filtered.base, P::EachPlayer(_))
                        && crate::operands::player_filter_fields(&filtered.filter)
                            == ["otherThan"]
                        && matches!(filtered.filter.other_than.as_deref(), Some(P::You(_)))
                        && path.strip_suffix("/step/owner").is_some_and(|effect| {
                            tree.nodes(effect).any(|node| {
                                matches!(
                                    node,
                                    AbilityNode::StaticEffect(ast::StaticEffect::UntapDuringStep(
                                        _
                                    ))
                                )
                            })
                        }) =>
                {
                    self.evaluated(path.to_owned());
                    self.evaluated(format!("{path}/base"));
                    self.refer(format!("{path}/filter/otherThan"), controller(you));
                    return Ok(());
                }
                // Its base and filter are the phrase itself: each player,
                // less the controller.
                player if each_other_player(player) => {
                    self.evaluated(path.to_owned());
                    self.evaluated(format!("{path}/base"));
                    self.member_row(path);
                    return Ok(());
                }
                // CR 608.2c: resolved once every mention is recorded.
                P::They(_) => self.player_anaphor(path, Pronoun::Personal),
                P::ThatPlayer(_) | P::ThePlayer(_) => {
                    self.player_anaphor(path, Pronoun::Demonstrative);
                }
                // CR 506.2, 508.5: this explicit role belongs to the
                // creature in the attack event, or a static's own source.
                P::DefendingPlayer(_) => {
                    use mtg_contracts::kir::EventPlayerRole as Role;
                    let candidate = match (self.kind, self.trigger) {
                        (
                            "triggered",
                            Some(
                                ast::Trigger::Attacks(_)
                                | ast::Trigger::AttacksAndIsntBlocked(_)
                                | ast::Trigger::BecomesBlocked(_),
                            ),
                        ) if !self.grouped => {
                            Candidate::Named(kernel_player_ref(Role::DefendingPlayer))
                        }
                        ("triggered", Some(ast::Trigger::PlayerAttacks(attack)))
                            if attack.per == ast::TriggerPlayerAttacksPer::Attacker =>
                        {
                            Candidate::Named(kernel_player_ref(Role::DefendingPlayer))
                        }
                        ("static", _) => Candidate::Related(PlayerRelation::Defending, source()),
                        _ => return Err(no("player:defending-player")),
                    };
                    match &candidate {
                        Candidate::Named(player) => self.refer(path.to_owned(), player.clone()),
                        Candidate::Related(relation, of) => {
                            self.derive(path.to_owned(), *relation, of.clone());
                        }
                    }
                    self.player_row(path, Ok(candidate));
                }
                P::AttackingPlayer(_) if !in_trigger => {
                    let player =
                        kernel_player_ref(mtg_contracts::kir::EventPlayerRole::AttackingPlayer);
                    if !self.player_rows.iter().any(|row| {
                        event_mention(&row.at) && row.named == Ok(Candidate::Named(player.clone()))
                    }) {
                        return Err(no("player:attacking-player"));
                    }
                    self.refer(path.to_owned(), player);
                }
                // CR 508.3: these complete player filters are read by the
                // defender matcher, independently of a body player's scope.
                P::Filtered(_) | P::EnchantedPlayer(_)
                    if matches!(
                        self.trigger,
                        Some(ast::Trigger::Attacks(_) | ast::Trigger::PlayerAttacks(_))
                    ) && (path == "/trigger/whom" || path.starts_with("/trigger/whom/"))
                        && super::events::attack_player(player).is_some() =>
                {
                    self.evaluated(path.to_owned());
                }
                P::Filtered(filtered)
                    if let Some(read) = crate::rules::card_result::player_result_read(filtered) =>
                {
                    let prior = self.player_result_antecedent(path, filtered, read)?;
                    self.refer(path.to_owned(), step_result(prior, StepResultRole::Player));
                }
                // CR 102.2-102.3, 608.2h: the players a count reads, each by
                // its own measure; the base and filter are walked as members.
                P::Filtered(_)
                    if path.strip_suffix("/of").is_some_and(|count| {
                        tree.nodes(count).any(|node| {
                            matches!(node, AbilityNode::Amount(ast::Amount::PlayerCount(_)))
                        })
                    }) =>
                {
                    self.evaluated(path.to_owned());
                }
                // Located boundaries, each with its owner: filtered groups,
                // "each opponent of", "those players" and "a player" groups
                // (CAP-5 PRs 3 and 5); the chosen player, "any one of" and
                // "a player of choice" (S2); the enchanted player (S4); the
                // attacking player (S3); an event's player in a replacement
                // or prevention (S5); the monarch and the initiative
                // (designations); "your team" (CR 102.3-102.4); "that player
                // or that permanent's controller" (a union of sorts); the
                // active player and a definite player (no accounted role).
                P::Filtered(_)
                | P::ThosePlayers(_)
                | P::Group(_)
                | P::ChosenPlayer(_)
                | P::AnyOneOf(_)
                | P::PlayerOfChoice(_)
                | P::EnchantedPlayer(_)
                | P::AttackingPlayer(_)
                | P::ReplacementEventPlayer(_)
                | P::PreventionEventPlayer(_)
                | P::TheMonarch(_)
                | P::TheInitiativeHolder(_)
                | P::YourTeam(_)
                | P::ThatPlayerOrController(_)
                | P::ActivePlayer(_)
                | P::Definite(_) => return Err(Decline(format!("player:{printed}"))),
            }
        } else if field == Some("to")
            && let Some(to) = tree.nodes(path).find_map(|node| match node {
                AbilityNode::DamageTarget(to) => Some(to),
                _ => None,
            })
        {
            match to {
                ast::DamageTarget::AnyTarget(_) => {
                    let slot = self.target(path)?;
                    self.refer(path.to_owned(), target_ref(slot));
                }
                ast::DamageTarget::Object(_)
                | ast::DamageTarget::Player(_)
                | ast::DamageTarget::Each(_) => {}
                _ => {
                    let to = tree.word(index, "to").unwrap_or_default();
                    return Err(Decline(format!("to:{to}")));
                }
            }
        }
        // CR 118.12a: a cost in a condition is paid by the condition's
        // player: "that player" pays as the named player, "its controller"
        // as the controller the condition evaluates; a player chosen as it
        // resolves ("unless any player pays {2}") is not accounted.
        if field == Some("condition") {
            match self.paths.condition(path) {
                Some(ast::Condition::Pays(pays)) => match &*pays.who {
                    ast::PlayerRef::You(_) => {}
                    // "Unless its controller pays": the controller the
                    // condition evaluates is the payer.
                    ast::PlayerRef::Controller(_) => {
                        self.payer = Some(Payer::Ref(step_result(
                            format!("{path}/who"),
                            StepResultRole::Selection,
                        )));
                    }
                    // Any other payer is the one player accounted at the
                    // condition's printed `who`, once its anaphors resolve.
                    _ => self.payer = Some(Payer::As(format!("{path}/who"))),
                },
                Some(ast::Condition::AlternativeCostPaid(_) | ast::Condition::Variant27(_)) => {
                    return Err(no("payer:condition"));
                }
                _ => {}
            }
        }
        // Effects whose unprinted creator or recipient is the controller.
        if tree.word(index, "cost").is_some() {
            if matches!(
                cost,
                Some(
                    ast::Cost::Choice(_)
                        | ast::Cost::CollectEvidence(_)
                        | ast::Cost::Forage(_)
                        | ast::Cost::Waterbend(_)
                )
            ) {
                return Err(no("payment:intrinsic"));
            }
            let payer = match &self.payer {
                Some(payer) => payer.clone(),
                None => Payer::Ref(controller(you)),
            };
            self.pay(format!("{path}/payer"), &payer);
            let zone = match cost {
                Some(ast::Cost::Mill(_)) => true,
                Some(ast::Cost::Discard(discard)) => {
                    matches!(*discard.what, ast::CostDiscardWhat::Hand)
                }
                _ => false,
            };
            if zone {
                self.pay(format!("{path}/zone-owner"), &payer);
            }
            // CR 107.5, 107.6: {T} and {Q} are this object's own.
            if matches!(cost, Some(ast::Cost::TapSelf(_) | ast::Cost::UntapSelf(_))) {
                self.refer(format!("{path}/source"), source());
            }
        }
        // CR 508.1: "whenever you attack" is its controller declaring
        // attackers.
        if tree
            .nodes(path)
            .any(|node| matches!(node, AbilityNode::Trigger(ast::Trigger::YouAttack(_))))
        {
            let you = controller(you);
            self.refer(format!("{path}/who"), you);
        }
        let your_turn = tree.nodes(path).any(|node| {
            use ast::{Condition, Duration, EffectGrantPlayPermissionDuration as Permission};
            matches!(
                node,
                AbilityNode::Condition(Condition::YourTurn(_) | Condition::NotYourTurn(_))
                    | AbilityNode::Duration(
                        Duration::YourNextTurn(_)
                            | Duration::EndOfYourNextTurn(_)
                            | Duration::YourNextEndStep(_)
                            | Duration::YourNextUpkeep(_)
                    )
                    | AbilityNode::PermissionDuration(
                        Permission::YourNextTurn(_)
                            | Permission::EndOfYourNextTurn(_)
                            | Permission::YourNextEndStep(_)
                            | Permission::YourNextUpkeep(_)
                    )
            )
        });
        if your_turn {
            let you = controller(you);
            self.refer(format!("{path}/whose"), you);
        }
        let implicit_who = match effect {
            Some(ast::Effect::CreateToken(step)) => step.who.is_none(),
            Some(ast::Effect::MoveZone(step)) => step.who.is_none(),
            Some(ast::Effect::PutCounters(step)) => step.who.is_none(),
            _ => false,
        };
        if implicit_who {
            let you = controller(you);
            self.refer(format!("{path}/who"), you);
        }
        let mut owners = vec![];
        let (members, deferred) = self.ordered(index);
        // A member's printed order against each later deferred member is
        // unproved: it is walked while any of them names an object.
        let first_late = members.len() - deferred;
        let last_mention = members[first_late..]
            .iter()
            .rposition(|member| {
                matches!(member, Member::Object(child)
                    if self.mentions(&tree.objects[*child].path))
            })
            .map(|at| first_late + at);
        for (at, member) in members.iter().enumerate() {
            // A decline ends the walk, so the count is restored only on success.
            let unordered = usize::from(last_mention.is_some_and(|last| at < last));
            self.unordered += unordered;
            match member {
                Member::Word {
                    path: at,
                    field: key,
                    value,
                } => {
                    let you = if key == "what" && holds_static {
                        applies_to
                    } else {
                        you
                    };
                    self.word(at.as_str(), key.as_str(), value, you)?;
                    if matches!(
                        relation(key, value, self.opening_hand),
                        Relation::MovedOwner
                    ) && field != Some(key.as_str())
                        && tree.word(index, key) == Some(value)
                    {
                        owners.push(key.as_str());
                    }
                }
                Member::Object(child) => {
                    let you =
                        if tree.objects[*child].field.as_deref() == Some("what") && holds_static {
                            applies_to
                        } else {
                            you
                        };
                    self.walk(*child, you)?;
                }
            }
            self.unordered -= unordered;
        }
        // CR 201.5: "other"/"another", after the object's own members so
        // that every reference it prints counts as context.
        if resolution::other_polarity(self.paths, path) == Some(true) {
            self.other(path, &format!("{path}/other"))?;
        }
        // CR 400.3: "its owner's hand" names the owner of the moved object;
        // CR 110.2a: so does "under its owner's control".
        for key in owners {
            let what = format!("{path}/what");
            let of = match self
                .out
                .iter()
                .rev()
                .find(|entry| entry_path(entry) == what)
            {
                Some(RefEntry::Ref(row)) => row.r#ref.as_ref().clone(),
                Some(RefEntry::Evaluated(_)) => step_result(what, StepResultRole::Selection),
                _ => return Err(no(&format!("{key}:owner-of"))),
            };
            self.derive(format!("{path}/{key}"), PlayerRelation::Owner, of);
        }
        // CR 604.2, 608.2c: what a static ability's condition checks ("as
        // long as you control your commander") is not an object its effect
        // acts on, so it is no antecedent for a later "other".
        if reference.is_some() && !names_source && !path.starts_with("/effect/condition/") {
            self.mentioned = true;
        }
        // Later pronouns may name what this instruction introduced, or the
        // new object a moved one became (CR 400.7).
        // A mode's sentence is an instruction of its own (CR 700.2).
        let (_, local) = mode_split(path);
        if !local.is_empty()
            && step_of(local) == Some(local)
            && let Some(produced) = effect.and_then(evidence::produced)
        {
            // The instruction's objects replace what it named, which stays
            // known by its last known information (CR 608.2h).
            let inside = format!("{path}/");
            let (moved, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.named)
                .into_iter()
                .partition(|(_, at)| at.starts_with(&inside));
            self.named = kept;
            // CR 701.20a, 608.2d: cards revealed or chosen in place are the
            // instruction's objects, not an earlier object it moved.
            let moved = if produced == evidence::Produced::InPlace {
                vec![]
            } else {
                moved
            };
            // CR 400.7: a card put onto the battlefield is known afterwards
            // only as the new permanent.
            let onto_battlefield = produced == evidence::Produced::Battlefield;
            self.named.push((
                Named::Produced {
                    moved,
                    onto_battlefield,
                },
                path.to_owned(),
            ));
            // CR 701.20a, 608.2c: revealing cards "until" some are found
            // selects those cards from the group the step produced: "that
            // card" names the found card and "the rest" the others.
            if let Some(ast::Effect::ScanLibrary(_)) = effect {
                self.refined.push(path.to_owned());
                self.named.push((Named::Selection, format!("{path}/until")));
            }
        } else if let Some(effect) = effect {
            if evidence::introduces(effect) {
                // CR 400.7 changes no other object's identity here: an
                // instruction a step performs ("Otherwise, create a token")
                // makes objects a later pronoun may mean, ranked with the
                // rest (CR 608.2c).
                self.introduced.push(path.to_owned());
                self.named.push((
                    Named::Produced {
                        moved: vec![],
                        onto_battlefield: false,
                    },
                    path.to_owned(),
                ));
            }
            if evidence::blocks_prior_object(effect) {
                self.moves.push(path.to_owned());
            }
            // CR 400.2, 608.2h: an object an instruction moved into a
            // library is known afterwards only by its last known
            // information, not as a card a later instruction can act on.
            if evidence::hides(effect) {
                let what = format!("{path}/what");
                for entry in &self.out {
                    let at = entry_path(entry);
                    if let RefEntry::Ref(row) = entry
                        && (at == what || at.starts_with(&format!("{what}/")))
                    {
                        self.hidden
                            .push((row.r#ref.as_ref().clone(), path.to_owned()));
                    }
                }
            }
        }
        (self.bound_x, self.payer) = scope;
        Ok(())
    }

    /// CR 614.1a: the consequence refers to the exact subject of the proposed move.
    fn installed_move_target(&self, path: &str) -> Option<ResolvedRef> {
        let subject = self.paths.installed_move_subject(path)?;
        self.out.iter().find_map(|entry| match entry {
            RefEntry::Ref(row)
                if row.path == subject && matches!(row.r#ref.as_ref(), ResolvedRef::Target(_)) =>
            {
                Some(row.r#ref.as_ref().clone())
            }
            _ => None,
        })
    }

    /// CR 608.2g, 614.1a: in "If that spell would be put into a graveyard,
    /// exile it instead." right after a sentence that casts a card while
    /// resolving, "that spell" is the spell that cast made.
    /// The one copy-card step of `path`'s mode before `path`.
    fn copy_card_step(&self, path: &str) -> Proof<String> {
        let (mode, _) = mode_split(path);
        let mut copies = vec![];
        for sentence in (0..)
            .map(|s| format!("{mode}/effects/{s}"))
            .take_while(|sentence| self.paths.sentence(sentence).is_some())
        {
            for step in (0..)
                .map(|k| format!("{sentence}/steps/{k}"))
                .take_while(|step| self.paths.effect(step).is_some())
            {
                if matches!(self.paths.effect(&step), Some(ast::Effect::CopyCard(_)))
                    && after(&step, path)
                    && !path.starts_with(&format!("{step}/"))
                {
                    copies.push(step);
                }
            }
        }
        let [copy] = <[String; 1]>::try_from(copies).map_err(|_| no("ref:copy-result"))?;
        Ok(copy)
    }

    fn cast_spell(&self, path: &str) -> Option<String> {
        let step = path.strip_suffix("/replacement/event/what")?;
        let ast::Effect::CreateReplacement(replacement) = self.paths.effect(step)? else {
            return None;
        };
        let sentence = step.strip_suffix("/steps/0")?;
        let (head, n) = sentence.rsplit_once('/')?;
        let previous = format!("{head}/{}", n.parse::<usize>().ok()?.checked_sub(1)?);
        let last = (0..)
            .map(|k| format!("{previous}/steps/{k}"))
            .take_while(|step| self.paths.effect(step).is_some())
            .last()?;
        (matches!(
            crate::rules::move_exile(replacement),
            Ok(crate::rules::MoveExile::CastSpell)
        ) && matches!(self.paths.effect(&last), Some(ast::Effect::PlayCard(_))))
        .then_some(last)
    }
}

/// The one self-replacement step of a sentence's effect.
fn self_replacement(sentence: &ast::Sentence) -> Option<usize> {
    one_step(sentence, |step| {
        matches!(step, ast::Effect::SelfReplacement(_))
    })
}

/// Clause pieces of `text` at `separator` (followed by a space or the end)
/// outside quotes and parentheses, each with its separator, leading
/// whitespace skipped.
pub(super) fn clauses(text: &str, separator: char) -> Vec<(usize, usize)> {
    let mut pieces = vec![];
    let (mut depth, mut quote, mut start) = (0i32, false, None);
    let mut chars = text.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if start.is_none() && !ch.is_whitespace() {
            start = Some(i);
        }
        let next_space = chars.peek().is_none_or(|(_, c)| *c == ' ');
        match ch {
            '"' | '“' | '”' => quote = !quote,
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == separator && !quote && depth == 0 && next_space => {
                if let Some(s) = start.take() {
                    pieces.push((s, i + c.len_utf8()));
                }
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        pieces.push((s, text.len()));
    }
    pieces
}

enum Owner {
    Fields(Vec<String>),
    Bullet,
}

/// CR 706.3a: the rows of the result table the block's last step prints,
/// with the roll's sentence and the rows' pointer.
fn dice_table(
    effects: &[ast::Sentence],
) -> Option<(String, String, &[ast::DiceResultTableRowsItem])> {
    let i = effects.len().checked_sub(1)?;
    let j = effects[i].steps.len().checked_sub(1)?;
    let ast::Effect::RollDice(roll) = &effects[i].steps[j] else {
        return None;
    };
    let table = roll.table.as_deref()?;
    Some((
        format!("/effects/{i}"),
        format!("/effects/{i}/steps/{j}/table/rows"),
        &table.rows,
    ))
}

/// A row's printed results ("1—9", "20", "15+") are exactly its range.
fn printed_dice_range(printed: &str, range: &ast::DiceRange) -> bool {
    let number = |text: &str| text.parse::<i64>().ok();
    match range {
        ast::DiceRange::Exact(exact) => number(printed) == Some(exact.value),
        ast::DiceRange::Closed(closed) => printed.split_once('—').is_some_and(|(low, high)| {
            number(low) == Some(closed.minimum) && number(high) == Some(closed.maximum)
        }),
        ast::DiceRange::Variant2(open) => {
            open.range == ast::DiceRangeVariant2Range::AtLeast
                && printed
                    .strip_suffix('+')
                    .is_some_and(|low| number(low) == Some(open.value))
        }
        ast::DiceRange::AnyOf(_) => false,
    }
}

/// A trigger comma followed by another item in the same printed list.
fn list_tail(after_comma: &str) -> bool {
    let Some(mut rest) = after_comma.strip_prefix(' ') else {
        return false;
    };
    if let Some(non) = rest.strip_prefix("non")
        && let Some((modifier, _)) = non.split_once([' ', ','])
        && !modifier.is_empty()
        && modifier
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-')
    {
        return true;
    }
    loop {
        if rest.starts_with("and ") || rest.starts_with("or ") || rest.starts_with("and/or ") {
            return true;
        }
        let Some((item, tail)) = rest.split_once(", ") else {
            return false;
        };
        if item.is_empty() || item.contains([',', '.', ' ']) {
            return false;
        }
        rest = tail;
    }
}

fn printed_limit(sentence: &str) -> bool {
    sentence.starts_with("Activate only")
        || sentence.starts_with("Activate this ability only")
        || sentence.starts_with("Activate no more")
        || sentence.starts_with("This ability triggers only")
        || sentence.starts_with("This ability costs")
        || sentence.starts_with("Any player may activate")
        || sentence.starts_with("You may activate")
        || sentence.starts_with("It can be activated")
        || sentence.starts_with("Spend only")
}

fn chapter_prefix(body: &str) -> Option<usize> {
    let (numerals, _) = body.split_once(" —")?;
    numerals
        .split(", ")
        .all(|n| !n.is_empty() && n.bytes().all(|b| matches!(b, b'I' | b'V' | b'X')))
        .then_some(numerals.len() + " —".len())
}

/// The block's span certificate over its printed line.
fn spans(
    ability: &ast::Ability,
    fields: &SpanFields<'_>,
    text: &str,
) -> Proof<BlockResolutionSpans> {
    let mut lines = text.split('\n');
    let header = lines.next().unwrap_or_default();
    let mut segments: Vec<(usize, usize, Vec<String>)> = vec![];
    let mut pos = 0;
    if let Some(label) = fields.block.ability_word {
        let opening = format!("{label} — ");
        if matches!(ability, ast::Ability::Chapter(_)) || !header.starts_with(&opening) {
            return Err(no("spans:ability-word"));
        }
        segments.push((0, opening.len() - 1, vec!["/abilityWord".into()]));
        pos = opening.len();
    }
    let rest: Vec<String> = fields
        .block
        .fields
        .iter()
        .filter(|&&field| !matches!(field, "effects" | "abilityWord"))
        .map(|field| format!("/{field}"))
        .collect();
    let body = &header[pos..];
    let lead = body.len() - body.trim_start().len();
    match fields.block.effects {
        None => {
            if !body.trim().is_empty() {
                segments.push((pos + lead, pos + body.trim_end().len(), vec![String::new()]));
            }
        }
        Some(effects) => {
            let mut prefix = 0;
            if matches!(
                ability,
                ast::Ability::Activated(_) | ast::Ability::Loyalty(_)
            ) {
                prefix = clauses(body, ':')
                    .first()
                    .ok_or_else(|| no("spans:cost"))?
                    .1;
            } else if let ast::Ability::Triggered(triggered) = ability {
                let commas: Vec<(usize, usize)> = clauses(body, ',')
                    .into_iter()
                    .filter(|c| !list_tail(&body[c.1..]))
                    .collect();
                prefix = commas.first().ok_or_else(|| no("spans:trigger"))?.1;
                if triggered.condition.is_some() {
                    if !body[prefix..].trim_start().starts_with("if ") {
                        return Err(no("spans:trigger-if"));
                    }
                    prefix = commas
                        .iter()
                        .find(|c| c.0 >= prefix)
                        .ok_or_else(|| no("spans:trigger-if"))?
                        .1;
                }
            } else if matches!(ability, ast::Ability::Chapter(_)) {
                prefix = chapter_prefix(body).ok_or_else(|| no("spans:chapter"))?;
            } else if !rest.is_empty() && !matches!(ability, ast::Ability::Spell(_)) {
                return Err(no("spans:fields"));
            }
            let sentences: Vec<(usize, usize)> = clauses(&body[prefix..], '.')
                .into_iter()
                .map(|(a, b)| (prefix + a, prefix + b))
                .collect();
            // CR 601.2b, 700.2a: the two sentences of a conditional modal
            // header belong to the same declaration. The modal lowerer
            // checks the words, including whether the alternate is optional.
            let sentences = match (sentences.as_slice(), effects) {
                ([(start, _), (_, end)], [effect])
                    if matches!(effect.steps.as_slice(),
                        [ast::Effect::Modal(modal)] if modal.conditional_count.is_some()) =>
                {
                    vec![(*start, *end)]
                }
                _ => sentences,
            };
            if prefix > 0 {
                if rest.is_empty() {
                    return Err(no("spans:prefix"));
                }
                segments.push((pos + lead, pos + prefix, rest.clone()));
            }
            // Folded clauses complete an earlier sentence's field.
            let mut folded: Vec<(usize, usize, Vec<String>)> = vec![];
            let mut kept: Vec<(usize, usize)> = vec![];
            for (a, b) in sentences {
                let sentence = &body[a..b];
                let kept_len = kept.len();
                if !kept.is_empty() && sentence.starts_with("Spend this mana only") {
                    folded.push((a, b, vec![format!("/effects/{}", kept.len() - 1)]));
                } else if let Some(i) = kept.len().checked_sub(1).filter(|&i| {
                    (sentence.starts_with("If that mana is spent")
                        || sentence.starts_with("When that mana is spent")
                        || sentence.starts_with("When you spend this mana"))
                        && effects.get(i).is_some_and(|sentence| {
                            matches!(sentence.steps.first(),
                                Some(ast::Effect::AddMana(mana)) if mana.riders.is_some())
                        })
                }) {
                    // CR 106.6: "If that mana is spent on …" ("When that
                    // mana is spent …", "When you spend this mana …") is
                    // the rider of the mana the sentence before it adds.
                    folded.push((a, b, vec![format!("/effects/{i}/steps/0/riders")]));
                } else if !kept.is_empty()
                    && matches!(
                        sentence,
                        "It can't be regenerated." | "They can't be regenerated."
                    )
                {
                    let i = kept.len() - 1;
                    let j = effects
                        .get(i)
                        .and_then(|sentence| {
                            one_step(sentence, |step| {
                                matches!(step, ast::Effect::Destroy(destroy)
                            if destroy.regeneration_forbidden.is_some())
                            })
                        })
                        .ok_or_else(|| no("spans:regeneration"))?;
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/regenerationForbidden")],
                    ));
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    matches!(
                        sentence,
                        "You may choose new targets for the copy."
                            | "You may choose a new target for the copy."
                    ) && effects.get(kept_len - 1).is_some_and(|before| {
                        one_step(before, |step| {
                            matches!(step, ast::Effect::CopyStackObject(copy)
                            if copy.retarget.as_ref().is_some_and(|choice| {
                                choice.optional.is_some()
                                    && matches!(choice.who.as_ref(), ast::PlayerRef::You(_))
                            }))
                        })
                        .is_some()
                    })
                }) {
                    // CR 707.10c: a printed retarget sentence can continue
                    // the preceding instruction's copy.
                    last.1 = b;
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    restates_types(sentence) && effects.get(kept_len - 1).is_some_and(adds_types)
                }) {
                    // CR 205.1b: "It's still a land" restates that the
                    // sentence before it adds types to the object's own.
                    last.1 = b;
                } else if let Some((i, j)) = kept_len
                    .checked_sub(1)
                    .filter(|_| restates_token(sentence))
                    .and_then(|i| Some(i).zip(created_token(effects.get(i)?)))
                {
                    // CR 111.4: the characteristics of the token the
                    // sentence before it creates, or only its quoted
                    // abilities.
                    let part = if quotes_only(sentence) {
                        "/abilities"
                    } else {
                        ""
                    };
                    folded.push((a, b, vec![format!("/effects/{i}/steps/{j}/token{part}")]));
                } else if let Some(last) = kept.last_mut().filter(|_| {
                    sentence.starts_with("Otherwise, ")
                        && effects
                            .get(kept_len - 1)
                            .is_some_and(|sentence| sentence.otherwise.is_some())
                }) {
                    // CR 608.2c: "Otherwise, ..." prints the alternative
                    // steps of the sentence before it.
                    last.1 = b;
                } else if let Some(j) = kept
                    .len()
                    .checked_sub(1)
                    .filter(|_| sentence.contains(" instead"))
                    .and_then(|i| self_replacement(effects.get(i)?))
                {
                    // CR 614.1a, 614.6: "... instead" completes the
                    // self-replacement step of the sentence before it.
                    folded.push((a, b, vec![format!("/effects/{}/steps/{j}", kept.len() - 1)]));
                } else if let Some((i, j, k)) = kept_len
                    .checked_sub(1)
                    .filter(|_| sentence.starts_with("If "))
                    .and_then(|i| {
                        let j = one_step(effects.get(i)?, |step| {
                            matches!(step, ast::Effect::FlipCoin(_))
                        })?;
                        let ast::Effect::FlipCoin(flip) = &effects[i].steps[j] else {
                            return None;
                        };
                        let outcomes = format!("/effects/{i}/steps/{j}/outcomes/");
                        let k = folded
                            .iter()
                            .filter(|(_, _, owners)| {
                                owners.iter().any(|o| o.starts_with(&outcomes))
                            })
                            .count();
                        // One printed sentence for each outcome's one sentence.
                        (flip.outcomes.as_ref()?.get(k)?.effects.len() == 1).then_some((i, j, k))
                    })
                {
                    // CR 705.2: each "If you win/lose the flip, ..." prints
                    // the next outcome of the flip the sentence before it
                    // prints.
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/outcomes/{k}/effects/0")],
                    ));
                } else {
                    kept.push((a, b));
                }
            }
            let mut n = kept.len();
            let mut limits = vec![];
            while n > effects.len() && printed_limit(&body[kept[n - 1].0..kept[n - 1].1]) {
                limits.insert(0, kept[n - 1]);
                n -= 1;
            }
            if n != effects.len()
                || (!limits.is_empty() && rest.is_empty())
                || (prefix == 0 && !rest.is_empty() && limits.is_empty())
            {
                return Err(no("spans:sentences"));
            }
            // CR 602.5: an activated ability's "Activate only ..." sentence
            // prints its restriction field, as the final sentence, exactly
            // when the field is present.
            if let ast::Ability::Activated(activated) = ability {
                let restricted = activated.restriction.is_some();
                let printed = |(a, b): &(usize, usize)| body[*a..*b].starts_with("Activate ");
                if limits.iter().filter(|limit| printed(limit)).count() != usize::from(restricted)
                    || (restricted && !limits.last().is_some_and(printed))
                {
                    return Err(no("spans:restriction"));
                }
            }
            let mut clauses: Vec<(usize, usize, Vec<String>)> = kept[..n]
                .iter()
                .enumerate()
                .map(|(i, (a, b))| (pos + a, pos + b, vec![format!("/effects/{i}")]))
                .chain(folded.into_iter().map(|(a, b, k)| (pos + a, pos + b, k)))
                .collect();
            clauses.sort_by_key(|c| c.0);
            segments.extend(clauses);
            segments.extend(
                limits
                    .into_iter()
                    .map(|(a, b)| (pos + a, pos + b, rest.clone())),
            );
        }
    }
    let mut out: Vec<(usize, usize, Owner)> = vec![];
    let mut add = |start: usize, end: usize, owner: Owner| {
        if let (Owner::Fields(fields), Some((_, last_end, Owner::Fields(last)))) =
            (&owner, out.last_mut())
            && last == fields
            && *last_end <= start
        {
            *last_end = (*last_end).max(end);
            return;
        }
        out.push((start, end, owner));
    };
    for (start, end, fields) in segments {
        add(start, end, Owner::Fields(fields));
    }
    let options: Vec<&str> = lines.collect();
    if let Some((roll, pointer, rows)) = fields.block.effects.and_then(dice_table)
        && !options.is_empty()
    {
        // CR 706.3a: one printed "<results> | <instruction>" line per row;
        // the results are the roll's table, checked here, and the
        // instruction the row's one sentence.
        if options.len() != rows.len() || rows.iter().any(|row| row.effects.len() != 1) {
            return Err(no("spans:table"));
        }
        let mut base = header.len() + 1;
        for (index, (line, row)) in options.iter().zip(rows).enumerate() {
            let (range, body) = line.split_once(" | ").ok_or_else(|| no("spans:table"))?;
            if !printed_dice_range(range, &row.range) {
                return Err(no("spans:table-range"));
            }
            add(
                base,
                base + range.len() + " |".len(),
                Owner::Fields(vec![roll.clone()]),
            );
            let start = base + range.len() + " | ".len();
            add(
                start,
                start + body.trim_end().len(),
                Owner::Fields(vec![format!("{pointer}/{index}/effects/0")]),
            );
            base += line.len() + 1;
        }
    } else if !options.is_empty() {
        if options
            .iter()
            .any(|l| !(l.starts_with("• ") || l.starts_with("+ ")))
        {
            return Err(no("spans:bullet"));
        }
        let pointer = fields
            .options(options.len())
            .ok_or_else(|| no("spans:options"))?;
        let mut base = header.len() + 1;
        for (index, line) in options.iter().enumerate() {
            let mark = line.chars().next().map_or(0, char::len_utf8);
            add(base, base + mark, Owner::Bullet);
            let body = &line[mark + 1..];
            add(
                base + mark + 1,
                base + mark + 1 + body.trim_end().len(),
                Owner::Fields(vec![format!("{pointer}/{index}")]),
            );
            base += line.len() + 1;
        }
    }
    let offset = |value| i64::try_from(value).map_err(|_| no("spans:offset"));
    let segments = out
        .into_iter()
        .map(|(start, end, owner)| {
            let (start, end) = (offset(start)?, offset(end)?);
            Ok(match owner {
                Owner::Fields(fields) => {
                    SpanSegment::Fields(Box::new(SpanSegmentFields { start, end, fields }))
                }
                Owner::Bullet => SpanSegment::Trivia(Box::new(SpanSegmentTrivia {
                    start,
                    end,
                    trivia: LitBullet::Bullet,
                })),
            })
        })
        .collect::<Proof<_>>()?;
    Ok(BlockResolutionSpans {
        certificate: Box::new(SpanCertificate {
            bytes: offset(text.len())?,
            segments,
        }),
    })
}

/// CR 107.4, 107.5, 107.6, 107.14: the symbols a block prints, proved
/// clause by clause against the AST fields its span certificate assigns
/// to that clause.
///
/// | Printed | AST reading |
/// | --- | --- |
/// | a mana symbol (`{2}`, `{G}`, `{C}`, `{S}`, `{X}`, hybrid `{W/B}`, `{2/U}`, Phyrexian `{U/P}`) | one entry of a `symbols` array, spelled as printed |
/// | one plain mana symbol opening a spent-to-cast condition | that condition's color and minimum of one |
/// | `{T}` | a `tap-self` cost |
/// | `{E}` | one unit of a fixed `get-counters` energy count |
/// | "two" … "ten" before a symbol | that many of it ("Add six {G}") |
///
/// An "… instead" sentence folded onto a self-replacement step prints its
/// condition and replacement; the sentence before it prints the original
/// (CR 614.1a, 614.6).
///
/// A clause's printed symbols, quoted abilities included, must equal the
/// symbols its fields read, excluding fields another clause owns. A symbol
/// with no reading (`{Q}`, whose cost is outside the vocabulary, a `{P}`
/// mode cost, `{TK}`, an X count of `{E}`) or a
/// read symbol the clause does not print declines the block.
fn printed_symbols(
    fields: &SpanFields<'_>,
    tree: &Tree<'_>,
    line: &ingest::SourceLine,
    spans: &BlockResolutionSpans,
    paths: &AbilityPaths<'_>,
    refs: &[RefEntry],
) -> Proof<()> {
    use ast::PrintedSymbol;

    let text = &line.text;
    let owned: Vec<_> = spans
        .certificate
        .segments
        .iter()
        .filter_map(|segment| match segment {
            SpanSegment::Fields(fields) => Some(fields),
            SpanSegment::Trivia(_) => None,
        })
        .map(|segment| {
            let offset = |value| usize::try_from(value).map_err(|_| no("symbols:spans"));
            Ok((
                offset(segment.start)?,
                offset(segment.end)?,
                &segment.fields,
            ))
        })
        .collect::<Proof<_>>()?;
    let pointers: Vec<&str> = owned
        .iter()
        .flat_map(|(_, _, f)| f.iter())
        .map(String::as_str)
        .collect();
    let nested_fields = |field: &str| -> Vec<&str> {
        pointers
            .iter()
            .copied()
            .filter(|p| {
                p.strip_prefix(field)
                    .is_some_and(|part| part.starts_with('/'))
            })
            .collect()
    };
    let mut groups: Vec<(&[String], BTreeMap<String, u64>)> = vec![];
    for (_, _, fields) in &owned {
        if !groups.iter().any(|(g, _)| *g == fields.as_slice()) {
            groups.push((fields, BTreeMap::new()));
        }
    }
    let mut opening = None;
    for (index, ch) in text.char_indices() {
        if ch == '{' {
            opening = Some(index);
        } else if ch == '}'
            && let Some(start) = opening.take().filter(|start| *start + 1 < index)
        {
            let at = start + 1;
            let Some((a, b, owned_fields)) = owned.iter().find(|(a, b, _)| *a <= at && at < *b)
            else {
                return Err(no("symbols:outside-clause"));
            };
            let mut conditions = line
                .node_starts
                .iter()
                .filter(|(_, position)| **position == Some(start))
                .flat_map(|(path, _)| {
                    tree.nodes(path).filter_map(move |node| match node {
                        ast::AbilityNode::Condition(
                            condition @ ast::Condition::ManaSpentToCast(_),
                        ) => Some((path, condition)),
                        _ => None,
                    })
                });
            if let Some((path, condition)) = conditions.next() {
                // CR 107.4a,c, 601.2h: prove the comparison's own printed
                // occurrence before counting the other symbols in this clause.
                if conditions.next().is_some()
                    || start < *a
                    || index >= *b
                    || text[index + 1..].trim_start().starts_with('{')
                    || symbol_factor(&text[..start])? != 1
                    || !owned_fields
                        .iter()
                        .any(|field| fields.owns_symbol(field, path, &nested_fields(field)))
                    || !spent_mana_symbol(
                        turn_facts::spell_cast(condition, kir::HistoryWindow::CommittedCast)
                            .or_else(|| {
                                turn_facts::entry_mana(
                                    paths.trigger("/trigger"),
                                    refs,
                                    path,
                                    condition,
                                )
                            }),
                        &text[start..=index],
                    )
                {
                    return Err(no("symbols:unread"));
                }
                continue;
            }
            let (_, printed) = groups
                .iter_mut()
                .find(|(g, _)| *g == owned_fields.as_slice())
                .expect("a group for each span's fields");
            *printed.entry(text[start..=index].to_owned()).or_default() +=
                symbol_factor(&text[..start])?;
        }
    }
    for (group, printed) in &groups {
        let mut read = BTreeMap::new();
        for field in group.iter() {
            if !fields.contains(field) {
                return Err(no("symbols:field"));
            }
            let nested = nested_fields(field);
            for (path, symbol) in fields.symbols.iter() {
                if !fields.owns_symbol(field, path, &nested) {
                    continue;
                }
                match symbol {
                    PrintedSymbol::Mana(symbols) => {
                        for symbol in *symbols {
                            *read.entry(format!("{{{symbol}}}")).or_default() += 1;
                        }
                    }
                    PrintedSymbol::OneMana(symbol) => {
                        *read.entry(format!("{{{symbol}}}")).or_default() += 1;
                    }
                    PrintedSymbol::Tap => *read.entry("{T}".to_owned()).or_default() += 1,
                    PrintedSymbol::Energy(ast::Amount::Fixed(n)) => {
                        let count =
                            u64::try_from(n.value).map_err(|_| no("symbols:energy-count"))?;
                        *read.entry("{E}".to_owned()).or_default() += count;
                    }
                    PrintedSymbol::Energy(_) => return Err(no("symbols:energy-count")),
                }
            }
        }
        if read != *printed {
            let unread = printed
                .iter()
                .any(|(s, n)| read.get(s).is_none_or(|r| r < n));
            return Err(no(if unread {
                "symbols:unread"
            } else {
                "symbols:unprinted"
            }));
        }
    }
    Ok(())
}

fn spent_mana_symbol(check: Option<turn_facts::Check>, symbol: &str) -> bool {
    let Some(turn_facts::Check {
        query:
            kir::HistoryQuery {
                aggregate:
                    kir::HistoryAggregate::Sum {
                        field: kir::HistoryField::ManaSpent { color: Some(color) },
                    },
                ..
            },
        cmp: kir::Cmp::AtLeast,
        value,
    }) = check
    else {
        return false;
    };
    value == Quantity::from(1)
        && ingest::mana_cost(symbol).is_ok_and(|cost| cost.colored == [color])
}

/// An exact printed count word immediately before a symbol. For non-ASCII
/// boundaries, require a printed space or a punctuation mark used in clauses.
fn symbol_factor(before_brace: &str) -> Proof<u64> {
    let Some(before_space) = before_brace.strip_suffix(' ') else {
        return Ok(1);
    };
    let prefix = before_space.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
    let count = match &before_space[prefix.len()..] {
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        _ => return Ok(1),
    };
    match prefix.chars().next_back() {
        Some(ch) if ch.is_ascii_digit() || ch == '_' => Ok(1),
        None => Ok(count),
        Some(ch)
            if ch.is_ascii()
                || ch.is_whitespace()
                || matches!(ch, '“' | '”' | '‘' | '’' | '—' | '–') =>
        {
            Ok(count)
        }
        _ => Err(no("symbols:count-word")),
    }
}

/// CR 614.1a: the affected object of the source's proposed move is the
/// source itself ("if this would die, exile it instead"). The static
/// lowerer proves the complete replacement.
fn affected_move(ability: &ast::Ability, path: &str) -> Option<ResolvedRef> {
    if path != "/effect/replacement/replace/effects/0/steps/0/what" {
        return None;
    }
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let ast::StaticEffect::Replacement(replacement) = block.effect.as_ref() else {
        return None;
    };
    let ast::ReplacementEvent::MoveZone(event) = replacement.replacement.event.as_ref() else {
        return None;
    };
    let ast::ReplacementInstructionReplace::Effects(effect) =
        replacement.replacement.replace.as_ref()
    else {
        return None;
    };
    let step = effect.effects.first()?.steps.first()?;
    let ast::Effect::Exile(exile) = step else {
        return None;
    };
    let ast::ObjectRef::ReplacementEventObject(object) = exile.what.as_ref() else {
        return None;
    };
    if object.role != ast::ObjectRefReplacementEventObjectRole::Affected {
        return None;
    }
    match event.what.as_ref() {
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) => Some(source()),
        ast::ObjectRef::Filter(_) => Some(bound_var("/effect/replacement/event/what")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SOULS_ATTENDANT: &str =
        include_str!("../../../../tests/fixtures/cards/045a9d3d-c20d-427f-a77b-0bffc6f55526.json");
    const DAWNBRINGER_CLERIC: &str =
        include_str!("../../../../tests/fixtures/cards/0146f430-da82-48d3-a576-c2b05101797f.json");
    const VAMPIRE_HOUNDS: &str =
        include_str!("../../../../tests/fixtures/cards/0184d74b-e9aa-4b5a-8db0-b15cecbc17fb.json");
    const SCAVENGING_OOZE: &str =
        include_str!("../../../../tests/fixtures/cards/1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67.json");
    const ELDRITCH_PACT: &str =
        include_str!("../../../../tests/fixtures/cards/281ea9b6-055a-4274-90b3-c74311a6f863.json");
    const SPARKTONGUE_DRAGON: &str =
        include_str!("../../../../tests/fixtures/cards/1817acd5-5ed0-47b8-8e56-4715a488867e.json");

    fn first_ability(raw: &str) -> Value {
        let row: Value = serde_json::from_str(raw).unwrap();
        row["faces"][0]["result"]["abilities"][0].clone()
    }

    /// JSON fixtures carry no printed evidence: their nodes are taken as
    /// printed in tree order.
    fn tree_starts(tree: &Tree<'_>) -> BTreeMap<String, Option<usize>> {
        tree.objects
            .iter()
            .enumerate()
            .map(|(at, object)| (object.path.clone(), Some(at)))
            .collect()
    }

    fn test_refs(ability: Value, permanent: bool) -> Proof<Vec<Value>> {
        let typed = ast::Ability::deserialize(&ability).unwrap();
        let tree = Tree::new(&typed, None);
        Ok(refs(
            &AbilityPaths::new(&typed),
            &tree,
            &tree_starts(&tree),
            permanent,
            false,
            &[],
            None,
        )?
        .into_iter()
        .map(|entry| serde_json::to_value(entry).unwrap())
        .collect())
    }

    #[test]
    fn unable_players_need_a_mandatory_action_that_settles() {
        let discard = json!({
            "effect": "discard", "who": {"player": "each-opponent"},
            "what": {"ref": "filter", "filter": {"cls": "card"},
                     "count": {"amount": "fixed", "value": 1}}
        });
        let mut ability = json!({
            "kind": "triggered", "trigger": {"trigger": "enters", "what": {"ref": "this", "noun": "creature"}},
            "effects": [
                {"steps": [discard.clone()]},
                {"steps": [{
                    "effect": "for-each",
                    "each": {"player": "filtered", "base": {"player": "each-opponent"}, "filter": {"precedingAction": "unable"}},
                    "effects": [{"steps": [{
                        "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "fixed", "value": 1}
                    }]}],
                    "processing": "instruction-wise"
                }]}
            ]
        });
        assert!(test_refs(ability.clone(), true).unwrap().contains(&json!({
            "path": "/effects/1/steps/0/each",
            "ref": {"ref": "step-result", "step": "/effects/0/steps/0", "role": "player"}
        })));
        ability["effects"][0]["steps"][0] = json!({
            "effect": "self-replacement",
            "original": discard,
            "condition": {"condition": "control", "who": {"player": "you"}, "what": {
                "ref": "filter", "filter": {"types": ["artifact"]},
                "count": {"amount": "fixed", "value": 1}
            }},
            "instead": [{
                "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "fixed", "value": 1}
            }],
            "targetPolicy": "retain-original"
        });
        let Err(Decline(reason)) = test_refs(ability, true) else {
            panic!("substituting the action cannot prove inability");
        };
        assert_eq!(reason, "player_result:replacement_substitutes_action");
    }

    #[test]
    fn artifact_cost_multiplier_names_the_spell_being_cast() {
        let ability = first_ability(include_str!(
            "../../../../tests/fixtures/cards/95803a5a-9f98-4764-b6bd-6cf4cdcb740b.json"
        ));
        assert_eq!(
            ability["effect"]["multiplier"]["of"]["types"],
            json!(["artifact"])
        );
        let refs = test_refs(ability, true).unwrap();
        assert!(
            refs.contains(&json!({
                "path": "/effect/multiplier/of/controlledBy/of",
                "ref": {"ref": "bound-var", "id": "/effect/scope/spells"}
            })),
            "{refs:?}"
        );
    }

    /// The printed line of the record's first block.
    fn text(raw: &str) -> String {
        let row: Value = serde_json::from_str(raw).unwrap();
        row["faces"][0]["result"]["lines"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// What the typed admission check declines in `ability`.
    fn admission(ability: Value) -> Option<String> {
        let typed = ast::Ability::deserialize(&ability).unwrap();
        unadmitted(&Tree::new(&typed, None))
            .err()
            .map(|Decline(reason)| reason)
    }

    fn proved(raw: &str, permanent: bool) -> Proof<Value> {
        let line = text(raw);
        let typed = ast::Ability::deserialize(&first_ability(raw)).unwrap();
        let tree = Tree::new(&typed, None);
        Ok(json!({
            "refs": refs(&AbilityPaths::new(&typed), &tree, &tree_starts(&tree), permanent, false, &[], None)?,
            "steps": resolution::step_entries(&typed).unwrap(),
            "spans": spans(&typed, &SpanFields::new(&typed), &line)?,
        }))
    }

    fn assert_block(
        block: &Value,
        bytes: u64,
        segs: usize,
        steps: usize,
        refs_len: usize,
        key_refs: &[Value],
        label: &str,
    ) {
        let cert = &block["spans"]["certificate"];
        assert_eq!(cert["bytes"], json!(bytes), "{label}: bytes");
        let segments = cert["segments"].as_array().unwrap();
        assert_eq!(segments.len(), segs, "{label}: segs");
        assert_eq!(
            segments.first().unwrap()["start"],
            json!(0),
            "{label}: start"
        );
        assert_eq!(
            segments.last().unwrap()["end"],
            json!(bytes),
            "{label}: end"
        );
        assert_eq!(
            block["steps"].as_array().unwrap().len(),
            steps,
            "{label}: steps"
        );
        let got_refs = block["refs"].as_array().unwrap();
        assert_eq!(got_refs.len(), refs_len, "{label}: refs len {got_refs:?}");
        for expected in key_refs {
            assert!(
                got_refs.contains(expected),
                "{label}: missing ref {expected} in {got_refs:?}"
            );
        }
    }

    /// CR 109.5, 201.5, 602.1, 603.1, 608.2c, 700.2: an "another" trigger
    /// filter, modal bullets with targets, and a discard cost each prove
    /// their exact refs, steps, and byte-span certificates.
    #[test]
    fn printed_blocks_prove_their_pinned_account() {
        for (label, raw, bytes, segs, steps, refs_len, key_refs) in [
            (
                "souls-attendant",
                SOULS_ATTENDANT,
                54,
                2,
                1,
                3,
                vec![
                    json!({"path":"/trigger/what/filter/other","ref":{"ref":"source"}}),
                    json!({"evaluated":"selection","path":"/trigger/what"}),
                ],
            ),
            (
                "dawnbringer-cleric",
                DAWNBRINGER_CLERIC,
                185,
                8,
                4,
                4,
                vec![
                    json!({"path":"/trigger/what","ref":{"ref":"source"}}),
                    json!({"path":"/effects/0/steps/0/options/1/effects/0/steps/0/what","ref":{"ref":"target","slot":0}}),
                    json!({"path":"/effects/0/steps/0/options/2/effects/0/steps/0/what","ref":{"ref":"target","slot":1}}),
                ],
            ),
            (
                "vampire-hounds",
                VAMPIRE_HOUNDS,
                68,
                2,
                1,
                3,
                vec![
                    json!({"evaluated":"selection","path":"/costs/0/what"}),
                    json!({"path":"/effects/0/steps/0/what","ref":{"ref":"source"}}),
                ],
            ),
        ] {
            assert_eq!(admission(first_ability(raw)), None);
            assert_block(
                &proved(raw, true).unwrap(),
                bytes,
                segs,
                steps,
                refs_len,
                &key_refs,
                label,
            );
        }
    }

    #[test]
    fn symbol_count_words_require_a_complete_printed_word() {
        assert_eq!(symbol_factor("Add six ").unwrap(), 6);
        assert_eq!(symbol_factor("“Add six ").unwrap(), 6);
        assert_eq!(symbol_factor("“six ").unwrap(), 6);
        assert_eq!(symbol_factor("stone ").unwrap(), 1);
        assert_eq!(symbol_factor("2six ").unwrap(), 1);
        assert_eq!(symbol_factor("mana_six ").unwrap(), 1);
        assert!(symbol_factor("ésix ").is_err());
    }

    #[test]
    fn unproved_shapes_decline() {
        // CR 110.4: "another" in a nonpermanent's ability names no source.
        let line = text(SOULS_ATTENDANT);
        let attendant = ast::Ability::deserialize(&first_ability(SOULS_ATTENDANT)).unwrap();
        assert!(test_refs(first_ability(SOULS_ATTENDANT), false).is_err());
        // CR 400.7, 608.2h: "it" in the condition after an exile is the
        // exiled target, known by its last known information.
        assert_block(
            &proved(SCAVENGING_OOZE, true).unwrap(),
            125,
            3,
            3,
            6,
            &[
                json!({"path":"/effects/0/steps/0/what","ref":{"ref":"target","slot":0}}),
                json!({"path":"/effects/1/condition/what","ref":{"ref":"target","slot":0}}),
                json!({"path":"/effects/1/steps/0/on","ref":{"ref":"source"}}),
            ],
            "scavenging-ooze",
        );
        // A sentence the AST does not carry, and a missing modal bullet.
        assert!(
            spans(
                &attendant,
                &SpanFields::new(&attendant),
                &format!("{line} Draw a card.")
            )
            .is_err()
        );
        let cleric_text = text(DAWNBRINGER_CLERIC);
        let cleric = ast::Ability::deserialize(&first_ability(DAWNBRINGER_CLERIC)).unwrap();
        let (shortened, _) = cleric_text.rsplit_once('\n').unwrap();
        assert!(spans(&cleric, &SpanFields::new(&cleric), shortened).is_err());
        // CR 608.2c-d: "If you do" after a sentence with two optional steps.
        let one = json!({"amount":"fixed","value":1});
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":one});
        let mut optional = draw.clone();
        optional["optional"] = json!(true);
        let spell = |effects: Vec<Value>| json!({"kind":"spell","effects":effects});
        let conditional = json!({"steps":[draw],"condition":{"condition":"you-do"}});
        assert!(
            test_refs(
                spell(vec![
                    json!({"steps":[optional, optional]}),
                    conditional.clone()
                ]),
                false
            )
            .is_err()
        );
        assert!(test_refs(spell(vec![json!({"steps":[optional]}), conditional]), false).is_ok());
        // A pronoun after a created token, or after a cost moved the
        // source, names no earlier object (CR 400.7, 608.2c).
        let tap = json!({"steps":[{"effect":"tap","what":{"ref":"target",
            "filter":{"types":["creature"]},"count":one,"selectionId":"t"}}]});
        let token = json!({"steps":[{"effect":"create-token","count":one,
            "token":{"colors":[],"supertypes":[],"types":["creature"],"subtypes":[],
                "keywords":[],"power":one,"toughness":one}}]});
        let change = json!({"sign":1,"amount":one});
        let pump = json!({"effect":"pump","what":{"ref":"it"},"power":change,"toughness":change});
        let pump_sentence = json!({"steps":[pump]});
        assert!(
            test_refs(
                spell(vec![tap.clone(), token, pump_sentence.clone()]),
                false
            )
            .is_err()
        );
        assert!(test_refs(spell(vec![tap, pump_sentence]), false).is_ok());
        let sacrifice = |step: Value| {
            json!({"kind":"activated",
            "costs":[{"cost":"sacrifice","what":{"ref":"this","noun":"creature"}}],
            "effects":[{"steps":[step]}]})
        };
        assert!(test_refs(sacrifice(pump), true).is_err());
        let damage = json!({"effect":"damage","source":{"ref":"it"},"amount":one,
            "to":{"to":"any-target","selectionId":"victim"}});
        assert!(test_refs(sacrifice(damage), true).is_ok());

        // CR 603.7e, 603.12: a reflexive body names the creating ability's
        // source in its own scope; it is a sentence after the one it reads.
        let row: Value = serde_json::from_str(SPARKTONGUE_DRAGON).unwrap();
        let mut reflexive = row["faces"][0]["result"]["abilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|ability| ability["kind"] == "triggered")
            .unwrap()
            .clone();
        reflexive["effects"][1]["steps"][0]["effects"][0]["steps"][0]["source"] =
            json!({"ref":"this","noun":"creature"});
        let refs = test_refs(reflexive.clone(), true).unwrap();
        assert!(refs.iter().any(|entry| entry["path"]
            == "/effects/1/steps/0/effects/0/steps/0/source"
            && entry["ref"]["ref"] == "source"
            && entry["scope"] == "/effects/1/steps/0"));
        let first = reflexive["effects"][1].clone();
        reflexive["effects"] = json!([first]);
        assert_eq!(
            test_refs(reflexive, true).unwrap_err().0,
            "scope:nested-ability"
        );
    }

    /// A variant, an instruction position, a relation word and a keyword
    /// printing outside the proved shapes each decline at the account,
    /// beside their admitted neighbours.
    #[test]
    fn typed_shapes_outside_the_account_decline() {
        let one = json!({"amount":"fixed","value":1});
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":one});
        let spell = |step: Value| json!({"kind":"spell","effects":[{"steps":[step]}]});
        let activated = |cost: Value| json!({"kind":"activated","costs":[cost],"effects":[{"steps":[draw.clone()]}]});
        // An instruction and a cost variant no lowerer of the account reads.
        assert_eq!(admission(spell(draw.clone())), None);
        assert_eq!(
            admission(spell(
                json!({"effect":"connive","what":{"ref":"this","noun":"creature"}})
            )),
            Some("vocabulary:effect=connive".into())
        );
        assert_eq!(admission(activated(json!({"cost":"tap-self"}))), None);
        assert_eq!(
            admission(activated(json!({"cost":"untap-self"}))),
            Some("vocabulary:cost=untap-self".into())
        );
        // CR 608.2c: an "Otherwise" step is an instruction; each lowerer
        // that reads one proves its shape and every other one rejects it.
        let sentence = |otherwise: Option<Value>| {
            let mut sentence = json!({"steps":[draw.clone()],
                "condition":{"condition":"you-do"}});
            if let Some(otherwise) = otherwise {
                sentence["otherwise"] = otherwise;
            }
            json!({"kind":"spell","effects":[sentence]})
        };
        assert_eq!(admission(sentence(None)), None);
        assert_eq!(
            admission(sentence(Some(
                json!({"on":"condition-false","steps":[draw.clone()]})
            ))),
            None
        );
        // A relation word the account does not prove.
        let destroy = |own: &str| {
            spell(json!({"effect":"destroy","what":{"ref":"each",
                "filter":{"types":["creature"],"own":own}}}))
        };
        assert!(test_refs(destroy("you"), false).is_ok());
        assert_eq!(
            test_refs(destroy("opponent"), false).unwrap_err().0,
            "relation:own=opponent"
        );
        // CR 702.33a: a keyword's additional costs decline beside its cost.
        let kicker = |extra: Option<Value>| {
            let mut keyword = json!({"keyword":"kicker","cost":[{"cost":"mana","symbols":["1"]}]});
            if let Some(extra) = extra {
                keyword["additionalCosts"] = extra;
            }
            json!({"kind":"keywords","keywords":[keyword]})
        };
        assert_eq!(admission(kicker(None)), None);
        assert_eq!(
            admission(kicker(Some(json!([[{"cost":"mana","symbols":["2"]}]])))),
            Some("keyword:additional-costs".into())
        );
    }

    fn typed_face(raw: &str) -> Vec<ast::Ability> {
        let row: Value = serde_json::from_str(raw).unwrap();
        Vec::deserialize(&row["faces"][0]["result"]["abilities"]).unwrap()
    }

    /// CR 607.2d, 614.12: the typed entry choices of two unrelated frozen
    /// cards and the "chosen" carriers their other abilities print; a chosen
    /// type names any type category, a chosen value only its own.
    #[test]
    fn entry_choices_and_chosen_carriers_are_typed() {
        // Sol Grail: "As this artifact enters, choose a color."
        let grail = typed_face(include_str!(
            "../../../../tests/fixtures/cards/0396ef40-3774-4684-9971-160aaccf6ac6.json"
        ));
        // Unclaimed Territory: "As this land enters, choose a creature type."
        let territory = typed_face(include_str!(
            "../../../../tests/fixtures/cards/584b15f2-6ae9-413a-8b8d-9244dbea4878.json"
        ));
        let made = |face: &[ast::Ability]| {
            entry_choices(face)
                .into_iter()
                .map(|c| (c.block, c.step, c.category))
                .collect::<Vec<_>>()
        };
        let step = "/effect/effects/0/steps/0".to_owned();
        assert_eq!(made(&grail), [(0, step.clone(), "color".to_owned())]);
        assert_eq!(made(&territory), [(0, step, "creature-type".to_owned())]);
        fn named(ability: &ast::Ability) -> Vec<(String, Chosen<'_>)> {
            ScalarEvidence::new(ability).named.into_iter().collect()
        }
        assert_eq!(
            named(&grail[1]),
            [(
                "/effects/0/steps/0/mana/choice".to_owned(),
                Chosen::Value(Some("color"))
            )]
        );
        assert_eq!(
            named(&territory[2]),
            [(
                "/effects/0/steps/0/restriction/uses/0/filter/chosenType".to_owned(),
                Chosen::Type
            )]
        );
        // The entry ability makes the choice; the abilities naming it do not.
        assert!(ScalarEvidence::new(&grail[1]).made.is_empty());
        assert!(named(&grail[0]).is_empty());
        assert!(names_choice(Chosen::Type, "creature-type"));
        assert!(names_choice(Chosen::Value(Some("color")), "color"));
        assert!(!names_choice(Chosen::Value(Some("color")), "creature-type"));
        assert!(!names_choice(Chosen::Value(None), "color"));
        assert!(!names_choice(Chosen::Type, "color"));
    }

    /// CR 107.3a, 601.2f: an activation cost's `{X}` is a typed cost symbol;
    /// a cost reduction's `{X}` is not one of the activation's costs.
    #[test]
    fn x_symbols_are_typed_list_items() {
        // Amoeboid Changeling: "{X}: Until end of turn, ..."
        let changeling = typed_face(include_str!(
            "../../../../tests/fixtures/cards/17e905ca-c0bd-473d-95a7-e180ba5fea43.json"
        ));
        // Wurmcoil-style cost reduction: "This ability costs {X} less to activate."
        let reduction = typed_face(include_str!(
            "../../../../tests/fixtures/cards/1cf27d78-d6ae-4fa2-9c8d-c277913f821c.json"
        ));
        let x = |ability: &ast::Ability| {
            ScalarEvidence::new(ability)
                .x_symbols
                .into_iter()
                .collect::<Vec<_>>()
        };
        assert_eq!(x(&changeling[1]), ["/costs/0"]);
        let reduced = x(&reduction[1]);
        assert!(!reduced.is_empty());
        assert!(reduced.iter().all(|path| !path.starts_with("/costs/")));
    }

    /// CR 608.2c-d: "If you do" needs the bare sentence before it with
    /// exactly one optional instruction its controller decides.
    #[test]
    fn a_decision_follows_one_bare_optional_sentence() {
        let one = json!({"amount":"fixed","value":1});
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":one});
        let mut optional = draw.clone();
        optional["optional"] = json!(true);
        let mut decided = optional.clone();
        decided["decidedBy"] = json!({"player":"each-opponent"});
        let you_do = json!({"steps":[draw],"condition":{"condition":"you-do"}});
        let mut you_dont = you_do.clone();
        you_dont["condition"] = json!({"condition":"you-dont"});
        let linked = |effects: Vec<Value>| {
            let ability =
                ast::Ability::deserialize(json!({"kind":"spell","effects":effects})).unwrap();
            decisions_linked(&AbilityPaths::new(&ability))
        };
        assert!(linked(vec![json!({"steps":[optional]}), you_do.clone()]));
        assert!(linked(vec![json!({"steps":[optional]}), you_dont.clone()]));
        assert!(linked(vec![json!({"steps":[draw]})]));
        // No sentence before it, a conditional or bound one, two optional
        // instructions, none, or one another player decides.
        assert!(!linked(vec![you_do.clone()]));
        let mut conditional = json!({"steps":[optional]});
        conditional["condition"] = json!({"condition":"you-do"});
        assert!(!linked(vec![
            json!({"steps":[optional]}),
            conditional,
            you_do.clone()
        ]));
        assert!(!linked(vec![
            json!({"steps":[optional, optional]}),
            you_do.clone()
        ]));
        assert!(!linked(vec![json!({"steps":[draw]}), you_do.clone()]));
        assert!(!linked(vec![json!({"steps":[decided]}), you_do.clone()]));
        // CR 701.21a: a bare mandatory sacrifice may find nothing, so "If
        // you do" follows it; "If you don't" and an each-player sacrifice
        // do not.
        let sacrifice = json!({"effect":"sacrifice","who":{"player":"you"},
            "what":{"ref":"filter","filter":{"types":["creature"]},"count":one}});
        assert!(linked(vec![json!({"steps":[sacrifice]}), you_do.clone()]));
        assert!(!linked(vec![json!({"steps":[sacrifice]}), you_dont]));
        let mut each = sacrifice.clone();
        each["who"] = json!({"player":"each-player"});
        assert!(!linked(vec![json!({"steps":[each]}), you_do]));
    }

    /// CR 118.12, 608.2c: the subject of "if [player] does" names the prior
    /// sentence's decider; a consequent pronoun keeps the one-antecedent
    /// rule. Gix, Yawgmoth Praetor: "its controller may pay 1 life. If they
    /// do, they draw a card." The subject is the creature's controller, but
    /// the consequent "they" could also be the damaged opponent (CR 603.2).
    #[test]
    fn a_decision_subject_names_its_decider_but_a_consequent_they_stays_ambiguous() {
        let controller = json!({"player":"controller","of":{"ref":"it"}});
        let gix = |drawer: Value, subject: Value| {
            json!({"kind":"triggered","trigger":{"trigger":"deals-damage",
                "what":{"ref":"filter","filter":{"types":["creature"]},
                    "count":{"amount":"fixed","value":1}},
                "combat":true,"to":{"player":"an-opponent"}},
            "effects":[{"steps":[{"effect":"pay-cost","who":controller,
                "costs":[{"cost":"pay-life","amount":{"amount":"fixed","value":1}}],
                "optional":true,"decidedBy":controller}]},
            {"steps":[{"effect":"draw","who":drawer,"amount":{"amount":"fixed","value":1}}],
                "condition":{"condition":"preceding-action","who":subject,"outcome":"performed"},
                "conditionKind":"if"}]})
        };
        let they = json!({"player":"they"});
        let refs = test_refs(gix(json!({"player":"you"}), they.clone()), true).unwrap();
        assert!(refs.contains(&json!({"path": "/effects/1/condition/who",
            "derived": {"relation": "controller",
                "of": {"ref": "event-object", "role": "deals-damage"}}})));
        assert_eq!(
            test_refs(gix(they.clone(), they), true).unwrap_err().0,
            "ref:ambiguous"
        );
    }

    #[test]
    fn a_move_hides_antecedents_only_within_its_own_mode() {
        let mode = |option: usize, rest: &str| format!("/modes/options/{option}{rest}");
        let moved = mode(0, "/effects/0/steps/0");
        // CR 700.2: a later instruction of the same mode, or of the ability
        // after the modal choice, follows the move; another mode does not.
        assert!(in_scope(&moved, &mode(0, "/effects/1/steps/0/what")));
        assert!(!in_scope(&moved, &mode(1, "/effects/0/steps/0/what")));
        assert!(in_scope(
            "/effects/0/steps/0",
            &mode(1, "/effects/0/steps/0/what")
        ));
    }

    #[test]
    fn a_later_sentence_of_a_mode_names_what_its_earlier_sentence_moved() {
        // Seize Opportunity's first mode (archived AST, R7 cut).
        let exile = json!({"steps":[{"effect":"exile","what":{"ref":"library-cards",
            "position":"top","count":{"amount":"fixed","value":2},
            "of":{"zone":"library","owner":"your"}}}]});
        let play = json!({"steps":[{"effect":"grant-play-permission",
            "permission":{"who":{"player":"you"},"action":"play",
                "what":{"ref":"that","filter":{"cls":"card"},"plural":true}},
            "duration":{"duration":"end-of-your-next-turn"}}]});
        let pump = json!({"steps":[{"effect":"pump","what":{"ref":"target",
            "filter":{"types":["creature"]},"count":{"amount":"fixed","value":2},
            "upTo":true,"selectionId":"line:2:4"},
            "power":{"sign":1,"amount":{"amount":"fixed","value":2}},
            "toughness":{"sign":1,"amount":{"amount":"fixed","value":1}},
            "duration":{"duration":"end-of-turn"}}]});
        let modal = |count: u32, options: Value| {
            json!({"kind":"spell","effects":[{"steps":[{"effect":"modal",
                "count":{"exactly":count},"options":options}]}]})
        };
        let mode = "/effects/0/steps/0/options/0";
        // CR 400.7j, 608.2c: "those cards" are the exile's own objects.
        let refs = test_refs(
            modal(
                1,
                json!([{"effects":[exile.clone(), play.clone()]},{"effects":[pump.clone()]}]),
            ),
            false,
        )
        .unwrap();
        assert!(refs.contains(&json!({
            "path": format!("{mode}/effects/1/steps/0/permission/what"),
            "ref": {"ref":"step-result","step":format!("{mode}/effects/0/steps/0"),"role":"objects"}
        })), "{refs:#?}");
        // CR 700.2, 700.2d: chosen together ("choose two"), a mode with no
        // producer still reads no other mode's objects. This is our
        // admission rule, not a rule of the game.
        assert_eq!(
            test_refs(
                modal(
                    2,
                    json!([{"effects":[exile]},{"effects":[play]},{"effects":[pump]}])
                ),
                false
            )
            .unwrap_err()
            .0,
            "ref:unbound"
        );
    }

    #[test]
    fn that_many_counts_the_previous_single_player_move() {
        let discard = json!({"effect":"discard","who":{"player":"you"},
            "what":{"ref":"all","filter":{"cls":"card","zone":{"zone":"hand","owner":"your"}}}});
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}});
        let account = |steps: Vec<Value>| {
            test_refs(json!({"kind":"spell","effects":[{"steps":steps}]}), false)
        };
        let refs = account(vec![discard.clone(), draw.clone()]).unwrap();
        assert!(refs.contains(&json!({
            "path": "/effects/0/steps/1/amount",
            "ref": {"ref":"step-result","step":"/effects/0/steps/0","role":"quantity"}
        })));
        let mut defending = discard.clone();
        defending["who"] = json!({"player":"defending-player"});
        defending["what"]["filter"]["zone"]["owner"] = json!("their");
        assert_eq!(
            test_refs(
                json!({"kind":"triggered",
                    "trigger":{"trigger":"becomes-blocked","what":{"ref":"this","noun":"creature"}},
                    "effects":[{"steps":[defending, draw]}]
                }),
                true
            )
            .unwrap_err()
            .0,
            "amount:quantity:unproved"
        );
        let mut each = discard;
        each["who"] = json!({"player":"each-player"});
        assert_eq!(
            account(vec![each, draw.clone()]).unwrap_err().0,
            "amount:quantity:per-member"
        );
        let gain = json!({"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}});
        assert_eq!(
            account(vec![gain, draw.clone()]).unwrap_err().0,
            "amount:quantity:unsupported-producer"
        );
        assert_eq!(
            account(vec![draw]).unwrap_err().0,
            "amount:quantity:unproved"
        );
    }

    #[test]
    fn that_many_needs_a_producer_in_its_own_sequence() {
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}});
        let discard = json!({"effect":"discard","who":{"player":"you"},
            "what":{"ref":"all","filter":{"cls":"card","zone":{"zone":"hand","owner":"your"}}}});
        // CR 700.2: a discard in another modal branch cannot supply this draw.
        assert_eq!(
            test_refs(
                json!({"kind":"spell","effects":[{"steps":[{
                    "effect":"modal","count":{"exactly":1},"options":[
                        {"effects":[{"steps":[discard]}]},
                        {"effects":[{"steps":[draw]}]}
                    ]
                }]}]}),
                false
            )
            .unwrap_err()
            .0,
            "amount:quantity:unproved"
        );
        // The first instruction names the event. The lowerer checks whether
        // this entry event supplies a quantity.
        assert!(
            test_refs(
                json!({"kind":"triggered",
                    "trigger":{"trigger":"enters","what":{"ref":"this","noun":"creature"}},
                    "effects":[{"steps":[draw]}]
                }),
                true
            )
            .unwrap()
            .contains(&json!({
                "path": "/effects/0/steps/0/amount",
                "ref": {"ref":"step-result","step":"/trigger","role":"quantity"}
            }))
        );
        // The event cannot fill in for a preceding instruction with no
        // checked quantity read.
        assert_eq!(
            test_refs(json!({"kind":"triggered",
                "trigger":{"trigger":"gains-life","who":{"player":"you"}},
                "effects":[{"steps":[{
                    "effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}
                }, draw]}]
            }), true).unwrap_err().0,
            "amount:quantity:unsupported-producer"
        );
    }

    #[test]
    fn that_many_keeps_the_event_antecedent_after_a_reader() {
        // Two life gained, four counters placed if a replacement doubles
        // them. The draw still reads two from the trigger (CR 614.1).
        let refs = test_refs(
            json!({
                "kind":"triggered","trigger":{"trigger":"gains-life","who":{"player":"you"}},
                "effects":[{"steps":[{
                    "effect":"put-counters","on":{"ref":"self"},"counter":{"type":"+1/+1"},
                    "count":{"amount":"that-much"}
                }]},{"steps":[{
                    "effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}
                }]}]
            }),
            true,
        )
        .unwrap();
        for path in ["/effects/0/steps/0/count", "/effects/1/steps/0/amount"] {
            assert!(
                refs.contains(&json!({
                    "path":path,"ref":{"ref":"step-result","step":"/trigger","role":"quantity"}
                })),
                "{refs:?}"
            );
        }
    }

    #[test]
    fn instruction_paths_and_permanent_types_read_without_patterns() {
        assert_eq!(
            step_of("/effects/1/steps/2/steps/0/what"),
            Some("/effects/1/steps/2/steps/0")
        );
        assert_eq!(step_of("/effects/10/steps/3"), Some("/effects/10/steps/3"));
        assert_eq!(step_of("/effects/1/steps/2x"), Some("/effects/1/steps/2"));
        assert_eq!(step_of("/effects/1/condition"), None);
        assert_eq!(step_of("/effects/x/steps/0"), None);
        assert_eq!(step_of("/trigger/what"), None);
        assert!(after("/effects/0/steps/1", "/effects/1/steps/0/what"));
        assert!(after("/effects/0/steps/1", "/effects/0/steps/2/what"));
        assert!(after("/effects/0/steps/1", "/effects/0/steps/1/what"));
        assert!(!after("/effects/0/steps/1", "/effects/0/steps/0/what"));
        assert!(!after("/effects/1/steps/0", "/effects/0/steps/0"));
        assert!(!after("/effects/0/steps/0", "/trigger/what"));
        assert!(permanent("Artifact Creature — Golem"));
        assert!(permanent("Legendary Enchantment Creature — God"));
        assert!(permanent("Battle — Siege"));
        assert!(!permanent("Kindred Instant — Elf"));
        assert!(!permanent("Sorcery"));
        assert!(!permanent("Instant — Adventure"));
        assert!(!permanent("Legendary Sorcery"));
    }

    #[test]
    fn departure_trigger_scope_does_not_hide_nested_movement() {
        let ability = |steps: Vec<Value>| {
            ast::Ability::deserialize(json!({"kind":"triggered",
                "trigger":{"trigger":"dies","what":{"ref":"this","noun":"creature"}},
                "effects":[{"steps":steps}]
            }))
            .unwrap()
        };
        let plain = ability(vec![]);
        let paths = AbilityPaths::new(&plain);
        assert!(
            paths
                .trigger("/trigger")
                .is_some_and(object_evidence::departure)
        );
        assert!(!object_evidence::moves_source(&paths, true));

        let delayed = json!({"effect":"create-delayed-trigger",
            "trigger":{"trigger":"dies","what":{"ref":"self"}},
            "effects":[], "occurrence":"next","targets":"delayed-ability"});
        let exile = json!({"effect":"exile","what":{"ref":"self"}});
        let grouped = json!({"effect":"optional-group","who":{"player":"you"},"steps":[exile]});
        for step in [delayed, grouped] {
            let nested = ability(vec![step]);
            assert!(object_evidence::moves_source(
                &AbilityPaths::new(&nested),
                true
            ));
        }
    }

    #[test]
    fn contextual_sacrifice_needs_one_accounted_selection() {
        let cost = json!({"cost":"sacrifice","what":{"ref":"filter",
            "filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}});
        let source = json!({"ref":"related","number":"singular","filter":{"types":["creature"]},
            "relation":{"relation":"event-result","event":"sacrifice","scope":"contextual"}});
        let ability = |costs: Vec<Value>, source: Value| {
            json!({"kind":"activated", "costs":costs, "effects":[{"steps":[{"effect":"damage",
                "source":source, "to":{"to":"any-target","selectionId":"victim"},
                "amount":{"amount":"fixed","value":1}}]}]})
        };
        let refs = test_refs(ability(vec![cost.clone()], source.clone()), true).unwrap();
        assert!(refs.contains(&json!({"path":"/effects/0/steps/0/source",
            "ref":{"ref":"step-result","step":"/costs/0/what","role":"selection"}})));
        let mut historical = source.clone();
        historical["relation"]["period"] = json!("this-turn");
        assert_eq!(
            test_refs(ability(vec![cost.clone()], historical), true)
                .unwrap_err()
                .0,
            "ref:related"
        );
        assert_eq!(
            test_refs(ability(vec![cost.clone(), cost], source), true)
                .unwrap_err()
                .0,
            "related:sacrificed"
        );
    }

    #[test]
    fn another_non_target_requires_the_first_instruction_and_excludes_the_source() {
        let tap_all = json!({"effect":"tap","what":{"ref":"all","filter":{"other":true}}});
        let activated = |steps| json!({"kind":"activated","costs":[],"effects":[{"steps":steps}]});
        let refs = test_refs(activated(vec![tap_all.clone()]), true).unwrap();
        assert!(
            refs.contains(&json!({"path":"/effects/0/steps/0/what/filter/other",
            "ref":{"ref":"source"}}))
        );
        let draw = json!({"effect":"draw","who":{"player":"you"},
            "amount":{"amount":"fixed","value":1}});
        assert_eq!(
            test_refs(activated(vec![draw, tap_all]), true)
                .unwrap_err()
                .0,
            "other:later-instruction"
        );
        let other_target = json!({"effect":"tap","what":{"ref":"any-target","other":true,
            "selectionId":"victim"}});
        assert_eq!(
            test_refs(activated(vec![other_target]), true)
                .unwrap_err()
                .0,
            "other:target"
        );
    }

    /// CR 115.3, 201.5, 608.2c: a fresh later target can name the ability's
    /// source as its exclusion only if the account finds no competing object.
    #[test]
    fn a_fresh_later_target_requires_a_single_source_antecedent() {
        let one = json!({"amount":"fixed","value":1});
        let target = json!({"ref":"target","filter":{"cls":"permanent","other":true},
            "count":one,"selectionId":"permanent"});
        let tap = json!({"effect":"tap","what":target});
        let gain = json!({"effect":"gain-life","who":{"player":"you"},"amount":one});
        let ability = |first: &Value, second: &Value| {
            json!({
                "kind":"activated","costs":[],
                "effects":[{"steps":[first]},{"steps":[second]}]
            })
        };
        assert!(
            test_refs(ability(&gain, &tap), true)
                .unwrap()
                .contains(&json!({
                    "path":"/effects/1/steps/0/what/filter/other","ref":{"ref":"source"}
                }))
        );

        let discard = json!({"effect":"discard","who":{"player":"you"},"what":"hand"});
        let draw = json!({"effect":"draw","who":{"player":"you"},"amount":one});
        for (prior, why) in [(discard, "earlier move"), (draw, "produced object")] {
            assert_eq!(
                test_refs(ability(&prior, &tap), true).unwrap_err().0,
                "other:later-instruction",
                "{why}"
            );
        }

        let count = json!({"effect":"put-counters","on":target,"counter":{"type":"+1/+1"},
            "count":{"amount":"counter-count","counter":{"type":"+1/+1"},
                "on":{"ref":"filter","filter":{"types":["creature"]},"count":one}}});
        assert_eq!(
            test_refs(ability(&gain, &count), true).unwrap_err().0,
            "other:context",
            "a deferred counter-count references a competing object with unproved order"
        );

        let fight = json!({"effect":"fight","a":target,
            "b":{"ref":"filter","filter":{"types":["creature"]},"count":one}});
        assert_eq!(
            test_refs(ability(&gain, &fight), true).unwrap_err().0,
            "other:later-instruction",
            "the other printed operand can own the exclusion"
        );
    }

    /// CR 603.2, 608.2c: "that creature" after "attacks you or a
    /// planeswalker you control" names the attacker, not the attacked
    /// planeswalker; a second object the condition describes as a creature
    /// would leave it ambiguous.
    #[test]
    fn that_noun_skips_a_trigger_object_whose_description_lacks_its_types() {
        let decree = |attacked: &[&str]| {
            json!({"kind":"triggered",
                "trigger":{"trigger":"attacks",
                    "what":{"ref":"filter","filter":{"types":["creature"]},
                        "count":{"amount":"fixed","value":1}},
                    "whom":[{"player":"you"},{"ref":"filter",
                        "filter":{"types":attacked,"control":"you"},
                        "count":{"amount":"fixed","value":1}}]},
                "effects":[{"steps":[{"effect":"lose-life",
                    "who":{"player":"controller","of":{"ref":"that",
                        "filter":{"types":["creature"]}}},
                    "amount":{"amount":"fixed","value":1}}]}]})
        };
        let refs = test_refs(decree(&["planeswalker"]), true).unwrap();
        assert!(
            refs.iter()
                .any(|entry| entry["path"] == "/effects/0/steps/0/who/of"
                    && entry["ref"]["ref"] == "event-object"),
            "{refs:?}"
        );
        assert_eq!(
            test_refs(decree(&["creature"]), true).unwrap_err().0,
            "ref:ambiguous"
        );
    }

    /// CR 201.5, 604.2: what a static ability's condition checks is no
    /// antecedent for "other"; an object its effect names still is.
    /// CR 611.3a, 613.1: Opalescence's "its mana value" names each member
    /// of the static's described set as the change applies to it. A
    /// mention in the static's condition, in the set's own filter or in a
    /// granted ability names no member.
    #[test]
    fn a_static_change_names_each_member_of_its_set() {
        let mana_value = json!({"amount":"attribute","of":{"ref":"it"},"attribute":"mana-value"});
        let opalescence = json!({"kind":"static","effect":{"static":"modify",
            "what":{"ref":"each","filter":{"other":true,"nonSubtypes":["Aura"],"types":["enchantment"]}},
            "modifiers":[{"modifier":"types","change":{"cardTypes":{"operation":"add","types":["creature"]}}},
                {"modifier":"base-pt","power":mana_value,"toughness":mana_value,
                "valueScope":"each-affected-object"}]}});
        let refs = test_refs(opalescence.clone(), true).unwrap();
        for stat in ["power", "toughness"] {
            let row = json!({"path":format!("/effect/modifiers/1/{stat}/of"),
                "ref":{"ref":"bound-var","id":"/effect/what"}});
            assert!(refs.contains(&row), "{refs:?}");
        }
        // The static's condition reads no member.
        let mut condition = opalescence.clone();
        condition["effect"]["condition"] = json!({"condition":"is-filter",
            "what":{"ref":"it"},"filter":{"subtypes":["Wall"]}});
        // Nor does the set's own filter, where the set is not yet named.
        let mut filter = opalescence.clone();
        filter["effect"]["what"]["filter"]["characteristicRelations"] = json!([{
            "relation":"shared-value","characteristic":"color",
            "with":{"operand":"object","what":{"ref":"it"}}}]);
        for (ability, code) in [(condition, "ref:evaluated"), (filter, "ref:unbound")] {
            let refs = test_refs(ability, true);
            assert!(
                refs.as_ref().is_err_and(|e| e.0 == code),
                "{code}: {refs:?}"
            );
        }
        // Nor does a granted ability, which keeps its own account.
        let mut granted = opalescence;
        granted["effect"]["modifiers"][1] = json!({"modifier":"abilities","abilities":[{
            "gained":"quoted","ability":{"kind":"activated",
            "costs":[{"cost":"mana","symbols":["7"]}],
            "effects":[{"steps":[{"effect":"sacrifice","who":{"player":"you"},"what":{"ref":"it"}}]}]}}]});
        let refs = test_refs(granted, true);
        assert!(
            refs.as_ref().map_or(true, |refs| !refs
                .iter()
                .any(|row| row["ref"]["ref"] == "bound-var")),
            "{refs:?}"
        );
    }

    #[test]
    fn other_skips_a_static_conditions_object() {
        let commander = json!({"ref":"commander","owner":{"player":"you"},
            "count":{"amount":"fixed","value":1}});
        let pump = |what: Value| {
            json!({"static":"modify","what":what,
            "modifiers":[{"modifier":"pt",
                "power":{"sign":1,"amount":{"amount":"fixed","value":2}},
                "toughness":{"sign":1,"amount":{"amount":"fixed","value":2}}}]})
        };
        let others = pump(json!({"ref":"each","filter":{"other":true,
            "types":["creature"],"control":"you"}}));
        let lieutenant = |effect: Value| {
            json!({"kind":"static","effect":{
            "static":"conditional",
            "condition":{"condition":"control","who":{"player":"you"},"what":commander},
            "effect":effect}})
        };
        let refs = test_refs(lieutenant(others.clone()), true).unwrap();
        assert!(
            refs.contains(&json!({"path":"/effect/effect/what/filter/other",
            "ref":{"ref":"source"}})),
            "{refs:?}"
        );
        let named = json!({"static":"group","effects":[pump(commander.clone()), others]});
        assert_eq!(
            test_refs(lieutenant(named), true).unwrap_err().0,
            "other:context"
        );
    }

    #[test]
    fn a_zone_owner_needs_one_shared_player_selection() {
        let ability = first_ability(ELDRITCH_PACT);
        let refs = test_refs(ability.clone(), false).unwrap();
        for path in [
            "/effects/0/steps/0/who",
            "/effects/0/steps/1/who",
            "/effects/0/bindings/0/value/of/zone/owner",
        ] {
            assert!(refs.contains(&json!({"path":path,"ref":{"ref":"target","slot":0}})));
        }
        let mut different = ability.clone();
        different["effects"][0]["steps"][1]["who"]["selectionId"] = json!("another-selection");
        let mut counted = ability;
        counted["effects"][0]["steps"][0]["who"]["count"] = json!({"amount":"fixed","value":2});
        for unproved in [different, counted] {
            assert_eq!(test_refs(unproved, false).unwrap_err().0, "ref:ambiguous");
        }
    }

    macro_rules! frozen {
        ($id:literal) => {
            include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
        };
    }

    /// The account composition took, and the card's compile result.
    fn whole(raw: &str) -> (crate::CompileResult, Option<Value>) {
        let (result, trace) = crate::reference_trace::traced_record(|| {
            crate::compile_frozen_witness(crate::tests::CURRENT, raw)
        });
        (result, trace.proved_account)
    }

    /// One frozen card per reference family the account proves: compiles and
    /// proves its exact block refs, steps, and span certificates.
    #[test]
    fn whole_cards_prove_the_pinned_account() {
        let families: [(&str, &str, usize, u64, usize, usize, usize, Value); 11] = [
            // CR 301.5a, 303.4a: attached-to (Pacifism)
            (
                "attached-to",
                frozen!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330"),
                1,
                41,
                1,
                0,
                1,
                json!({"path":"/effect/what","ref":{"ref":"attached-to"}}),
            ),
            // CR 107.3a: announced-x (Black Sun's Zenith)
            (
                "announced-x",
                frozen!("038c0165-32b6-4e81-8180-604b49905207"),
                0,
                74,
                2,
                2,
                5,
                json!({"path":"/effects/0/steps/0/count","ref":{"ref":"announced-x"}}),
            ),
            // CR 107.3c, 602.2b: bound-var (Chain Reaction)
            (
                "bound-var",
                frozen!("086b2564-9114-4ba2-94fd-b490f98f38a7"),
                0,
                89,
                1,
                1,
                3,
                json!({"path":"/effects/0/steps/0/amount","ref":{"id":"/effects/0/bindings/0","ref":"bound-var"}}),
            ),
            // CR 603.2, 603.6a: enters event-object (Warstorm Surge)
            (
                "enters",
                frozen!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583"),
                0,
                89,
                2,
                1,
                5,
                json!({"path":"/effects/0/steps/0/source","ref":{"ref":"event-object","role":"enters"}}),
            ),
            // attacks event-object (Goblin Piledriver)
            (
                "attacks",
                frozen!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9"),
                1,
                96,
                2,
                1,
                3,
                json!({"path":"/effects/0/steps/0/what","ref":{"ref":"event-object","role":"attacks"}}),
            ),
            // dies event-object (Stalking Vengeance)
            (
                "dies",
                frozen!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"),
                1,
                112,
                2,
                1,
                6,
                json!({"path":"/effects/0/steps/0/source","ref":{"ref":"event-object","role":"dies"}}),
            ),
            // CR 509.1h: becomes-blocked combat-counterpart (Gloom Sower)
            (
                "becomes-blocked",
                frozen!("e5cc1492-c9cc-48f0-8c11-02ead883675c"),
                0,
                114,
                2,
                2,
                5,
                json!({"path":"/effects/0/steps/0/who/of","ref":{"ref":"event-object","role":"combat-counterpart"}}),
            ),
            // CR 608.2c: step-result remainder (Impulse)
            (
                "remainder",
                frozen!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01"),
                0,
                131,
                2,
                4,
                9,
                json!({"path":"/effects/1/steps/0/steps/1/what","ref":{"ref":"step-result","role":"remainder","step":"/effects/1/steps/0/steps/1"}}),
            ),
            // CR 608.2c: step-result objects + owner derivation (Flicker)
            (
                "objects",
                frozen!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f"),
                0,
                93,
                1,
                2,
                4,
                json!({"path":"/effects/0/steps/1/what","ref":{"ref":"step-result","role":"objects","step":"/effects/0/steps/0"}}),
            ),
            // CR 607.2a: linked-result choice (Sol Grail)
            (
                "linked",
                frozen!("0396ef40-3774-4684-9971-160aaccf6ac6"),
                1,
                38,
                2,
                1,
                4,
                json!({"path":"/effects/0/steps/0/mana/choice","ref":{"block":0,"ref":"linked-result","role":"choice","step":"/effect/effects/0/steps/0"}}),
            ),
            // CR 108.3: derived owner (Selenia, Dark Angel)
            (
                "owner",
                frozen!("3db1ac09-e35a-4f50-97c4-f65dbc28daef"),
                1,
                41,
                2,
                1,
                3,
                json!({"derived":{"of":{"ref":"source"},"relation":"owner"},"path":"/effects/0/steps/0/to"}),
            ),
        ];
        for (family, raw, bi, bytes, segs, steps, refs_len, key_ref) in families {
            let (result, account) = whole(raw);
            assert!(
                matches!(result, crate::CompileResult::Lowered { .. }),
                "{family}: {result:?}"
            );
            let block = &account.unwrap()["faces"][0]["blocks"][bi];
            assert_block(block, bytes, segs, steps, refs_len, &[key_ref], family);
        }
    }

    /// CR 608.2h: a read of the creature a sacrifice took ("draw cards
    /// equal to that creature's power") is proved; an instruction acting on
    /// it ("destroy that creature") would need the object it became, so the
    /// same mention rejects at `ref:moved`.
    #[test]
    fn a_moved_object_is_read_but_not_acted_on() {
        const TWISTED_JUSTICE: &str = include_str!(
            "../../../../tests/fixtures/cards/89c5dec1-cefe-4ce3-a9df-b5cb9fa73b35.json"
        );
        let read = first_ability(TWISTED_JUSTICE);
        assert!(test_refs(read.clone(), false).is_ok());
        let mut acted = read;
        let that = acted["effects"][1]["steps"][0]["amount"]["of"].clone();
        acted["effects"][1]["steps"][0] = json!({"effect": "destroy", "what": that});
        let Err(Decline(reason)) = test_refs(acted, false) else {
            panic!("an action on a moved object is proved");
        };
        assert_eq!(reason, "ref:moved");
    }

    fn ability(raw: &str, index: usize) -> Value {
        let row: Value = serde_json::from_str(raw).unwrap();
        row["faces"][0]["result"]["abilities"][index].clone()
    }

    const RUNDVELT_HORDEMASTER: &str =
        include_str!("../../../../tests/fixtures/cards/1e080c7d-102c-4d28-bcb9-62b36d400d13.json");
    const GRAVE_PERIL: &str =
        include_str!("../../../../tests/fixtures/cards/f5a74cee-6b17-4ed4-bc05-94fac53f87d7.json");

    /// CR 400.2, 400.7j, 608.2h: a card an instruction put into a hidden
    /// zone has no object a later part of the effect can find. Rundvelt
    /// Hordemaster's "exile the top card of your library. If it's a Goblin
    /// creature card, …" with the exile replaced by a move to its owner's
    /// hand or the bottom of their library keeps `ref:moved`.
    #[test]
    fn a_read_of_a_card_moved_to_a_hidden_zone_stays_unproved() {
        let printed = ability(RUNDVELT_HORDEMASTER, 1);
        for to in [
            json!({"zone": "hand", "owner": "its-owner"}),
            json!({"zone": "library", "owner": "its-owner", "position": "bottom"}),
        ] {
            let mut hidden = printed.clone();
            let what = hidden["effects"][0]["steps"][0]["what"].clone();
            hidden["effects"][0]["steps"][0] =
                json!({"effect": "move-zone", "what": what, "to": to});
            let Err(Decline(reason)) = test_refs(hidden, true) else {
                panic!("a read of a card moved to {to} is proved");
            };
            assert_eq!(reason, "ref:moved", "{to}");
        }
    }

    /// CR 400.7: a sacrifice by each opponent may take any creature, the
    /// trigger's entering creature included, so an action on that creature
    /// after it keeps `ref:moved`. Grave Peril's "sacrifice this enchantment.
    /// If you do, destroy that creature" with the sacrifice replaced by
    /// "each opponent sacrifices a creature" (and no "If you do").
    #[test]
    fn an_action_after_a_group_sacrifice_stays_unproved() {
        let mut group = first_ability(GRAVE_PERIL);
        group["effects"][0]["steps"][0] = json!({
            "effect": "sacrifice",
            "who": {"player": "each-opponent"},
            "what": {"ref": "filter", "filter": {"types": ["creature"]},
                     "count": {"amount": "fixed", "value": 1}},
            "chosenBy": {"player": "each-opponent"},
        });
        let then = group["effects"][1].as_object_mut().unwrap();
        then.remove("condition");
        then.remove("conditionKind");
        let Err(Decline(reason)) = test_refs(group, true) else {
            panic!("an action after a group sacrifice is proved");
        };
        assert_eq!(reason, "ref:moved");
    }

    /// Negative neighbours: a pronoun after its object moved, an indirect
    /// target pronoun and an X no ability announces each reject the whole
    /// card, located at `account`. The witness crate's player
    /// antecedents pin an ambiguous "that player" (Treacherous Terrain).
    #[test]
    fn whole_cards_with_unproved_references_reject_at_the_account() {
        let neighbours = [
            (
                "account:printed:recipient:/effects/0/steps/1",
                frozen!("860e744d-899c-43c7-84bb-d52c69d2f45a"),
            ), // Oblation
            (
                "account:binding:x-unannounced",
                frozen!("48e3f6dd-68ab-420a-ad4d-fe7ee39486d3"),
            ), // Arcbound Javelineer
        ];
        for (reason, raw) in neighbours {
            let (result, _) = whole(raw);
            assert!(
                matches!(&result, crate::CompileResult::Unsupported { path, reason: r }
                    if path == "account" && r == reason),
                "{reason}: {result:?}"
            );
        }
    }

    /// CR 201.5, 608.2c: "other" in a permanent's ability excludes the
    /// source only when the block mentions no other object before it. The
    /// walk reads an instruction's duration after its objects, whose printed
    /// order against them is unproved: a duration that names the source
    /// leaves "other" the source; one that names another object declines.
    #[test]
    fn other_declines_ahead_of_a_deferred_reference() {
        let row: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/cards/6ffbcaba-5437-4fb6-a2d6-e94b1e6dc1d2.json"
        ))
        .unwrap(); // Kavu Mauler
        let with_duration = |what: Value| {
            let mut ability = row["faces"][0]["result"]["abilities"][1].clone();
            let step = &mut ability["effects"][0]["steps"][0];
            step["what"] = json!({"ref": "each", "filter": {
                "other": true, "types": ["creature"], "control": "you"}});
            step.as_object_mut().unwrap().remove("forEach");
            step["duration"] = json!({"duration": "as-long-as", "condition": {
                "condition": "remains", "what": what,
                "zone": {"zone": "battlefield"}}});
            test_refs(ability, true)
        };
        let source = with_duration(json!({"ref": "this", "noun": "creature"})).unwrap();
        assert!(source.contains(&json!({
            "path": "/effects/0/steps/0/what/filter/other",
            "ref": {"ref": "source"},
        })));
        assert_eq!(
            with_duration(json!({"ref": "it"})).unwrap_err().0,
            "other:context"
        );
    }

    /// CR 113.10: the granted-ability guard in [`refs`] refuses a block
    /// entry only inside a quoted ability a static grants. A keyword
    /// grant's operand (Earnest Fellowship's "protection from its own
    /// colors") and a cost change's `abilities` scope (Strong Back's equip
    /// cost) stay in the block's own scope.
    #[test]
    fn the_granted_ability_guard_reads_only_quoted_bodies() {
        for quoted in [
            "/effect/modifiers/0/abilities/0/ability",
            "/effect/modifiers/0/abilities/1/ability/effect/what",
            "/effect/abilities/0/ability/trigger/what",
        ] {
            assert!(in_quoted(quoted), "{quoted}");
        }
        for outer in [
            "/effect/modifiers/0/abilities/0/keyword/from/0/what",
            "/effect/scope/abilities/filter/targets",
            "/effect/modifiers/0/forEach/attachedTo",
            "/effect/abilities/0/abilityless",
        ] {
            assert!(!in_quoted(outer), "{outer}");
        }
    }
}
