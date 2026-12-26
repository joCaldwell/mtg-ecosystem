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
//! only a reflexive body may name its own targets (CR 603.7, 603.12). A pronoun inside a delayed trigger whose event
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
use crate::resolution::{AbilityPaths, mode_split, printed_events};
use crate::resolution::{
    BlockResolutionSpans, ControllerRole, LitBullet, LitSelection, Past, PlayerRelation, RefEntry,
    RefEntryDerived, RefEntryDerivedDerived, RefEntryEvaluated, RefEntryRef, ResolvedRef,
    ResolvedRefAnnouncedX, ResolvedRefAttachedTo, ResolvedRefBoundVar, ResolvedRefController,
    ResolvedRefEventObject, ResolvedRefEventPlayer, ResolvedRefSource, ResolvedRefSpellTarget,
    ResolvedRefTarget, ResolvedRefTogether, SpanCertificate, SpanFields, SpanSegment,
    SpanSegmentFields, SpanSegmentTrivia, entry_path,
};

mod action_payments;
mod admission;
mod antecedents;
mod bindings;
mod copy_retarget;
mod discourse;
mod groups;
mod nested;
mod object_choice;
mod object_refs;
mod others;
mod player_refs;
mod related;
mod relations;
mod restated_groups;
mod spans;
mod steps;
mod tree;
mod trigger_players;
mod walker;

use admission::unadmitted;
use antecedents::{
    affected_move, affected_player, decisions_linked, prior_sentence, target_relation,
    trigger_object_mentions,
};
use discourse::{Anaphor, Candidate, Named, Participant, PlayerAnaphor, Pronoun, Reach};
use groups::{SpellMention, spell_mentions};
use related::{CostObject, cost_object};
use relations::{KeywordCost, Pregame, Relation, keyword_cost, relation};
use spans::spans;
use tree::{
    Choice, EventObjectRole, Member, ScalarEvidence, Tree, ability_node, acts_on, after,
    alternative, announced_x, aura, bound_var, controller, direct, enters_replacement,
    event_members, event_mention, event_object, event_player_ref, first_instruction, holder,
    in_quoted, in_scope, index, instruction_scope, kept_choices, kernel_player_ref, letters,
    names_choice, operand, paid_event, path_and_scope, permanent, previous_step, printed_number,
    quoted_at, reference_entry, reroot, source, source_nouns, step_of, step_position, target_ref,
};
use trigger_players::trigger_player_mentions;
use walker::{Payer, Walker, XCosts, You, refs};

