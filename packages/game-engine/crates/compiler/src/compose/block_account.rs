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
//! only in a permanent's ability (CR 110.4), including repeated recipient
//! sets with no competing antecedent (CR 113.7, 608.2c); in a cost, only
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
//! "Spend this mana only …", "If that mana is spent …", an added mana's
//! "Until end of turn, you don't lose this mana …", "It can't be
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
    ResolvedRefSourceSuccessor, ResolvedRefSpellTarget, ResolvedRefStepResult, ResolvedRefTarget,
    SpanCertificate, SpanFields, SpanSegment, SpanSegmentFields, SpanSegmentTrivia, StepResultRole,
    entry_path,
};
use crate::rules::{each_other_player, listed_player_group};

mod copy_retarget;
mod discourse;
mod groups;
use groups::{SpellMention, spell_mentions};
mod object_evidence;
use discourse::{Anaphor, Candidate, Named, PlayerAnaphor, PlayerRow, Pronoun};

/// The account Rust proves for `card` with each face's typed abilities,
/// decoded and split once (each face's lines become its split lines), or
/// the located shape it declines, which rejects the card.
pub(super) fn account(
    card: &mut CardSource,
) -> Result<(resolution::Resolution, Vec<SplitBlocks>), Failure> {
    let mut faces = Vec::with_capacity(card.faces.len());
    let mut abilities = Vec::with_capacity(card.faces.len());
    for (index, (source, face)) in card.faces.iter_mut().enumerate() {
        super::probe::at_face(index);
        let split = super::anchor_words::split(face)?;
        let blocks = match face_account(source, face, split.typed)? {
            Ok((blocks, typed)) => {
                abilities.push((typed, split.anchors));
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

/// A face's typed blocks and what an anchor-word split made of each.
pub(super) type SplitBlocks = (Vec<ast::Ability>, Vec<Option<super::anchor_words::Anchor>>);

/// CR 106.4, 106.6: mana kept until end of turn is unrestricted; a spend
/// restriction or rider on it is refused before any sentence or operand
/// is read.
fn kept_unit_rule(abilities: &[ast::Ability]) -> Result<(), Failure> {
    let mut restricted = false;
    for ability in abilities {
        ability.visit_steps(|_, step| {
            restricted |= matches!(step, ast::Effect::AddMana(add)
                if add.kept_until.is_some()
                    && (add.restriction.is_some() || add.riders.is_some()));
        });
    }
    if restricted {
        return Err(unsupported(
            "compose.block",
            "mana:kept-until:spend-restriction",
        ));
    }
    Ok(())
}

fn face_account(
    source: &SourceFace,
    face: &ParseResult,
    typed: Option<Vec<ast::Ability>>,
) -> Result<Proof<FaceAccount>, Failure> {
    if !face.ok || face.lines.iter().any(|line| !line.ok) {
        return Ok(Err(no("face:unparsed")));
    }
    let Some(mut typed) = typed else {
        return Ok(Err(no("face:abilities")));
    };
    copy_retarget::join_copy_retargets(&mut typed);
    kept_unit_rule(&typed)?;
    if typed.len() != face.lines.len() {
        return Ok(Err(no("face:line-count")));
    }
    let permanent = permanent(&source.type_line);
    let entry_choices = entry_choices(&typed);
    let cost_object = cost_object(&typed);
    // CR 107.3a: X is announced for the mana cost, a required "pay X
    // life" or a required "X [objects]" term.
    let x_cost = source.mana_cost.contains("{X}")
        || typed.iter().any(|ability| {
            matches!(ability, ast::Ability::AdditionalCost(cost)
            if cost.optional.is_none() && cost.costs.iter().any(|cost| {
                crate::rules::pays_x_life(cost) || super::costs::counts_x(cost)
            }))
        });
    let linked_reads: Vec<_> = (0..typed.len())
        .map(|block| linked_exile::read_operands(&typed, block))
        .collect();
    let mut blocks = Vec::with_capacity(typed.len());
    let typed_blocks = &typed;
    for (block, (typed, line)) in typed.iter().zip(&face.lines).enumerate() {
        super::probe::at_block(block);
        // CR 603.2c, 508.1m: this filter qualifies the declaration. It
        // introduces no individual attacker into the body's discourse.
        if let ast::Ability::Triggered(ability) = typed
            && matches!(ability.trigger.as_ref(), ast::Trigger::Attacks(attack) if attack.grouping.is_some())
        {
            super::events::typed_fields(&ability.trigger)?;
        }
        // CR 106.6: a mana ability's spending rider in one of the exact
        // forms the mana-rider lowerer reads whole ("that spell can't be
        // countered") is read without its references; its steps stay in
        // the block's step map.
        // CR 508.1h, 509.1d: so is a declaration cost its lowerer
        // reads whole.
        let omit = crate::resolution::closed_subtree(typed);
        let mut paths = AbilityPaths::new(typed);
        let attached_attack = attached_player::whole_operands(typed);
        let mut whole = attached_attack.clone();
        whole.extend(omit.map(str::to_owned));
        whole.extend(crate::rules::cast_keyword_operands(typed));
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
        let earlier = spell_mentions(typed_blocks, block);
        let mut refs = match refs(
            &paths,
            &tree,
            &line.node_starts,
            permanent,
            aura(&source.type_line),
            x_cost,
            true,
            &linked,
            &earlier,
            cost_object.as_ref(),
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

/// The one object a spell's additional cost records and the event that
/// acted on it.
type CostObject = (Choice, ast::ObjectRelationEventResultEvent);

/// CR 601.2b, 601.2h, 118.8: the one object a spell's additional cost
/// records, when the face's additional costs are exactly one mandatory term
/// and it acts on one selected object. Any other term, or more than one,
/// records no single object "the sacrificed creature" or "the revealed
/// card" can name.
fn cost_object(abilities: &[ast::Ability]) -> Option<CostObject> {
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
    let event = match cost {
        ast::Cost::Sacrifice(_) | ast::Cost::Reveal(_) => {
            object_evidence::selected_event(Some(cost), None)?
        }
        _ => return None,
    };
    if terms.next().is_some() || optional {
        return None;
    }
    let step = format!("/costs/{index}/what");
    let category = "cost".into();
    Some((
        Choice {
            block,
            step,
            category,
        },
        event,
    ))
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

/// CR 303.4, 205.3h: the face is an Aura.
fn aura(type_line: &str) -> bool {
    type_line
        .split('—')
        .nth(1)
        .is_some_and(|subtypes| subtypes.split_whitespace().any(|word| word == "Aura"))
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

/// "Round up/down each time.": sentence `i` has a half amount and every
/// half amount in it rounds that way.
fn rounds_each_time(ability: &ast::Ability, i: usize, sentence: &str) -> bool {
    let round = match sentence {
        "Round up each time." => "up",
        "Round down each time." => "down",
        _ => return false,
    };
    let within = format!("/effects/{i}/");
    let mut halves = BTreeSet::new();
    let mut rounds = BTreeMap::new();
    ability.visit_scalars(|path, value, place| {
        let Some((parent, key)) = path.rsplit_once('/') else {
            return;
        };
        if !matches!(place, ast::ScalarPlace::Member) || !path.starts_with(&within) {
            return;
        }
        match key {
            "amount" if value == "half" => {
                halves.insert(parent.to_owned());
            }
            "round" => {
                rounds.insert(parent.to_owned(), value);
            }
            _ => {}
        }
    });
    !halves.is_empty() && halves.iter().all(|half| rounds.get(half) == Some(&round))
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

/// CR 707.10c: a trailing retarget sentence continues the copy, even
/// when that instruction ends the body of a delayed trigger.
fn optional_retarget(mut sentence: &ast::Sentence) -> bool {
    while let [ast::Effect::CreateDelayedTrigger(delayed)] = sentence.steps.as_slice() {
        let Some(last) = delayed.effects.last() else {
            return false;
        };
        sentence = last;
    }
    one_step(sentence, |step| {
        matches!(step, ast::Effect::CopyStackObject(copy)
        if copy.retarget.as_ref().is_some_and(|choice| {
            choice.optional.is_some() && matches!(choice.who.as_ref(), ast::PlayerRef::You(_))
        }))
    })
    .is_some()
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
            if !admitted_effect(effect)
                && !hand_choice(tree, path, effect)
                && !kept_choice(tree, path, effect)
            {
                return Err(match effect {
                    // A secret choice is hidden until revealed; the public
                    // choice never stands in for it.
                    ast::Effect::ChooseObject(choice) if choice.secret.is_some() => {
                        no("hidden-choice")
                    }
                    ast::Effect::ChooseDirection(_) => no("seat-direction"),
                    _ => tag("effect"),
                });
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
        N::Cost(ast::Cost::RevealChosenPlayer(_)) => return Err(no("hidden-choice")),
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
        // CR 614.12c: an anchor-word choice is admitted once split from
        // its options; an unsplit one is refused.
        || matches!(ability, A::AnchorWords(anchor) if anchor.options.is_empty())
}

fn admitted_effect(effect: &ast::Effect) -> bool {
    use ast::Effect as E;
    match effect {
        E::Variant76(e) => matches!(
            e.effect,
            ast::EffectVariant76Effect::Support
                | ast::EffectVariant76Effect::Monstrosity
                | ast::EffectVariant76Effect::Bolster
        ),
        E::Variant25(change) => matches!(change.effect, ast::EffectVariant25Effect::Transform),
        E::CreateReplacement(replacement) => crate::rules::move_exile(replacement).is_ok(),
        E::Variant53(status) => matches!(
            status.effect,
            ast::EffectVariant53Effect::BecomeMonarch | ast::EffectVariant53Effect::RingTempts
        ),
        E::Variant37(phase) => phase.effect == ast::EffectVariant37Effect::PhaseOut,
        // CR 701.40a: manifest, never cloak.
        E::Variant27(manifest) => manifest.effect == ast::EffectVariant27Effect::Manifest,
        // CR 701.62a.
        E::ManifestDread(_) => true,
        // CR 601.2d: a fixed count distributed among targets, no riders.
        E::DistributeCounters(distribute) => crate::rules::plain_distribution(distribute),
        _ => matches!(
            effect,
            E::Explore(_)
                | E::Connive(_)
                | E::DoubleCounters(_)
                | E::MoveCounters(_)
                | E::Goad(_)
                | E::AddMana(_)
                | E::GetEmblem(_)
                | E::AdditionalLandPlays(_)
                | E::Amass(_)
                | E::Attach(_)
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
                | E::TimeTravel(_)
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

/// CR 101.4, 608.2c: a public choice of a kept set for each player (or by
/// you, `for` each player) that the next step, or the first step of the
/// next sentence, reads as "sacrifice the rest" (`rules::verbs::choose_object::keep`).
fn kept_choice(tree: &Tree<'_>, path: &str, effect: &ast::Effect) -> bool {
    let ast::Effect::ChooseObject(choice) = effect else {
        return false;
    };
    if choice.secret.is_some()
        || (matches!(choice.who.as_ref(), ast::PlayerRef::You(_)) && choice.r#for.is_none())
    {
        return false;
    }
    let Some((sentence, step)) = path.rsplit_once("/steps/") else {
        return false;
    };
    let Ok(step) = step.parse::<usize>() else {
        return false;
    };
    let next_sentence = sentence.rsplit_once('/').and_then(|(list, index)| {
        Some(format!(
            "{list}/{}/steps/0",
            index.parse::<usize>().ok()? + 1
        ))
    });
    let next_step = format!("{sentence}/steps/{}", step + 1);
    let reader = if tree.nodes.contains_key(&next_step) {
        next_step
    } else {
        let Some(next_sentence) = next_sentence else {
            return false;
        };
        next_sentence
    };
    tree.nodes.get(&reader).is_some_and(|nodes| {
        nodes.iter().any(|node| {
            matches!(node, ast::AbilityNode::Effect(ast::Effect::Sacrifice(sacrifice))
                if matches!(sacrifice.what.as_ref(), ast::ObjectRef::Rest(_)))
        })
    })
}

/// The kept-set choice ([`kept_choice`]) whose "rest" the step `step`
/// sacrifices: the step before it, or the last step of the sentence before.
fn kept_choice_of(paths: &AbilityPaths<'_>, step: &str) -> Option<String> {
    let choice = match previous_step(step) {
        Some(previous) => previous,
        None => {
            let (sentence, _) = step.rsplit_once("/steps/")?;
            let prior = prior_sentence(sentence)?;
            if paths.effect(&format!("{prior}/steps/1")).is_some() {
                return None;
            }
            format!("{prior}/steps/0")
        }
    };
    matches!(paths.effect(&choice), Some(ast::Effect::ChooseObject(c))
        if !matches!(c.who.as_ref(), ast::PlayerRef::You(_)) || c.r#for.is_some())
    .then_some(choice)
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
        S::CrewContribution(_)
            | S::AdditionalLandPlays(_)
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
            | S::CommanderEligibility(_)
            | S::Control(_)
            | S::CostModification(_)
            | S::EntersTapped(_)
            | S::EntersWithCounters(_)
            | S::EntryChoice(_)
            | S::EntryCopy(_)
            | S::Group(_)
            | S::Modify(_)
            | S::LookPermission(_)
            | S::PlayRevealed(_)
            | S::PlayPermission(_)
            | S::PlayerAbilities(_)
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
        T::Variant59(t) => t.trigger == ast::TriggerVariant59Trigger::RingTempts,
        T::Variant51(t) => t.trigger == ast::TriggerVariant51Trigger::ChoosesRingBearer,
        T::BecomesStatus(t) => t.status == ast::TriggerBecomesStatusStatus::Monstrous,
        T::Recipient(t) => t.trigger == ast::TriggerRecipientTrigger::Crews,
        T::Variant34(t) => matches!(
            t.trigger,
            ast::TriggerVariant34Trigger::Explores | ast::TriggerVariant34Trigger::Connives
        ),
        T::Variant25(_) => true,
        T::PutIntoZone(put) => super::events::leave_destination(put).is_some(),
        T::Variant33(change) => {
            matches!(change.trigger, ast::TriggerVariant33Trigger::TurnedFaceUp)
        }
        _ => matches!(
            trigger,
            T::AnyOf(_)
                | T::Activate(_)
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
                | T::CoinFlip(_)
                | T::Mills(_)
                | T::Variant50(_)
                | T::Draws(_)
                | T::Enters(_)
                | T::FirstEachTurn(_)
                | T::GainsLife(_)
                | T::IsAttacked(_)
                | T::IsDealtDamage(_)
                | T::Leaves(_)
                | T::LeavesZone(_)
                | T::PhaseInTurn(_)
                | T::PlayerAttacks(_)
                | T::YouAttack(_)
                | T::Plays(_)
                | T::PutIntoGraveyard(_)
                | T::Sacrifices(_)
                | T::Variant37(_)
        ),
    }
}

fn admitted_condition(condition: &ast::Condition) -> bool {
    use ast::Condition as C;
    if super::turn_facts::paid_cost_read(condition).is_some() {
        return true;
    }
    // CR 601.2c, 601.2f: "if it targets [an object]" reads the announcing
    // spell's or ability's own targets; only a cost change lowers it.
    if matches!(condition, C::Targets(_)) {
        return true;
    }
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
            | C::RingTempted(_)
            | C::RingBearerChoice(_)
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
            | C::Energy(_)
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
            | A::PerPlayerExtremum(_)
            | A::PlayerActionCount(_)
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
        // CR 702.124j: a pairing names a card, not an object.
        (
            "paired-with",
            paired_with.is_some() && keyword.keyword != "partner with",
        ),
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

/// A block that functions before the game begins.
#[derive(Clone, Copy, PartialEq)]
enum Pregame {
    No,
    /// An opening-hand reveal, whose delayed trigger may name the game's
    /// first turn (CR 103.6b).
    OpeningHand,
    /// "[This card] can be your commander", which functions during deck
    /// construction (CR 903.3a, 113.6n).
    CommanderPermission,
}

fn relation(field: &str, word: &str, pregame: Pregame) -> Relation {
    match (field, word) {
        ("turn", "first") if pregame == Pregame::OpeningHand => Relation::Unrelated,
        ("during", "deck-construction") if pregame == Pregame::CommanderPermission => {
            Relation::Unrelated
        }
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
        | ("to", "any" | "any-target" | "each" | "object" | "player" | "your" | "divided")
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
        // alternative or additional cost a keyword prints (CR 702.35a,
        // 702.94a: the owner casting a madness or miracle card).
        "buyback" | "dash" | "entwine" | "escalate" | "escape" | "evoke" | "flashback"
        | "foretell" | "kicker" | "madness" | "miracle" | "multikicker" | "squad" | "overload"
        | "spectacle" | "disturb" => KeywordCost::Payer(ControllerRole::ProspectiveCaster),
        // CR 116.2c, 702.37c: turning a face-down permanent up is the
        // special-action player's.
        // CR 702.62a: suspend's exile cost too.
        "megamorph" | "morph" | "suspend" => {
            KeywordCost::Payer(ControllerRole::SpecialActionPlayer)
        }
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
    /// False in a quoted grant or a reflexive trigger's own scope.
    printed_block: bool,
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
    /// Targets and groups earlier paragraphs of this spell named.
    earlier: &'a [SpellMention<'a>],
    /// The one object the face's spell additional cost records.
    cost_object: Option<&'a CostObject>,
    /// The choices this block's instructions made so far.
    choices: Vec<Choice>,
    /// The block's typed choices, chosen-value carriers and `{X}` symbols.
    evidence: &'a ScalarEvidence<'a>,
    permanent: bool,
    /// The block's X is announced with it.
    x_announced: bool,
    /// CR 107.3a, 602.2b: the activation cost "Remove X counters" whose
    /// removed count is the ability's X.
    counter_x: Option<String>,
    /// The sentence binding that defines X ("where X is ..."), in scope.
    bound_x: Option<String>,
    /// CR 107.3f: the optional payment (a step path) whose printed {X} is
    /// the block's only X, which its "If you do" sentence reads.
    payment_x: Option<String>,
    /// A keyword cost's or a condition's payer other than a controller.
    payer: Option<Payer>,
    /// The source moves to another zone outside its trigger.
    moved: bool,
    /// An instruction, not a cost, moves the source: a later read of it is
    /// unproved until results are mentions (CR 400.7, 608.2h).
    instruction_moved: bool,
    /// The trigger is the source leaving the battlefield.
    left: bool,
    /// The trigger is an Aura's host leaving the battlefield (CR 603.6e).
    host_left: bool,
    named: Vec<(Named, String)>,
    event_objects: Vec<(String, EventObjectRole)>,
    /// The selections the block's sacrifices and single-object costs
    /// choose, with their event (CR 701.21a, 118.8).
    selections: Vec<(String, ast::ObjectRelationEventResultEvent)>,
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
    /// Whether the block functions before the game begins.
    pregame: Pregame,
    mentioned: bool,
    /// CR 603.2: the trigger alternatives (`…/events/N`) that mention an
    /// object (see `context_mentioned`).
    alternative_mentions: Vec<String>,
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
    /// Pronouns whose proved antecedent is a target: (pronoun, target path).
    target_pronouns: Vec<(String, String)>,
    /// The object of a "kicked" condition.
    kicked: Option<String>,
    /// The accounted references of quoted abilities the block grants.
    granted: Vec<RefEntry>,
    slots: Vec<String>,
    out: Vec<RefEntry>,
}

/// CR 700.2, 706.3a–b: a mode or a die result has its own list of
/// instructions. Results from a different row cannot be antecedents.
fn instruction_scope(path: &str) -> (&str, &str) {
    let (mode, local) = mode_split(path);
    if let Some((_, row)) = local.rsplit_once("/table/rows/")
        && let Some((_, rest)) = index(row)
    {
        return path.split_at(path.len() - rest.len());
    }
    (mode, local)
}

/// CR 700.2: whether the objects of an instruction at `at` can be what
/// `path`'s reference names: an instruction in another mode of the same
/// modal choice cannot, even when that mode ran first.
fn in_scope(at: &str, path: &str) -> bool {
    let (mode, _) = instruction_scope(at);
    if mode.contains("/table/rows/") {
        return path
            .strip_prefix(mode)
            .is_some_and(|rest| rest.starts_with('/'));
    }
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

/// CR 603.2: the innermost trigger alternative (`…/events/N`) holding
/// `path`.
fn alternative(path: &str) -> Option<&str> {
    let start = path
        .rfind("/events/")
        .filter(|_| path.starts_with("/trigger/"))?
        + 8;
    let end = path[start..].find('/').map_or(path.len(), |at| start + at);
    Some(&path[..end])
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
        // CR 700.4: a death is a leave, so beside a leave ("dies or is put
        // into exile") the dying object is the one that left.
        let leaves = branches
            .iter()
            .flatten()
            .any(|(_, role)| *role == Role::LeftBattlefield);
        let branches: Vec<Vec<_>> = branches
            .into_iter()
            .map(|branch| {
                branch
                    .into_iter()
                    .map(|(at, role)| match role {
                        Role::Died if leaves => (at, Role::LeftBattlefield),
                        role => (at, role),
                    })
                    .collect()
            })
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
        T::PutIntoZone(put) if super::events::leave_destination(put).is_some() => {
            &[("what", Role::LeftBattlefield)]
        }
        T::Sacrifices(_) => &[("what", Role::Sacrificed)],
        T::Cast(_) | T::Copy(_) => &[("what", Role::CastSpell)],
        T::TapsForMana(_) => &[("what", Role::ManaProducer)],
        T::Recipient(t) if t.trigger == ast::TriggerRecipientTrigger::Crews => {
            &[("recipient", Role::AbilitySource)]
        }
        T::Attacks(attack) if attack.grouping.is_none() => &[("what", Role::Attacked)],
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
        Trigger::Activate(activated) if named(&activated.who) => {
            Some(("who", Role::ActivatingPlayer))
        }
        // CR 115.1: "an opponent controls" names the targeting player.
        Trigger::BecomesTarget(targeted)
            if targeted.of.control == Some(ast::ObjectFilterControl::Opponent) =>
        {
            Some(("of", Role::TargetingPlayer))
        }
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
            if super::events::damage_to_opponent(damage)
                || (damage.recipients.is_none()
                    && damage.to.as_deref() == Some(&TriggerDealsDamageTo::Any)) =>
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

impl Walker<'_> {
    /// CR 107.3f: `path` lies in the "If you do" sentence after the payment
    /// whose X is the block's only X.
    fn payment_reader(&self, path: &str) -> bool {
        self.payment_x
            .as_deref()
            .and_then(|payment| payment.strip_prefix("/effects/")?.strip_suffix("/steps/0"))
            .and_then(|index| index.parse::<usize>().ok())
            .is_some_and(|index| path.starts_with(&format!("/effects/{}/", index + 1)))
    }
}

/// The block's reference account, sorted by path.
fn refs(
    paths: &AbilityPaths<'_>,
    tree: &Tree<'_>,
    starts: &BTreeMap<String, Option<usize>>,
    permanent: bool,
    aura: bool,
    x_cost: bool,
    printed: bool,
    linked: &[Choice],
    earlier: &[SpellMention<'_>],
    cost_object: Option<&CostObject>,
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
        // CR 614.12a: the permanent's controller-to-be chooses the word.
        "anchor-words" => ControllerRole::StaticController,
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
    // CR 107.3a, 107.3e: a cast trigger reads the X announced for the cast
    // spell, its own or one whose printed mana cost contains {X}; CR 608.2h
    // freezes it if the spell has left the stack. CR 107.3j: an ability
    // granted to another object announces no X of its own.
    let self_event = matches!(
        object_evidence::reference(paths, "/trigger/what"),
        Some(object_evidence::Reference::Source)
    );
    let counter_x = match typed {
        ast::Ability::Activated(block) => block
            .costs
            .iter()
            .position(crate::rules::removes_x_counters)
            .map(|at| format!("/costs/{at}")),
        _ => None,
    };
    let x_announced = match kind {
        "spell" | "additional-cost" => x_cost,
        "activated" => {
            evidence.x_symbols.iter().any(|carrier| {
                carrier
                    .strip_prefix("/costs/")
                    .is_some_and(|cost| cost.parse::<usize>().is_ok())
            }) || matches!(typed, ast::Ability::Activated(block)
                if block.costs.iter().any(super::costs::counts_x))
        }
        "static" => permanent && x_cost && static_effect.is_some_and(enters_replacement),
        "triggered" => match trigger {
            Some(ast::Trigger::Enters(_)) => self_event && x_cost && permanent,
            Some(ast::Trigger::Cast(cast)) => {
                (self_event && x_cost)
                    || (printed
                        && matches!(&*cast.what, ast::TriggerCastWhat::ObjectFilter(filter)
                            if filter.mana_cost_contains.as_deref() == Some(&["X".to_owned()][..])))
            }
            _ => false,
        },
        _ => false,
    };
    let payment_x = match (
        typed,
        evidence.x_symbols.iter().collect::<Vec<_>>().as_slice(),
    ) {
        (ast::Ability::Triggered(block), [carrier]) if !x_announced && counter_x.is_none() => {
            carrier
                .strip_prefix("/effects/")
                .and_then(|rest| rest.strip_suffix("/steps/0/costs/0"))
                .and_then(|index| index.parse::<usize>().ok())
                .filter(|index| {
                    block.effects.get(*index).is_some_and(|sentence| {
                        super::control::pays_x(sentence, block.effects.get(index + 1))
                    })
                })
                .map(|index| format!("/effects/{index}/steps/0"))
        }
        _ => None,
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
        printed_block: printed,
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
        earlier,
        cost_object,
        choices: vec![],
        evidence: &evidence,
        permanent,
        x_announced,
        counter_x,
        bound_x: None,
        payment_x,
        payer: None,
        moved: object_evidence::moves_source(paths, true),
        instruction_moved: object_evidence::moves_source(paths, false),
        left: trigger.is_some_and(object_evidence::departure),
        host_left: aura && trigger.is_some_and(object_evidence::host_departure),
        named,
        event_objects,
        selections: vec![],
        moves: vec![],
        hidden: vec![],
        introduced: vec![],
        source_moved: false,
        pregame: match typed {
            ast::Ability::Static(block) => match *block.effect {
                ast::StaticEffect::Reveal(_) => Pregame::OpeningHand,
                ast::StaticEffect::CommanderEligibility(_) => Pregame::CommanderPermission,
                _ => Pregame::No,
            },
            _ => Pregame::No,
        },
        mentioned: false,
        alternative_mentions: Vec::new(),
        source_event: false,
        refined: vec![],
        chosen: vec![],
        unordered: 0,
        subjects: vec![],
        permanent_targets: vec![],
        target_pronouns: vec![],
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
    let ((step_mode, step_local), (path_mode, path_local)) =
        (instruction_scope(step), instruction_scope(path));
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
        let rows = refs(
            &inner,
            &tree,
            &starts,
            true,
            false,
            false,
            false,
            &[],
            &[],
            None,
        )?;
        // CR 201.5a: inside the quotation the card's name is the object that
        // grants the ability, and "this <noun>" the object that has it
        // (CR 113.7). A pronoun for the source is bound to those mentions,
        // which must all be one of the two.
        let mentioned = |at: &str| match inner.node(at) {
            Some(ast::AbilityNode::Object(ast::ObjectRef::SelfObject(_))) => Some(true),
            Some(ast::AbilityNode::Object(ast::ObjectRef::This(_))) => Some(false),
            _ => None,
        };
        // CR 107.5, 107.6, 113.7: {T}, {Q} and a source exclusion
        // identify the holder even when the quote names the grantor.
        let holder = |at: &str| {
            if at.ends_with("/filter/other") {
                return Some(false);
            }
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
                            .or_else(|| holder(&row.path))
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

    /// CR 603.12, 608.2c: a reflexive body's pronoun at `pronoun` names
    /// target `slot` only when its proved antecedent is that target's
    /// announcement in an earlier step of the body (`inner`), and a noun it
    /// prints is one the target's own description states. Any other case
    /// is unproved.
    fn names_body_target(&self, pronoun: &str, slot: i64, inner: &str) -> bool {
        let Some((_, at)) = self
            .target_pronouns
            .iter()
            .rev()
            .find(|(p, _)| p == pronoun)
        else {
            return false;
        };
        let local = |p: &str| p.strip_prefix(inner).map(|rest| format!("/effects/{rest}"));
        let (Some(at_local), Some(pronoun_local)) = (local(at), local(pronoun)) else {
            return false;
        };
        let (Some(announced), Some(read)) = (step_of(&at_local), step_of(&pronoun_local)) else {
            return false;
        };
        let Some(ast::ObjectRef::Target(target)) = self.paths.object(at) else {
            return false;
        };
        if announced == read
            || !after(announced, &pronoun_local)
            || !self.announces(at, slot, inner)
        {
            return false;
        }
        match self.paths.object(pronoun) {
            Some(ast::ObjectRef::It(_) | ast::ObjectRef::Them(_)) => true,
            Some(ast::ObjectRef::That(that)) => {
                let (noun, stated) = (&*that.filter, &target.filter);
                let stated_types = stated.types.as_deref().unwrap_or_default();
                crate::operands::present_fields(noun)
                    .iter()
                    .all(|field| matches!(*field, "cls" | "types"))
                    && noun.cls.is_none_or(|cls| stated.cls == Some(cls))
                    && noun
                        .types
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .all(|t| stated_types.contains(t))
            }
            _ => false,
        }
    }

    /// Target `slot` is announced at `at`, a selection inside `inner`.
    fn announces(&self, at: &str, slot: i64, inner: &str) -> bool {
        at.starts_with(inner)
            && self.paths.selection_id(at).is_some()
            && self.named.contains(&(Named::Target(slot), at.to_owned()))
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
            body.printed_block = false;
            body.slots.clear();
            body.player_rows.clear();
            body.player_anaphors.clear();
            body.copies.clear();
            body.permanent_targets.clear();
            body.named.retain(|(named, at)| {
                matches!(named, Named::TriggerRole { .. })
                    || (matches!(named, Named::Source) && at == "/trigger/what")
            });
            // CR 603.12, 608.2h: after "you may sacrifice [an object]",
            // the payment is the body's event, and its sacrificed
            // permanent is that event's object.
            if let Some(index) = sentence {
                let paid = format!("/effects/{}", index - 1);
                if let (Some(payment), Some(reader)) = (
                    self.paths.sentence(&paid),
                    self.paths.sentence(&format!("/effects/{index}")),
                ) && super::control::reflexive_sacrifice(payment, reader)
                {
                    body.named.push((
                        Named::TriggerRole {
                            role: EventObjectRole::Sacrificed,
                            alias: false,
                        },
                        format!("{paid}/steps/0/what"),
                    ));
                }
            }
            let before = body.out.len();
            body.object(index, you)?;
            body.resolve_players()?;
            let inner = format!("{path}/effects/");
            let entries: Vec<RefEntry> = body.out.drain(before..).collect();
            // CR 603.12, 608.2c: what the body itself announced or made.
            let own = |path: &str, r: &ResolvedRef| match r {
                ResolvedRef::Target(target) => body.names_body_target(path, target.slot, &inner),
                ResolvedRef::StepResult(result) => result.step.starts_with(&inner),
                ResolvedRef::BoundVar(var) => var.id.starts_with(&inner),
                _ => false,
            };
            // CR 400.3, 110.2a: "its owner's hand" relates the object its
            // own instruction announced.
            let moved = |path: &str, r: &ResolvedRef| {
                matches!(r, ResolvedRef::Target(target)
                if path.rsplit_once('/').is_some_and(|(step, _)| {
                    body.announces(&format!("{step}/what"), target.slot, &inner)
                }))
            };
            for mut entry in entries {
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
                            r if own(&row.path, r) => {}
                            _ => return Err(no("scope:nested-ability")),
                        },
                        // CR 603.7d, 603.12: its controller is the creating
                        // ability's, so a relation of that player holds.
                        RefEntry::Derived(row)
                            if matches!(row.derived.of.as_ref(), ResolvedRef::Controller(_)) => {}
                        // A relation of the body's own target or result.
                        RefEntry::Derived(row)
                            if own(&row.path, &row.derived.of)
                                || moved(&row.path, &row.derived.of) => {}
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
    /// very object it moves: a step result put onto the battlefield, or
    /// the event object returned to its owner's hand (CR 400.3, 400.7e).
    /// Other derived reads stay unproved.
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
        let step = format!("{path}/effects/0/steps/0");
        let hand = match sentence.steps.as_slice() {
            [ast::Effect::MoveZone(movement)]
                if movement.to.zone == ast::Zone::Battlefield
                    && owner.path == format!("{step}/controller") =>
            {
                false
            }
            [ast::Effect::ReturnToHand(_)] if owner.path == format!("{step}/to") => true,
            _ => return false,
        };
        let what = format!("{step}/what");
        self.out[before..].iter().any(|object| {
            entry_path(object) == what
                && (owner.owns_objects_result(object)
                    || hand
                        && owner.scope.is_none()
                        && owner.derived.relation == PlayerRelation::Owner
                        && matches!(object, RefEntry::Ref(row)
                            if row.scope.is_none() && row.r#ref == owner.derived.of
                                && matches!(row.r#ref.as_ref(), ResolvedRef::EventObject(_))))
        })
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
        // CR 601.2c, 608.2c: "[this spell] costs {N} less ... if it targets":
        // the trailing condition's "it" is the spell its effect printed
        // first. Only a targets condition is reordered; any other
        // effect-first condition keeps its walk, so its "it" never rebinds.
        let trailing = tree.nodes(&object.path).any(|node| {
            matches!(
                node,
                ast::AbilityNode::StaticEffect(ast::StaticEffect::Conditional(c))
                    if matches!(&*c.condition, ast::Condition::Targets(_))
            )
        }) && matches!(
            (
                self.starts.get(&format!("{}/condition", object.path)),
                self.starts.get(&format!("{}/effect", object.path)),
            ),
            (Some(Some(condition)), Some(Some(effect))) if effect < condition
        );
        let rank = |member: &Member<'_>| match member {
            Member::Object(child) => {
                let child = &tree.objects[*child];
                match child.field.as_deref() {
                    Some("steps") if sentence => 0,
                    Some("effect") if trailing => 0,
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
        match relation(field, word, self.pregame) {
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

        // CR 608.2c: the quantity is the number of objects the discard or
        // sacrifice actually acted on.
        macro_rules! head {
            ($e:ident) => {
                (
                    $e.who.as_ref(),
                    $e.starting_with.is_some()
                        || $e.for_each.is_some()
                        || $e.for_each_beyond.is_some()
                        || $e.for_each_vote.is_some(),
                    $e.optional.is_some() || $e.decided_by.is_some() || $e.duration.is_some(),
                )
            };
        }
        let (who, iterated, conditional) = match effect {
            ast::Effect::Discard(discard) => head!(discard),
            ast::Effect::Sacrifice(sacrifice) => head!(sacrifice),
            _ => return Err(no("amount:quantity:unsupported-producer")),
        };
        use ast::PlayerRef as P;
        if iterated {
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
        )) || conditional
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

    /// The object named directly by this trigger, outside any nested event.
    fn trigger_subject_role(&self) -> Option<EventObjectRole> {
        Self::subject_role(&self.event_objects)
    }

    fn subject_role(mentions: &[(String, EventObjectRole)]) -> Option<EventObjectRole> {
        mentions
            .iter()
            .find(|(path, _)| path == "/trigger/what")
            .map(|(_, role)| *role)
    }

    /// CR 603.7: the innermost delayed event shadows the printed trigger.
    fn cast_subject(&self, path: &str) -> bool {
        let delayed;
        let (trigger, mentions) = if let Some((_, body)) = self.delayed_body(path) {
            delayed = trigger_object_mentions(&body.trigger, "/trigger");
            (Some(body.trigger.as_ref()), &delayed)
        } else {
            (self.trigger, &self.event_objects)
        };
        matches!(trigger, Some(ast::Trigger::Cast(_)))
            && Self::subject_role(mentions) == Some(EventObjectRole::CastSpell)
    }

    fn source_event_role(&self) -> Option<EventObjectRole> {
        if !self.source_event {
            return None;
        }
        self.trigger_subject_role()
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
        if let Some(event) = evidence::selected_event(cost, effect) {
            self.selections.push((format!("{path}/what"), event));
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
            if let Some(at) = path.strip_suffix("/instead/0/amount/of")
                && let Some(ast::Effect::SelfReplacement(replacement)) = self.paths.effect(at)
                && super::control::doubled_damage(replacement).is_some()
            {
                // CR 614.15: the original amount, before any damage is dealt.
                self.evaluated(path.to_owned());
            } else {
                let producer = self.quantity_antecedent(path)?;
                self.refer(
                    path.to_owned(),
                    step_result(producer, StepResultRole::Quantity),
                );
            }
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
            let entry = match (&self.bound_x, self.x_announced, &self.counter_x) {
                (Some(id), false, None) => bound_var(id),
                (None, true, None) => announced_x(),
                (None, false, Some(cost)) => step_result(cost.clone(), StepResultRole::Quantity),
                (None, false, None) if self.payment_reader(path) => {
                    bound_var(self.payment_x.as_deref().unwrap_or_default())
                }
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
                (None, false) if path.strip_suffix("/costs/0") == self.payment_x.as_deref() => {
                    bound_var(self.payment_x.as_deref().unwrap_or_default())
                }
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
                    } else if self.host_left && !in_trigger && acts_on(path) {
                        // CR 400.7f, 603.6e, 704.5m: an Aura whose host left
                        // is put into its owner's graveyard; its trigger acts
                        // on the card it became there.
                        self.refer(
                            path.to_owned(),
                            ResolvedRef::SourceSuccessor(Box::new(ResolvedRefSourceSuccessor {})),
                        );
                    } else {
                        self.refer(path.to_owned(), source());
                    }
                }
                // CR 601.2i, 603.7, 707.10f: the cast event names the spell
                // on the stack, including a permanent spell. A delayed
                // trigger's body has its own event.
                Reference::Object(ObjectRef::TriggerEventObject(object))
                    if object.event == ast::ObjectRefTriggerEventObjectEvent::Cast
                        && self.printed_block
                        && self.cast_subject(path) =>
                {
                    self.refer(path.to_owned(), event_object(EventObjectRole::CastSpell));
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
                    if self.instruction_moved && !in_trigger {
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
                // CR 509.1b: the source measured by this blocker's power
                // comparison is the only singular antecedent of "it".
                Reference::Object(ObjectRef::It(_))
                    if path == "/effect/rule/attackers"
                        && tree.nodes("/effect").any(|node| {
                            matches!(node,
                                AbilityNode::StaticEffect(ast::StaticEffect::CombatRule(effect))
                                    if crate::rules::source_blocker_power(&effect.what, &effect.rule).is_some())
                        }) =>
                {
                    self.refer(path.to_owned(), source());
                    names_source = true;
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
                        None => {
                            let (named, at) = self.antecedent_at(&Anaphor {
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
                        })?;
                            if let (ResolvedRef::Target(_), Some(at)) = (&named, at) {
                                self.target_pronouns.push((path.to_owned(), at));
                            }
                            named
                        }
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
                // CR 101.4, 608.2c: "the rest" ("all other [pool]") of a
                // kept set chosen for each player.
                Reference::Object(ObjectRef::Rest(_))
                    if let Some(choice) = step_of(path).and_then(|step| kept_choice_of(self.paths, step)) =>
                {
                    self.refer(path.to_owned(), step_result(choice, StepResultRole::Remainder));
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
                // the block's sacrifice selected; CR 118.8: "the exiled
                // card" or "the revealed card" the one its cost selected.
                // CR 601.2b, 601.2h, 701.20a: in a spell, it may instead be
                // the one object the spell's additional cost recorded, an
                // earlier block of the face.
                Reference::Object(ObjectRef::Related(related))
                    if let Some(event) = resolution::contextual_result(related)
                        && (event == ast::ObjectRelationEventResultEvent::Sacrifice
                            || self.selections.iter().any(|(step, selected)| {
                                *selected == event && step.starts_with("/costs/")
                            })
                            || self.cost_object.is_some_and(|(_, cost)| *cost == event)) =>
                {
                    let cost = self
                        .cost_object
                        .filter(|(_, cost)| self.kind == "spell" && *cost == event)
                        .map(|(choice, _)| choice);
                    let selected: Vec<_> = self
                        .selections
                        .iter()
                        .filter(|(_, selected)| *selected == event)
                        .map(|(step, _)| step)
                        .collect();
                    let reference = match (selected.as_slice(), cost) {
                        ([step], None)
                            if event == ast::ObjectRelationEventResultEvent::Sacrifice
                                && self.named.iter().any(|(name, at)| {
                                    at == *step
                                        && matches!(
                                            name,
                                            Named::TriggerRole {
                                                role: EventObjectRole::Sacrificed,
                                                ..
                                            }
                                        )
                                }) =>
                        {
                            event_object(EventObjectRole::Sacrificed)
                        }
                        ([step], None) => {
                            if !step.starts_with("/costs/")
                                && !step_of(step).is_some_and(|s| {
                                    s != step_of(path).unwrap_or_default() && after(s, path)
                                })
                            {
                                return Err(no("related:sacrificed"));
                            }
                            step_result(step.as_str(), StepResultRole::Selection)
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
                    let copy = self.earlier_step(path, "ref:copy-result", |effect| {
                        matches!(effect, ast::Effect::CopyCard(_))
                    })?;
                    self.refer(path.to_owned(), step_result(&copy, StepResultRole::Objects));
                }
                // "If two or more are tied, <player> chooses one": no
                // compiled choice picks one of the tied objects.
                Reference::Object(ObjectRef::Extremum(_)) => return Err(no("extremum:tie-choice")),
                // CR 406.2, 608.2c: "the cards exiled this way" and "the
                // exiled card" are the objects of the one earlier exile of
                // this mode.
                Reference::Object(ObjectRef::Related(related))
                    if resolution::exile_event_result(related) =>
                {
                    let exile = self.earlier_step(path, "ref:related", |effect| match effect {
                        ast::Effect::Exile(_) => true,
                        ast::Effect::MoveZone(effect) => effect.to.zone == ast::Zone::Exile,
                        _ => false,
                    })?;
                    self.refer(
                        path.to_owned(),
                        step_result(&exile, StepResultRole::Objects),
                    );
                }
                Reference::Object(ObjectRef::Related(related))
                    if matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
                            if event.event == ast::ObjectRelationEventResultEvent::Mill
                                && event.period.is_none() && event.who.is_none()) =>
                {
                    let mill = self.earlier_step(path, "ref:related", |effect| {
                        matches!(effect, ast::Effect::Mill(_))
                    })?;
                    self.refer(path.to_owned(), step_result(&mill, StepResultRole::Objects));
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
                    if !path.strip_suffix("/base").is_some_and(|set| {
                        self.player_rows
                            .iter()
                            .any(|row| row.member && row.at == set)
                    }) {
                        self.member_row(path);
                    }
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
                // CR 608.2c: "that player" in the pool of a choice `for`
                // each player is the member it is made for.
                P::ThatPlayer(_)
                    if let Some(step) = step_of(path)
                        && matches!(self.paths.effect(step),
                            Some(ast::Effect::ChooseObject(choice)) if choice.r#for.is_some()) =>
                {
                    self.refer(path.to_owned(), bound_var(&format!("{step}/for")));
                }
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
                // CR 608.2c/h: the subject or damage recipient binds one
                // member. Walk its filter too, including any target slot.
                P::Filtered(group)
                    if !in_trigger
                        && path.starts_with("/effects/")
                        && (path
                            .strip_suffix("/who")
                            .is_some_and(|p| self.paths.effect(p).is_some())
                            || path.strip_suffix("/to/ref").is_some_and(|p| {
                                matches!(self.paths.effect(p), Some(ast::Effect::Damage(_)))
                            })) =>
                {
                    if group.random.is_some() {
                        return Err(no("player:random"));
                    }
                    let fields = crate::operands::player_filter_fields(&group.filter);
                    if !matches!(group.base.as_ref(), P::EachPlayer(_) | P::EachOpponent(_)) {
                        return Err(no("player:filtered:base"));
                    }
                    match fields.as_slice() {
                        ["controls" | "handSize" | "counterConstraints" | "otherThan"] => {}
                        ["other"]
                            if matches!(group.base.as_ref(), P::EachOpponent(_))
                                && matches!(self.trigger, Some(ast::Trigger::DealsDamage(d)) if super::events::damage_to_opponent(d)) =>
                            {}
                        _ if super::reads_player_history(&group.filter) => {}
                        _ => return Err(Decline(format!("player:filtered:{}", fields.join("+")))),
                    }
                    self.evaluated(path.to_owned());
                    self.member_row(path);
                }
                // Located boundaries, each with its owner: other filtered
                // groups, "those players" and "a player" groups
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
                | P::InDirection(_) => return Err(Decline(format!("player:{printed}"))),
                // A definite player whose tie a player breaks by choice.
                P::Definite(definite) if definite.tie_chooser.is_some() => {
                    return Err(no("extremum:tie-choice"));
                }
                P::Definite(_) => return Err(Decline(format!("player:{printed}"))),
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
                // CR 601.2d: the targets a divided amount is dealt among are
                // the counted occurrence its `among` operand announces.
                ast::DamageTarget::Divided(to) if to.evenly.is_none() => {}
                ast::DamageTarget::Divided(_) => {
                    return Err(Decline("to:divided:evenly".into()));
                }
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
                    if matches!(relation(key, value, self.pregame), Relation::MovedOwner)
                        && field != Some(key.as_str())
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
            match alternative(path) {
                Some(branch) => self.alternative_mentions.push(branch.to_owned()),
                None => self.mentioned = true,
            }
        }
        // Later pronouns may name what this instruction introduced, or the
        // new object a moved one became (CR 400.7).
        let (_, local) = instruction_scope(path);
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
        if matches!(self.paths.object(&subject), Some(ast::ObjectRef::Filter(_))) {
            return Some(bound_var(&subject));
        }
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
    /// The one top-level step of `path`'s mode before it whose effect
    /// `matches`.
    fn earlier_step(
        &self,
        path: &str,
        reason: &str,
        matches: impl Fn(&ast::Effect) -> bool,
    ) -> Proof<String> {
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
                if self.paths.effect(&step).is_some_and(&matches)
                    && after(&step, path)
                    && !path.starts_with(&format!("{step}/"))
                {
                    copies.push(step);
                }
            }
        }
        let [step] = <[String; 1]>::try_from(copies).map_err(|_| no(reason))?;
        Ok(step)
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
fn self_replacement(sentence: &ast::Sentence) -> Option<(String, &ast::EffectSelfReplacement)> {
    let mut paths = sentence
        .steps
        .iter()
        .enumerate()
        .filter_map(|(j, step)| match step {
            ast::Effect::SelfReplacement(rider) => Some((format!("steps/{j}"), &**rider)),
            ast::Effect::CreateReflexiveTrigger(trigger)
                if let [body] = trigger.effects.as_slice() =>
            {
                let k = one_step(body, |step| matches!(step, ast::Effect::SelfReplacement(_)))?;
                let ast::Effect::SelfReplacement(rider) = &body.steps[k] else {
                    return None;
                };
                Some((format!("steps/{j}/effects/0/steps/{k}"), &**rider))
            }
            _ => None,
        });
    let path = paths.next()?;
    paths.next().is_none().then_some(path)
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

const ACTION_LIMIT: &str = "Do this only once each turn";

/// The printed sentence of an added mana's retention (CR 106.4, 500.5).
fn retention_sentence(duration: ast::EffectAddManaKeptUntilDuration) -> &'static str {
    match duration {
        ast::EffectAddManaKeptUntilDuration::EndOfTurn => {
            "Until end of turn, you don't lose this mana as steps and phases end."
        }
        ast::EffectAddManaKeptUntilDuration::EndOfCombat => {
            "Until end of combat, you don't lose this mana as steps end."
        }
    }
}

/// `action` admits CR 603.2h's "Do this only once each turn.", printed
/// exactly when the triggered ability carries its action limit.
fn printed_limit(sentence: &str, action: bool) -> bool {
    (action && sentence.starts_with(ACTION_LIMIT))
        || sentence.starts_with("Activate only")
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
            // CR 601.2b, 700.2a/d: a conditional count or permission to
            // repeat completes the same declaration. The modal lowerer
            // checks both sentences against the declared choice.
            let sentences = match (sentences.as_slice(), effects) {
                ([(start, _), (_, end)], [effect])
                    if matches!(effect.steps.as_slice(),
                        [ast::Effect::Modal(modal)] if modal.conditional_count.is_some()
                            || modal.allow_repeat.is_some()) =>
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
                } else if let Some(owner) = kept_len.checked_sub(1).and_then(|i| {
                    let j = one_step(effects.get(i)?, |step| {
                        matches!(step, ast::Effect::AddMana(add)
                        if add.kept_until.as_ref().is_some_and(|kept| {
                            sentence == retention_sentence(kept.duration)
                        }))
                    })?;
                    let owner = vec![format!("/effects/{i}/steps/{j}/keptUntil")];
                    (!folded.iter().any(|(_, _, owners)| *owners == owner)).then_some(owner)
                }) {
                    // CR 106.4, 500.5: the retention sentence completes the
                    // mana the sentence before it adds, exactly when that
                    // step carries its retention field.
                    folded.push((a, b, owner));
                } else if let Some(i) = kept.len().checked_sub(1).filter(|&i| {
                    (sentence.starts_with("If that mana is spent")
                        || sentence.starts_with("If this mana is spent")
                        || sentence.starts_with("If you spend this mana")
                        || sentence.starts_with("When that mana is spent")
                        || sentence.starts_with("When you spend this mana"))
                        && effects.get(i).is_some_and(|sentence| {
                            matches!(sentence.steps.first(),
                                Some(ast::Effect::AddMana(mana)) if mana.riders.is_some())
                        })
                }) {
                    // CR 106.6: "If that mana is spent on …" ("If this
                    // mana is spent …", "If you spend this mana …", "When
                    // that mana is spent …", "When you spend this mana …")
                    // is the rider of the mana the sentence before it adds.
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
                            | "You may choose new targets for the copies."
                            | "You may choose a new target for the copy."
                    ) && effects.get(kept_len - 1).is_some_and(optional_retarget)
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
                } else if let Some(last) = kept
                    .last_mut()
                    .filter(|_| rounds_each_time(ability, kept_len - 1, sentence))
                {
                    // CR 107.1a: "Round down each time." prints the rounding
                    // every half amount of the sentence before it carries.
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
                    .and_then(|i| Some(self_replacement(effects.get(i)?)?.0))
                {
                    // CR 614.1a, 614.6: "... instead" completes the
                    // self-replacement step of the sentence before it.
                    folded.push((a, b, vec![format!("/effects/{}/{j}", kept.len() - 1)]));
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
            let action = matches!(ability,
                ast::Ability::Triggered(triggered) if triggered.action_limit.is_some());
            let mut n = kept.len();
            let mut limits = vec![];
            while n > effects.len() && printed_limit(&body[kept[n - 1].0..kept[n - 1].1], action) {
                limits.insert(0, kept[n - 1]);
                n -= 1;
            }
            if n != effects.len()
                || (!limits.is_empty() && rest.is_empty())
                || (prefix == 0 && !rest.is_empty() && limits.is_empty())
            {
                return Err(no("spans:sentences"));
            }
            // CR 603.2h: the action limit prints exactly one sentence.
            if action
                && limits
                    .iter()
                    .filter(|(a, b)| body[*a..*b].starts_with(ACTION_LIMIT))
                    .count()
                    != 1
            {
                return Err(no("spans:action-limit"));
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
    } else if let [line] = options.as_slice()
        && let Some(effects) = fields.block.effects
        && let Some(i) = effects.len().checked_sub(1)
        && let Some((step, rider)) = self_replacement(&effects[i])
        && let Some(label) = rider.ability_word.as_deref()
        && let Some(rest) = line.strip_prefix(&format!("{label} — "))
        && rest.contains(" instead")
    {
        // CR 207.2c, 614.1a: one "<ability word> — ... instead" line prints
        // the self-replacement of the block's last sentence, the label its
        // `abilityWord`.
        let base = header.len() + 1;
        add(
            base,
            base + line.trim_end().len(),
            Owner::Fields(vec![format!("/effects/{i}/{step}")]),
        );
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
/// | `{E}` | one unit of a fixed energy award or payment |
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

/// CR 107.14. Prove the whole Pay clause independently of any award.
pub(super) fn energy_clause(term: &str, cost: &ast::CostEnergy) -> bool {
    let Some(body) = term.strip_prefix("Pay ") else {
        return false;
    };
    let ast::Amount::Fixed(n) = cost.amount.as_ref() else {
        return false;
    };
    let Some((word, rest)) = body.split_once("{E}") else {
        return false;
    };
    let count = if word.is_empty() {
        if !rest.trim_start_matches("{E}").is_empty() {
            return false;
        }
        1 + (rest.len() / 3) as u64
    } else {
        let Ok(factor) = symbol_factor(word) else {
            return false;
        };
        if !rest.is_empty()
            || factor == 1
            || !word.trim_end().bytes().all(|b| b.is_ascii_alphabetic())
        {
            return false;
        }
        factor
    };
    u64::try_from(n.value) == Ok(count)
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
    use crate::compose::tests::card_fixture as fx;
    use serde_json::{Value, json};

    const ATT: &str = fx!("045a9d3d-c20d-427f-a77b-0bffc6f55526");
    const CLERIC: &str = fx!("0146f430-da82-48d3-a576-c2b05101797f");
    const OOZE: &str = fx!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");

    fn j(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }
    fn ab(raw: &str, i: usize) -> Value {
        j(raw)["faces"][0]["result"]["abilities"][i].clone()
    }
    fn starts(t: &Tree<'_>) -> BTreeMap<String, Option<usize>> {
        t.objects
            .iter()
            .enumerate()
            .map(|(i, o)| (o.path.clone(), Some(i)))
            .collect()
    }
    fn run_refs(v: Value, perm: bool) -> Result<Vec<Value>, String> {
        let typed = ast::Ability::deserialize(&v).unwrap();
        let t = Tree::new(&typed, None);
        let rs = refs(
            &AbilityPaths::new(&typed),
            &t,
            &starts(&t),
            perm,
            false,
            false,
            true,
            &[],
            &[],
            None,
        )
        .map_err(|Decline(r)| r)?;
        Ok(rs
            .into_iter()
            .map(|e| serde_json::to_value(e).unwrap())
            .collect())
    }
    fn has_ref(v: Value, perm: bool, needle: &str) {
        assert!(run_refs(v, perm).unwrap().contains(&j(needle)));
    }
    fn err_ref(v: Value, perm: bool, exp: &str) {
        assert!(run_refs(v, perm).unwrap_err() == exp);
    }
    fn admit(v: Value) -> Option<String> {
        let a = ast::Ability::deserialize(&v).unwrap();
        unadmitted(&Tree::new(&a, None)).err().map(|Decline(r)| r)
    }
    #[test]
    fn helpers_printed_blocks_and_reference_families() {
        for (s, exp) in [("“Add six ", 6), ("stone ", 1), ("mana_six ", 1)] {
            assert!(symbol_factor(s).unwrap() == exp);
        }
        assert!(symbol_factor("ésix ").is_err());
        for row in [
            "/effects/1/steps/2/steps/0/what|/effects/1/steps/2/steps/0",
            "/effects/1/steps/2x|/effects/1/steps/2",
            "/effects/1/condition|",
            "/trigger/what|",
        ] {
            let (p, exp) = row.split_once('|').unwrap();
            assert!(step_of(p) == (!exp.is_empty()).then_some(exp));
        }
        for row in [
            "1|/effects/0/steps/1|/effects/1/steps/0/what",
            "1|/effects/0/steps/1|/effects/0/steps/1/what",
            "0|/effects/0/steps/1|/effects/0/steps/0/what",
            "0|/effects/0/steps/0|/trigger/what",
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(after(p[1], p[2]) == (p[0] == "1"));
        }
        assert!(permanent("Artifact Creature — Golem") && permanent("Battle — Siege"));
        assert!(!permanent("Kindred Instant — Elf") && !permanent("Legendary Sorcery"));
        let m0 = "/modes/options/0/effects/0/steps/0";
        assert!(in_scope(m0, "/modes/options/0/effects/1/steps/0/what"));
        assert!(!in_scope(m0, "/modes/options/1/effects/0/steps/0/what"));
        assert!(in_scope(
            "/effects/0/steps/0",
            "/modes/options/1/effects/0/steps/0/what"
        ));
        assert!(in_quoted(
            "/effect/modifiers/0/abilities/0/ability/effect/what"
        ));
        assert!(!in_quoted("/effect/abilities/0/abilityless"));
        assert!(!in_quoted(
            "/effect/modifiers/0/abilities/0/keyword/from/0/what"
        ));

        // These digests pin the original binder-retirement golden values.
        let golden = j(include_str!(
            "../../../../tests/fixtures/proved-account-digests.json"
        ));
        let check_account = |kind: &str, raw: &str, actual: &Value| {
            let row = j(raw);
            let id = row["oracleIdentity"].as_str().unwrap();
            assert_eq!(
                mtg_contracts::digest(actual).unwrap(),
                golden[kind][id].as_str().unwrap(),
                "{kind} account for {id}"
            );
        };
        for raw in [
            ATT,
            CLERIC,
            fx!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb"),
            OOZE,
        ] {
            let ability = ab(raw, 0);
            assert!(admit(ability.clone()).is_none());
            let typed = ast::Ability::deserialize(&ability).unwrap();
            let tree = Tree::new(&typed, None);
            let row = j(raw);
            let text = row["faces"][0]["result"]["lines"][0]["text"]
                .as_str()
                .unwrap();
            let refs = refs(
                &AbilityPaths::new(&typed),
                &tree,
                &starts(&tree),
                true,
                false,
                false,
                true,
                &[],
                &[],
                None,
            )
            .unwrap();
            let steps = resolution::step_entries(&typed).unwrap();
            let spans = spans(&typed, &SpanFields::new(&typed), text).unwrap();
            check_account(
                "blocks",
                raw,
                &json!({"refs": refs, "steps": steps, "spans": spans}),
            );
        }

        for raw in [
            fx!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330"), // attached-to
            fx!("038c0165-32b6-4e81-8180-604b49905207"), // announced-x
            fx!("086b2564-9114-4ba2-94fd-b490f98f38a7"), // bound-var
            fx!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583"), // enters
            fx!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9"), // attacks
            fx!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"), // dies
            fx!("e5cc1492-c9cc-48f0-8c11-02ead883675c"), // becomes-blocked
            fx!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01"), // remainder
            fx!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f"), // objects
            fx!("0396ef40-3774-4684-9971-160aaccf6ac6"), // linked
            fx!("3db1ac09-e35a-4f50-97c4-f65dbc28daef"), // owner
        ] {
            let (result, trace) = crate::reference_trace::traced_record(|| {
                crate::compile_frozen_witness(crate::tests::CURRENT, raw)
            });
            assert!(
                matches!(result, crate::CompileResult::Lowered { .. }),
                "{result:?}"
            );
            check_account("faces", raw, &trace.proved_account.unwrap()["faces"]);
        }
    }

    #[test]
    fn admission_decisions_scalar_evidence_and_quantity_refs() {
        let dr =
            r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#;
        let opt = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1},"optional":true}"#;
        let dec = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1},"optional":true,"decidedBy":{"player":"each-opponent"}}"#;
        let sac = r#"{"effect":"sacrifice","who":{"player":"you"},"what":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}"#;
        let esac = sac.replace("\"you\"", "\"each-player\"");
        let yd = format!(r#"{{"steps":[{dr}],"condition":{{"condition":"you-do"}}}}"#);
        let yn = yd.replace("you-do", "you-dont");

        for row in [
            r#"{"kind":"spell","effects":[{"steps":[$D]}]}|"#,
            r#"{"kind":"activated","costs":[{"cost":"tap-self"}],"effects":[{"steps":[$D]}]}|"#,
            r#"{"kind":"activated","costs":[{"cost":"untap-self"}],"effects":[{"steps":[$D]}]}|vocabulary:cost=untap-self"#,
            r#"{"kind":"spell","effects":[{"steps":[$D],"condition":{"condition":"you-do"},"otherwise":{"on":"condition-false","steps":[$D]}}]}|"#,
            r#"{"kind":"keywords","keywords":[{"keyword":"kicker","cost":[{"cost":"mana","symbols":["1"]}]}]}|"#,
            r#"{"kind":"keywords","keywords":[{"keyword":"kicker","cost":[{"cost":"mana","symbols":["1"]}],"additionalCosts":[[{"cost":"mana","symbols":["2"]}]]}]}|keyword:additional-costs"#,
        ] {
            let (raw, exp) = row.split_once('|').unwrap();
            let got = admit(j(&raw.replace("$D", dr)));
            assert!(got.as_deref() == (!exp.is_empty()).then_some(exp));
        }
        let dest = |own| json!({"kind":"spell","effects":[{"steps":[{"effect":"destroy","what":{"ref":"each","filter":{"types":["creature"],"own":own}}}]}]});
        assert!(run_refs(dest("you"), false).is_ok());
        err_ref(dest("opponent"), false, "relation:own=opponent");

        for row in [
            r#"1|[{"steps":[$O]},$Y]"#,
            r#"1|[{"steps":[$O]},$N]"#,
            r#"1|[{"steps":[$S]},$Y]"#,
            r#"0|[$Y]"#,
            r#"0|[{"steps":[$O,$O]},$Y]"#,
            r#"0|[{"steps":[$D]},$Y]"#,
            r#"0|[{"steps":[$C]},$Y]"#,
            r#"0|[{"steps":[$S]},$N]"#,
            r#"0|[{"steps":[$E]},$Y]"#,
        ] {
            let (ok, s) = row.split_once('|').unwrap();
            let effs = s
                .replace("$D", dr)
                .replace("$O", opt)
                .replace("$C", dec)
                .replace("$S", sac)
                .replace("$E", &esac)
                .replace("$Y", &yd)
                .replace("$N", &yn);
            let a =
                ast::Ability::deserialize(j(&format!(r#"{{"kind":"spell","effects":{effs}}}"#)))
                    .unwrap();
            assert!(decisions_linked(&AbilityPaths::new(&a)) == (ok == "1"));
        }

        let face =
            |r| Vec::<ast::Ability>::deserialize(&j(r)["faces"][0]["result"]["abilities"]).unwrap();
        let grail = face(fx!("0396ef40-3774-4684-9971-160aaccf6ac6"));
        let terr = face(fx!("584b15f2-6ae9-413a-8b8d-9244dbea4878"));
        assert!(entry_choices(&grail)[0].category == "color");
        assert!(entry_choices(&terr)[0].category == "creature-type");
        assert!(
            ScalarEvidence::new(&grail[1])
                .named
                .get("/effects/0/steps/0/mana/choice")
                == Some(&Chosen::Value(Some("color")))
        );
        assert!(
            ScalarEvidence::new(&terr[2])
                .named
                .get("/effects/0/steps/0/restriction/uses/0/filter/chosenType")
                == Some(&Chosen::Type)
        );
        assert!(
            names_choice(Chosen::Type, "creature-type") && !names_choice(Chosen::Type, "color")
        );
        assert!(
            names_choice(Chosen::Value(Some("color")), "color")
                && !names_choice(Chosen::Value(None), "color")
        );

        let chg = face(fx!("17e905ca-c0bd-473d-95a7-e180ba5fea43"));
        let red = face(fx!("1cf27d78-d6ae-4fa2-9c8d-c277913f821c"));
        let cx: Vec<_> = ScalarEvidence::new(&chg[1]).x_symbols.into_iter().collect();
        let rx: Vec<_> = ScalarEvidence::new(&red[1]).x_symbols.into_iter().collect();
        assert!(
            cx == ["/costs/0"] && !rx.is_empty() && rx.iter().all(|p| !p.starts_with("/costs/"))
        );

        let dies = |s: &str| {
            let raw = format!(
                r#"{{"kind":"triggered","trigger":{{"trigger":"dies","what":{{"ref":"this","noun":"creature"}}}},"effects":[{{"steps":[{s}]}}]}}"#
            );
            ast::Ability::deserialize(j(&raw)).unwrap()
        };
        let plain = dies("");
        assert!(
            AbilityPaths::new(&plain)
                .trigger("/trigger")
                .is_some_and(object_evidence::departure)
        );
        assert!(!object_evidence::moves_source(
            &AbilityPaths::new(&plain),
            true
        ));
        for st in [
            r#"{"effect":"create-delayed-trigger","trigger":{"trigger":"dies","what":{"ref":"self"}},"effects":[],"occurrence":"next","targets":"delayed-ability"}"#,
            r#"{"effect":"optional-group","who":{"player":"you"},"steps":[{"effect":"exile","what":{"ref":"self"}}]}"#,
        ] {
            assert!(object_evidence::moves_source(
                &AbilityPaths::new(&dies(st)),
                true
            ));
        }

        let mut unable = j(
            r#"{"kind":"triggered","trigger":{"trigger":"enters","what":{"ref":"this","noun":"creature"}},"effects":[{"steps":[{"effect":"discard","who":{"player":"each-opponent"},"what":{"ref":"filter","filter":{"cls":"card"},"count":{"amount":"fixed","value":1}}}]},{"steps":[{"effect":"for-each","each":{"player":"filtered","base":{"player":"each-opponent"},"filter":{"precedingAction":"unable"}},"effects":[{"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}]}],"processing":"instruction-wise"}]}]}"#,
        );
        has_ref(
            unable.clone(),
            true,
            r#"{"path":"/effects/1/steps/0/each","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"player"}}"#,
        );
        let orig = unable["effects"][0]["steps"][0].clone();
        unable["effects"][0]["steps"][0] = json!({"effect":"self-replacement","original":orig,"condition":{"condition":"control","who":{"player":"you"},"what":{"ref":"filter","filter":{"types":["artifact"]},"count":{"amount":"fixed","value":1}}},"instead":[j(dr)],"targetPolicy":"retain-original"});
        err_ref(unable, true, "player_result:replacement_substitutes_action");
        has_ref(
            ab(fx!("95803a5a-9f98-4764-b6bd-6cf4cdcb740b"), 0),
            true,
            r#"{"path":"/effect/multiplier/of/controlledBy/of","ref":{"ref":"bound-var","id":"/effect/scope/spells"}}"#,
        );

        let disc = r#"{"effect":"discard","who":{"player":"you"},"what":{"ref":"all","filter":{"cls":"card","zone":{"zone":"hand","owner":"your"}}}}"#;
        let dtm = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}}"#;
        let gain = r#"{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#;
        let each = disc.replace("\"you\"", "\"each-player\"");
        has_ref(
            j(&format!(
                r#"{{"kind":"spell","effects":[{{"steps":[{disc},{dtm}]}}]}}"#
            )),
            false,
            r#"{"path":"/effects/0/steps/1/amount","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"quantity"}}"#,
        );
        for row in [
            r#"{"kind":"spell","effects":[{"steps":[$E,$T]}]}|amount:quantity:per-member"#,
            r#"{"kind":"spell","effects":[{"steps":[$G,$T]}]}|amount:quantity:unsupported-producer"#,
            r#"{"kind":"spell","effects":[{"steps":[{"effect":"modal","count":{"exactly":1},"options":[{"effects":[{"steps":[$D]}]},{"effects":[{"steps":[$T]}]}]}]}]}|amount:quantity:unproved"#,
        ] {
            let (s, exp) = row.split_once('|').unwrap();
            let r = s
                .replace("$D", disc)
                .replace("$E", &each)
                .replace("$G", gain)
                .replace("$T", dtm);
            err_ref(j(&r), false, exp);
        }
        let keep = run_refs(j(r#"{"kind":"triggered","trigger":{"trigger":"gains-life","who":{"player":"you"}},"effects":[{"steps":[{"effect":"put-counters","on":{"ref":"self"},"counter":{"type":"+1/+1"},"count":{"amount":"that-much"}}]},{"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}}]}]}"#), true).unwrap();
        for p in ["/effects/0/steps/0/count", "/effects/1/steps/0/amount"] {
            assert!(keep.contains(
                &json!({"path":p,"ref":{"ref":"step-result","step":"/trigger","role":"quantity"}})
            ));
        }
    }

    #[test]
    fn spans_pronouns_modes_moved_objects_other_static_members_and_zone_owners() {
        assert!(run_refs(ab(ATT, 0), false).is_err());
        let att_t = ast::Ability::deserialize(&ab(ATT, 0)).unwrap();
        let cl_t = ast::Ability::deserialize(&ab(CLERIC, 0)).unwrap();
        let txt = |r| {
            j(r)["faces"][0]["result"]["lines"][0]["text"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(
            spans(
                &att_t,
                &SpanFields::new(&att_t),
                &format!("{} Draw a card.", txt(ATT))
            )
            .is_err()
        );
        assert!(
            spans(
                &cl_t,
                &SpanFields::new(&cl_t),
                txt(CLERIC).rsplit_once('\n').unwrap().0
            )
            .is_err()
        );

        let tap = j(
            r#"{"steps":[{"effect":"tap","what":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1},"selectionId":"t"}}]}"#,
        );
        let pump = j(
            r#"{"effect":"pump","what":{"ref":"it"},"power":{"sign":1,"amount":{"amount":"fixed","value":1}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}}}"#,
        );
        assert!(
            run_refs(
                json!({"kind":"spell","effects":[tap, {"steps":[pump]}]}),
                false
            )
            .is_ok()
        );
        let sac_act = |s| json!({"kind":"activated","costs":[{"cost":"sacrifice","what":{"ref":"this","noun":"creature"}}],"effects":[{"steps":[s]}]});
        assert!(run_refs(sac_act(pump), true).is_err());
        assert!(run_refs(sac_act(j(r#"{"effect":"damage","source":{"ref":"it"},"amount":{"amount":"fixed","value":1},"to":{"to":"any-target","selectionId":"v"}}"#)), true).is_ok());

        let mut refl = ab(fx!("1817acd5-5ed0-47b8-8e56-4715a488867e"), 1);
        refl["effects"][1]["steps"][0]["effects"][0]["steps"][0]["source"] =
            json!({"ref":"this","noun":"creature"});
        let rs = run_refs(refl.clone(), true).unwrap();
        assert!(rs.iter().any(
            |e| e["path"] == "/effects/1/steps/0/effects/0/steps/0/source"
                && e["scope"] == "/effects/1/steps/0"
        ));
        refl["effects"] = json!([refl["effects"][1].clone()]);
        err_ref(refl, true, "scope:nested-ability");

        let gix = |dr| {
            j(&format!(
                r#"{{"kind":"triggered","trigger":{{"trigger":"deals-damage","what":{{"ref":"filter","filter":{{"types":["creature"]}},"count":{{"amount":"fixed","value":1}}}},"combat":true,"to":{{"player":"an-opponent"}}}},"effects":[{{"steps":[{{"effect":"pay-cost","who":{{"player":"controller","of":{{"ref":"it"}}}},"costs":[{{"cost":"pay-life","amount":{{"amount":"fixed","value":1}}}}],"optional":true,"decidedBy":{{"player":"controller","of":{{"ref":"it"}}}}}}]}},{{"steps":[{{"effect":"draw","who":{{"player":"{dr}"}},"amount":{{"amount":"fixed","value":1}}}}],"condition":{{"condition":"preceding-action","who":{{"player":"they"}},"outcome":"performed"}},"conditionKind":"if"}}]}}"#
            ))
        };
        has_ref(
            gix("you"),
            true,
            r#"{"path":"/effects/1/condition/who","derived":{"relation":"controller","of":{"ref":"event-object","role":"deals-damage"}}}"#,
        );
        err_ref(gix("they"), true, "ref:ambiguous");

        let ex = j(
            r#"{"steps":[{"effect":"exile","what":{"ref":"library-cards","position":"top","count":{"amount":"fixed","value":2},"of":{"zone":"library","owner":"your"}}}]}"#,
        );
        let pl = j(
            r#"{"steps":[{"effect":"grant-play-permission","permission":{"who":{"player":"you"},"action":"play","what":{"ref":"that","filter":{"cls":"card"},"plural":true}},"duration":{"duration":"end-of-your-next-turn"}}]}"#,
        );
        let pm = j(
            r#"{"steps":[{"effect":"pump","what":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":2},"upTo":true,"selectionId":"line:2:4"},"power":{"sign":1,"amount":{"amount":"fixed","value":2}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}},"duration":{"duration":"end-of-turn"}}]}"#,
        );
        let modal = |n: u32, opts| json!({"kind":"spell","effects":[{"steps":[{"effect":"modal","count":{"exactly":n},"options":opts}]}]});
        has_ref(
            modal(1, json!([{"effects":[ex, pl]}, {"effects":[pm]}])),
            false,
            r#"{"path":"/effects/0/steps/0/options/0/effects/1/steps/0/permission/what","ref":{"ref":"step-result","step":"/effects/0/steps/0/options/0/effects/0/steps/0","role":"objects"}}"#,
        );
        err_ref(
            modal(
                2,
                json!([{"effects":[ex]}, {"effects":[pl]}, {"effects":[pm]}]),
            ),
            false,
            "ref:unbound",
        );

        let mut tj = ab(fx!("89c5dec1-cefe-4ce3-a9df-b5cb9fa73b35"), 0);
        assert!(run_refs(tj.clone(), false).is_ok());
        let that = tj["effects"][1]["steps"][0]["amount"]["of"].clone();
        tj["effects"][1]["steps"][0] = json!({"effect":"destroy","what":that});
        err_ref(tj, false, "ref:moved");
        let mut h = ab(fx!("1e080c7d-102c-4d28-bcb9-62b36d400d13"), 1);
        let what = h["effects"][0]["steps"][0]["what"].clone();
        h["effects"][0]["steps"][0] = json!({"effect":"move-zone","what":what,"to":{"zone":"library","owner":"its-owner","position":"bottom"}});
        err_ref(h, true, "ref:moved");

        let cost = j(
            r#"{"cost":"sacrifice","what":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}"#,
        );
        let src = j(
            r#"{"ref":"related","number":"singular","filter":{"types":["creature"]},"relation":{"relation":"event-result","event":"sacrifice","scope":"contextual"}}"#,
        );
        let dmg = |costs, s| json!({"kind":"activated","costs":costs,"effects":[{"steps":[{"effect":"damage","source":s,"to":{"to":"any-target","selectionId":"v"},"amount":{"amount":"fixed","value":1}}]}]});
        has_ref(
            dmg(json!([cost]), src.clone()),
            true,
            r#"{"path":"/effects/0/steps/0/source","ref":{"ref":"step-result","step":"/costs/0/what","role":"selection"}}"#,
        );
        let mut hist = src.clone();
        hist["relation"]["period"] = json!("this-turn");
        err_ref(dmg(json!([cost]), hist), true, "ref:related");
        err_ref(dmg(json!([cost, cost]), src), true, "related:sacrificed");

        let act = |effs| json!({"kind":"activated","costs":[],"effects":effs});
        let tap_all = j(r#"{"effect":"tap","what":{"ref":"all","filter":{"other":true}}}"#);
        let draw =
            j(r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#);
        let tgt = j(
            r#"{"ref":"target","filter":{"cls":"permanent","other":true},"count":{"amount":"fixed","value":1},"selectionId":"p"}"#,
        );
        let gain = j(
            r#"{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#,
        );
        let cnt = json!({"effect":"put-counters","on":tgt,"counter":{"type":"+1/+1"},"count":{"amount":"counter-count","counter":{"type":"+1/+1"},"on":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}});
        has_ref(
            act(json!([{"steps":[tap_all]}])),
            true,
            r#"{"path":"/effects/0/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
        );
        has_ref(
            act(json!([{"steps":[gain]}, {"steps":[{"effect":"tap","what":tgt}]}])),
            true,
            r#"{"path":"/effects/1/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
        );
        err_ref(
            act(json!([{"steps":[draw, tap_all]}])),
            true,
            "other:later-instruction",
        );
        err_ref(
            act(
                json!([{"steps":[{"effect":"tap","what":{"ref":"any-target","other":true,"selectionId":"v"}}]}]),
            ),
            true,
            "other:target",
        );
        err_ref(
            act(json!([{"steps":[gain]}, {"steps":[cnt]}])),
            true,
            "other:context",
        );

        let dur = |w| json!({"kind":"triggered","trigger":{"trigger":"enters","what":{"ref":"this","noun":"creature"}},"effects":[{"steps":[{"effect":"pump","what":{"ref":"each","filter":{"other":true,"types":["creature"],"control":"you"}},"power":{"sign":1,"amount":{"amount":"fixed","value":1}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}},"duration":{"duration":"as-long-as","condition":{"condition":"remains","what":j(w),"zone":{"zone":"battlefield"}}}}]}]});
        has_ref(
            dur(r#"{"ref":"this","noun":"creature"}"#),
            true,
            r#"{"path":"/effects/0/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
        );
        err_ref(dur(r#"{"ref":"it"}"#), true, "other:context");

        let dec = |ty| {
            j(&format!(
                r#"{{"kind":"triggered","trigger":{{"trigger":"attacks","what":{{"ref":"filter","filter":{{"types":["creature"]}},"count":{{"amount":"fixed","value":1}}}},"whom":[{{"player":"you"}},{{"ref":"filter","filter":{{"types":["{ty}"],"control":"you"}},"count":{{"amount":"fixed","value":1}}}}]}},"effects":[{{"steps":[{{"effect":"lose-life","who":{{"player":"controller","of":{{"ref":"that","filter":{{"types":["creature"]}}}}}},"amount":{{"amount":"fixed","value":1}}}}]}}]}}"#
            ))
        };
        assert!(
            run_refs(dec("planeswalker"), true)
                .unwrap()
                .iter()
                .any(|e| e["path"] == "/effects/0/steps/0/who/of"
                    && e["ref"]["ref"] == "event-object")
        );
        err_ref(dec("creature"), true, "ref:ambiguous");

        let opal = j(
            r#"{"kind":"static","effect":{"static":"modify","what":{"ref":"each","filter":{"other":true,"nonSubtypes":["Aura"],"types":["enchantment"]}},"modifiers":[{"modifier":"types","change":{"cardTypes":{"operation":"add","types":["creature"]}}},{"modifier":"base-pt","power":{"amount":"attribute","of":{"ref":"it"},"attribute":"mana-value"},"toughness":{"amount":"attribute","of":{"ref":"it"},"attribute":"mana-value"},"valueScope":"each-affected-object"}]}}"#,
        );
        let r = run_refs(opal.clone(), true).unwrap();
        assert!(r.contains(&j(r#"{"path":"/effect/modifiers/1/power/of","ref":{"ref":"bound-var","id":"/effect/what"}}"#)));
        let (mut cond, mut flt, mut gr) = (opal.clone(), opal.clone(), opal);
        cond["effect"]["condition"] =
            j(r#"{"condition":"is-filter","what":{"ref":"it"},"filter":{"subtypes":["Wall"]}}"#);
        flt["effect"]["what"]["filter"]["characteristicRelations"] = j(
            r#"[{"relation":"shared-value","characteristic":"color","with":{"operand":"object","what":{"ref":"it"}}}]"#,
        );
        gr["effect"]["modifiers"][1] = j(
            r#"{"modifier":"abilities","abilities":[{"gained":"quoted","ability":{"kind":"activated","costs":[{"cost":"mana","symbols":["7"]}],"effects":[{"steps":[{"effect":"sacrifice","who":{"player":"you"},"what":{"ref":"it"}}]}]}}]}"#,
        );
        err_ref(cond, true, "ref:evaluated");
        err_ref(flt, true, "ref:unbound");
        assert!(run_refs(gr, true).map_or(true, |rs| {
            !rs.iter().any(|x| x["ref"]["ref"] == "bound-var")
        }));

        let cmdr = j(
            r#"{"ref":"commander","owner":{"player":"you"},"count":{"amount":"fixed","value":1}}"#,
        );
        let pm2 = |w| json!({"static":"modify","what":w,"modifiers":[{"modifier":"pt","power":{"sign":1,"amount":{"amount":"fixed","value":2}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":2}}}]});
        let oth = pm2(j(
            r#"{"ref":"each","filter":{"other":true,"types":["creature"],"control":"you"}}"#,
        ));
        let lt = |eff| json!({"kind":"static","effect":{"static":"conditional","condition":{"condition":"control","who":{"player":"you"},"what":cmdr},"effect":eff}});
        has_ref(
            lt(oth.clone()),
            true,
            r#"{"path":"/effect/effect/what/filter/other","ref":{"ref":"source"}}"#,
        );
        err_ref(
            lt(json!({"static":"group","effects":[pm2(cmdr.clone()), oth]})),
            true,
            "other:context",
        );

        let pact = ab(fx!("281ea9b6-055a-4274-90b3-c74311a6f863"), 0);
        let r = run_refs(pact.clone(), false).unwrap();
        for p in [
            "/effects/0/steps/0/who",
            "/effects/0/steps/1/who",
            "/effects/0/bindings/0/value/of/zone/owner",
        ] {
            assert!(r.contains(&json!({"path":p,"ref":{"ref":"target","slot":0}})));
        }
        let (mut diff, mut cntd) = (pact.clone(), pact);
        diff["effects"][0]["steps"][1]["who"]["selectionId"] = json!("other");
        cntd["effects"][0]["steps"][0]["who"]["count"] = json!({"amount":"fixed","value":2});
        err_ref(diff, false, "ref:ambiguous");
        err_ref(cntd, false, "ref:ambiguous");
    }
}