/// The account Rust proves for `card` with each face's typed abilities,
/// decoded and split once (each face's lines become its split lines), or
/// the located shape it declines, which rejects the card.
pub(super) fn account(card: &mut CardSource) -> Result<Account, Failure> {
    let mut faces = Vec::with_capacity(card.faces.len());
    let mut abilities = Vec::with_capacity(card.faces.len());
    let splits: Vec<_> = (card.faces.iter_mut().enumerate())
        .map(|(index, (_, face))| {
            super::probe::at_face(index);
            super::anchor_words::split(face)
        })
        .collect::<Result<_, _>>()?;
    // CR 607.1b, 607.2d: what a permanent of the card keeps, either face reads.
    let kept: Vec<_> = (splits.iter().filter_map(|split| split.typed.as_deref()))
        .flat_map(crate::rules::kept_domains)
        .collect();
    let kept = crate::operands::open_kept(&kept);
    for (index, ((source, face), split)) in card.faces.iter().zip(splits).enumerate() {
        super::probe::at_face(index);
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
    Ok((resolution::Resolution::proved(account), abilities, kept))
}

/// The proved account, each face's typed blocks, and the answers a permanent
/// of the card keeps, which its words read for as long as this lives.
pub(super) type Account = (
    resolution::Resolution,
    Vec<SplitBlocks>,
    crate::operands::ChoiceScope,
);

type FaceAccount = (Vec<resolution::BlockResolution>, Vec<ast::Ability>);

/// A face's typed blocks and what an anchor-word split made of each.
pub(super) type SplitBlocks = (Vec<ast::Ability>, Vec<Option<super::anchor_words::Anchor>>);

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
    action_payments::read_actions_as_costs(&mut typed);
    restated_groups::describe_restated_groups(&mut typed);
    if typed.len() != face.lines.len() {
        return Ok(Err(no("face:line-count")));
    }
    let permanent = permanent(&source.type_line);
    let kept_choices = kept_choices(&typed);
    let cost_object = cost_object(&typed);
    // CR 107.3a: X is announced for the mana cost, a required "pay X
    // life", "waterbend {X}" or a required "X [objects]" term.
    let x_cost = source.mana_cost.contains("{X}")
        || typed.iter().any(|ability| {
            matches!(ability, ast::Ability::AdditionalCost(cost)
            if cost.optional.is_none() && cost.costs.iter().any(super::costs::prints_x))
        });
    // CR 107.3a: X announced for a cost of the card's own keyword, which its
    // trigger for paying it reads.
    let keyword_x = |named: &[&str]| {
        typed.iter().any(|ability| {
            matches!(ability, ast::Ability::Keywords(block) if block.keywords.iter().any(|one| {
                named.contains(&one.keyword.as_str())
                    && one.cost.as_deref().is_some_and(|cost| matches!(cost,
                        [ast::Cost::Mana(mana)] if mana.symbols.iter().any(|s| s == "X")))
            }))
        })
    };
    let x_cost = XCosts {
        cast: x_cost,
        cycled: keyword_x(&["cycling"]),
        turned_up: keyword_x(&["morph", "megamorph", "disguise"]),
    };
    let linked_reads: Vec<_> = (0..typed.len())
        .map(|block| links::read_operands(&typed, block))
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
        let mut paths = AbilityPaths::new(typed);
        let mut whole = crate::resolution::closed_subtrees(typed);
        whole.extend(crate::rules::cast_keyword_operands(typed));
        whole.extend(linked_reads[block].iter().cloned());
        for operand in &whole {
            paths.omit_subtree(operand);
        }
        let tree = Tree::new_omitting(typed, &whole);
        if let Err(decline) = unadmitted(&tree) {
            return Ok(Err(decline));
        }
        let linked: Vec<_> = kept_choices
            .iter()
            .filter(|c| c.block != block)
            .cloned()
            .collect();
        let earlier = spell_mentions(typed_blocks, block);
        let mut refs = match refs(
            &paths,
            &tree,
            (&line.node_starts, &line.text, &line.printed_names),
            permanent,
            Some(&source.type_line),
            x_cost,
            true,
            &linked,
            &earlier,
            cost_object.as_ref(),
        ) {
            Ok(refs) => refs,
            Err(decline) => return Ok(Err(decline)),
        };
        refs.sort_by(|a, b| entry_path(a).cmp(entry_path(b)));
        if let Err(decline) = source_nouns(&paths, &source.type_line, permanent) {
            return Ok(Err(decline));
        }
        let fields = SpanFields::new(typed);
        let spans = match spans(typed, &fields, line) {
            Ok(spans) => spans,
            Err(decline) => return Ok(Err(decline)),
        };
        if let Err(decline) = printed_symbols(&fields, &tree, line, &spans) {
            return Ok(Err(decline));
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

/// Why the account names no proof for a block: the located shape it declines.
#[derive(Debug)]
struct Decline(String);
type Proof<T> = Result<T, Decline>;

fn no(reason: &str) -> Decline {
    Decline(reason.to_owned())
}

/// Clause pieces of `text` at `separator` (followed by a space or the end)
/// outside quotes and parentheses, each with its separator, leading
/// whitespace skipped. A quoted ability's last full stop also ends the
/// sentence around it, when another sentence follows.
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
            '"' | '“' | '”' => {
                quote = !quote;
                let end = i + ch.len_utf8();
                let ended = text[..i].trim_end_matches(['\'', '’']).ends_with(separator);
                let follows = (text[end..].strip_prefix(' '))
                    .is_some_and(|next| next.starts_with(|c: char| c.is_uppercase()));
                if separator == '.' && !quote && depth == 0 && ended && follows {
                    pieces.extend(start.take().map(|start| (start, end)));
                }
            }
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

/// CR 107.4, 107.5, 107.6, 107.14: the symbols a block prints, proved
/// clause by clause against the AST fields its span certificate assigns
/// to that clause.
///
/// | Printed | AST reading |
/// | --- | --- |
/// | a mana symbol (`{2}`, `{G}`, `{C}`, `{S}`, `{X}`, hybrid `{W/B}`, `{2/U}`, Phyrexian `{U/P}`) | one entry of a `symbols` array, spelled as printed |
/// | one plain mana symbol opening a spent-to-cast condition | that condition's color and minimum of one |
/// | `{T}` | a `tap-self` cost |
/// | `{Q}` | an `untap-self` cost |
/// | `{E}` | one unit of a fixed energy award or payment |
/// | "two" … "ten" before a symbol | that many of it ("Add six {G}") |
///
/// An "… instead" sentence folded onto a self-replacement step prints its
/// condition and replacement; the sentence before it prints the original
/// (CR 614.1a, 614.6).
///
/// A clause's printed symbols, quoted abilities included, must equal the
/// symbols its fields read, excluding fields another clause owns. A symbol
/// with no reading (a `{P}` mode cost, `{TK}`) or a
/// read symbol the clause does not print declines the block.
fn printed_symbols(
    fields: &SpanFields<'_>,
    tree: &Tree<'_>,
    line: &ingest::SourceLine,
    spans: &BlockResolutionSpans,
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
            // CR 107.14: "for each {E} paid this way" names the unit of what
            // the clause's amounts read.
            if text[index + 1..].starts_with(" paid this way") {
                let reads = line.node_starts.keys().any(|path| {
                    tree.nodes(path).any(|node| {
                        matches!(node, ast::AbilityNode::Amount(ast::Amount::Variant(paid))
                            if matches!(**paid, ast::AmountVariant::EnergyPaid(_)))
                    }) && (owned_fields.iter())
                        .any(|field| fields.owns_symbol(field, path, &nested_fields(field)))
                });
                if &text[start..=index] != "{E}" || !reads {
                    return Err(no("symbols:unread"));
                }
                continue;
            }
            // CR 107.4, 601.2h: "if {U}{B} was spent" and "the amount of
            // {S} spent" print what they ask about, one run of symbols.
            let mut run_start = start;
            while text[..run_start].ends_with('}')
                && let Some(before) = text[..run_start].rfind('{')
            {
                run_start = before;
            }
            let mut run_end = index + 1;
            while text[run_end..].starts_with('{')
                && let Some(more) = text[run_end..].find('}')
            {
                run_end += more + 1;
            }
            let run = &text[run_start..run_end];
            let spent: Vec<_> = (line.node_starts.iter())
                .filter(|(_, position)| {
                    position.is_some_and(|at| {
                        (run_start..run_end).contains(&at)
                            || text.get(at..run_start).is_some_and(|before| {
                                before == "the amount of " || before.ends_with(" ability with ")
                            })
                    })
                })
                .flat_map(|(path, _)| {
                    tree.nodes(path)
                        .filter_map(move |node| Some((path, spent_symbols(node)?)))
                })
                .collect();
            if !spent.is_empty() {
                let named: String = spent.iter().map(|(_, symbols)| symbols.as_str()).collect();
                if named != run
                    || run_start < *a
                    || index >= *b
                    || symbol_factor(&text[..run_start])? != 1
                    || !(spent.iter()).all(|(path, _)| {
                        (owned_fields.iter())
                            .any(|field| fields.owns_symbol(field, path, &nested_fields(field)))
                    })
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
                    PrintedSymbol::Untap => *read.entry("{Q}".to_owned()).or_default() += 1,
                    PrintedSymbol::Energy(ast::Amount::Fixed(n)) => {
                        let count =
                            u64::try_from(n.value).map_err(|_| no("symbols:energy-count"))?;
                        *read.entry("{E}".to_owned()).or_default() += count;
                    }
                    // CR 107.14: a computed amount prints the unit once.
                    // The step reads the expression that supplies its value.
                    PrintedSymbol::Energy(_) => *read.entry("{E}".to_owned()).or_default() += 1,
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

/// The symbols a node about mana spent prints for what it asks about.
fn spent_symbols(node: ast::AbilityNode<'_>) -> Option<String> {
    use ast::ConditionManaSpentToCastMana as Mana;
    match node {
        // CR 107.5: "an activated ability with {T} in its cost".
        ast::AbilityNode::Filter(filter) if filter.tap_in_cost.is_some() => Some("{T}".into()),
        ast::AbilityNode::Condition(ast::Condition::ManaSpentToCast(mana)) => {
            let symbol = match mana.mana {
                Mana::White => "{W}",
                Mana::Blue => "{U}",
                Mana::Black => "{B}",
                Mana::Red => "{R}",
                Mana::Green => "{G}",
                Mana::Colorless => "{C}",
                Mana::Snow => "{S}",
                Mana::Any | Mana::Colored | Mana::SameColor => return None,
            };
            let ast::Amount::Fixed(count) = &*mana.comparison.value else {
                return None;
            };
            Some(symbol.repeat(usize::try_from(count.value).ok()?))
        }
        // "if {U}{B} was spent" is one run for both conditions.
        ast::AbilityNode::Condition(ast::Condition::Conditions(all))
            if all.condition == ast::ConditionConditionsCondition::AllOf =>
        {
            (all.conditions.iter())
                .map(|each| spent_symbols(ast::AbilityNode::Condition(each)))
                .collect()
        }
        ast::AbilityNode::Condition(ast::Condition::Not(not)) => {
            spent_symbols(ast::AbilityNode::Condition(&not.of))
        }
        ast::AbilityNode::Amount(ast::Amount::ManaSpent(spent))
            if spent.quantity == ast::AmountManaSpentQuantity::Snow =>
        {
            Some("{S}".into())
        }
        _ => None,
    }
}

/// CR 107.14. Prove the whole Pay clause independently of any award.
pub(super) fn energy_clause(term: &str, cost: &ast::CostEnergy) -> bool {
    let Some(body) = term.strip_prefix("Pay ") else {
        return false;
    };
    let ast::Amount::Fixed(n) = cost.amount.as_ref() else {
        return matches!(*cost.amount, ast::Amount::X(_)) && body == "X {E}";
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
    let Some(index) = kir::nouns::COUNT_WORDS
        .iter()
        .position(|word| *word == &before_space[prefix.len()..])
    else {
        return Ok(1);
    };
    let count = index as u64 + 2;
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
