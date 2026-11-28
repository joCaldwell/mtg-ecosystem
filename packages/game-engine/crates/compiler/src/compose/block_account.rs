//! Rust account of AST-local references: the general block prover.
//!
//! **Supported.** Every parsed face of the card, with one archived line per
//! ability block, each block a spell, activated, triggered, static, chapter,
//! loyalty or keyword block whose AST is built only from the vocabulary in
//! [`FIELDS`] and [`VALUES`] (colors, types, subtypes, supertypes and
//! counter kinds are data and pass as printed). Each reference resolves
//! locally, with no binder verdict:
//!
//! | AST reference | Account | Rules |
//! | --- | --- | --- |
//! | `this`/`self` | the source | CR 201.5 |
//! | `target`, `target-player`/`-opponent`, `any-target` | a target slot, one per distinct selection in printed order | CR 115.1, 601.2c |
//! | a filter, `each`, `all`, zone cards, a commander; each/an opponent, a player, a controller or owner relation | an evaluated selection | CR 109.4, 608.2h |
//! | `you`, and "you"/"your" in a control, owner, turn or phase relation | the block's controller | CR 109.5 |
//! | every cost's payer; `{T}`'s source; a milled or discarded-hand cost's zone owner | the controller; the source | CR 118.1, 601.2h, 602.2b |
//! | an unprinted creator or recipient of tokens, counters or a zone move; your (next) turn | the controller | CR 109.5, 111.2 |
//! | "other"/"another" | the source | CR 109.2, 201.5 |
//! | "it"/"that" | the one target or source named before it | CR 608.2c |
//!
//! The controller role is the block's: a spell's controller, a static
//! ability's controller, or (activated, triggered, chapter, loyalty and
//! activated or triggered keyword abilities, CR 702) the ability's.
//!
//! **Rejected shapes keep the binder.** Another pronoun or player word; a
//! nested ability; bindings; an announced X; a keyword cost of a static
//! keyword; a payer chosen at resolution ("unless any player pays");
//! intrinsic payment choices; an entry, alternative-cost or permission
//! static that names its player; a granted ability's references (their own
//! scope, CR 113.10). "Other" excludes the source only in a permanent's
//! ability (CR 110.4), before any instruction or other named object, while
//! the source has not left (CR 400.7); in a cost, only as a sacrifice
//! cost's own exclusion. A pronoun's antecedent is the direct object of an
//! earlier instruction, never a trigger's event object (CR 603.7c) or one
//! named in an amount, and the account names none once an instruction has
//! moved an object (CR 400.7) or introduced objects no reference names (a
//! token, milled or looked-at cards). After a cost moved the source, "it"
//! names the source only as a damage source, by its last known information
//! (CR 608.2h).
//! "If you do"/"If you don't" follows exactly one optional instruction of
//! the preceding sentence (CR 608.2c-d).
//!
//! **Proof.** Steps are every step's effect, structural effects scoped as
//! members, nested abilities, iterations, replacements or continuous
//! effects. Spans read the printed line at its top-level clause boundaries
//! (outside quotes and parentheses): an ability word's label (CR 207.2c);
//! a cost through its colon (CR 602.1), a trigger condition through its
//! first clause comma, past list commas and an intervening "if" (CR 603.1,
//! 603.4), chapter numerals (CR 714.2b); one sentence per effect, with
//! "Spend this mana only …" and "It can't be regenerated." completing the
//! sentence before them and activation or trigger limits belonging to the
//! block's other fields; and one modal bullet per option (CR 700.2).
//! Keyword lines must spell their keywords
//! ([`printed_keywords`](super::printed_keywords)). The words of a clause
//! are the pinned grammar's reading of it; the proof checks the clause
//! structure the account certifies. A text or count that
//! disagrees with the AST keeps the binder; a keyword line that does not
//! spell its keywords rejects.
//!
//! **Use.** Composition takes this account in place of the archive's
//! resolution and never reads the binder for a claimed card.
use super::*;
use regex::Regex;
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::sync::LazyLock;

/// The account Rust proves for `card`, if it claims the card.
pub(super) fn account(
    archive: &AcceptedArchive,
    card: &CardSource,
) -> Result<Option<resolution::Resolution>, Failure> {
    let (ArchiveCut::R5 | ArchiveCut::R6) = archive.cut else {
        return Ok(None);
    };
    let mut faces = Vec::with_capacity(card.faces.len());
    for (index, (source, face)) in card.faces.iter().enumerate() {
        let Some(blocks) = face_account(source, face)? else {
            return Ok(None);
        };
        faces.push(json!({"sourceFaceIndex": index, "blocks": blocks}));
    }
    let account = json!({
        "artifactKind": "oracle-resolution",
        "schemaVersion": 1,
        "faces": faces,
        "residuals": [],
        "complete": true,
    });
    crate::reference_trace::record_proved_account(|| account.clone());
    let account = serde_json::from_value(account)
        .map_err(|e| invalid("compose.block_account", e.to_string()))?;
    Ok(Some(resolution::Resolution::proved(account)))
}

fn face_account(source: &SourceFace, face: &ParseResult) -> Result<Option<Vec<Value>>, Failure> {
    if !face.ok || face.lines.iter().any(|line| !line.ok) {
        return Ok(None);
    }
    let Ok(Node::Arr(abilities)) = decode::<Node>(face.abilities.get(), "abilities") else {
        return Ok(None);
    };
    let Ok(typed) = decode::<Vec<ast::Ability>>(face.abilities.get(), "abilities") else {
        return Ok(None);
    };
    if abilities.len() != face.lines.len() || typed.len() != face.lines.len() {
        return Ok(None);
    }
    let permanent = permanent(&source.type_line);
    let mut blocks = Vec::with_capacity(abilities.len());
    for ((ability, typed), line) in abilities.iter().zip(&typed).zip(&face.lines) {
        if !admitted(ability, None) {
            return Ok(None);
        }
        let (Ok(refs), Ok(spans)) = (refs(ability, permanent), spans(ability, &line.text)) else {
            return Ok(None);
        };
        if let ast::Ability::Keywords(block) = typed
            && !printed_keywords::proved(block, &line.text)?
        {
            return Ok(None);
        }
        blocks.push(json!({
            "refs": refs,
            "steps": steps(ability),
            "spans": spans,
            "engineFeatures": [],
            "residuals": [],
        }));
    }
    Ok(Some(blocks))
}

/// CR 110.4: a permanent card's main types (before its subtypes).
fn permanent(type_line: &str) -> bool {
    static PERMANENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(Artifact|Battle|Creature|Enchantment|Land|Planeswalker)\b").unwrap()
    });
    static NONPERMANENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(Instant|Sorcery)\b").unwrap());
    let main = type_line
        .split('—')
        .next()
        .and_then(|t| t.split(" - ").next())
        .unwrap_or_default();
    PERMANENT.is_match(main) && !NONPERMANENT.is_match(main)
}

/// The archived AST in its printed field order.
enum Node {
    Null,
    Bool(bool),
    Number,
    Str(String),
    Arr(Vec<Node>),
    Obj(Vec<(String, Node)>),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Node::Str(s)) => Some(s),
            _ => None,
        }
    }
    fn is_scalar(&self) -> bool {
        !matches!(self, Node::Arr(_) | Node::Obj(_))
    }
    /// `{"ref": "this"}` or `{"ref": "self"}`, with any noun.
    fn is_this(&self) -> bool {
        matches!(self.str("ref"), Some("this" | "self"))
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct NodeVisitor;
        impl<'de> Visitor<'de> for NodeVisitor {
            type Value = Node;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Node, E> {
                Ok(Node::Null)
            }
            fn visit_bool<E>(self, v: bool) -> Result<Node, E> {
                Ok(Node::Bool(v))
            }
            fn visit_i64<E>(self, _: i64) -> Result<Node, E> {
                Ok(Node::Number)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Node, E> {
                Ok(Node::Number)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Node, E> {
                Ok(Node::Number)
            }
            fn visit_str<E>(self, v: &str) -> Result<Node, E> {
                Ok(Node::Str(v.to_owned()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
                let mut items = vec![];
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Node::Arr(items))
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Node, M::Error> {
                let mut fields = vec![];
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Node::Obj(fields))
            }
        }
        d.deserialize_any(NodeVisitor)
    }
}

fn esc(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Fields that carry printed names, symbols and labels rather than
/// structure; their scalar values are not vocabulary.
const NAMES: &[&str] = &[
    "abilityWord",
    "chosenName",
    "keywordText",
    "label",
    "name",
    "noun",
    "selectionId",
    "subtypes",
    "symbols",
    "text",
    "tokenName",
    "value",
    "word",
];
/// Fields whose values are printed characteristics: any value is data.
const DATA: &[&str] = &[
    "cardType",
    "color",
    "colors",
    "counter",
    "nonColors",
    "nonSubtypes",
    "nonSupertypes",
    "nonTypes",
    "subtype",
    "subtypes",
    "supertypes",
    "type",
    "types",
];

/// Whether every field and every structural value of `node` is in the
/// account's vocabulary.
fn admitted(node: &Node, field: Option<&str>) -> bool {
    match node {
        Node::Obj(fields) => fields.iter().all(|(key, value)| {
            let printed = NAMES.contains(&key.as_str())
                && match value {
                    Node::Arr(items) => items.iter().all(Node::is_scalar),
                    other => other.is_scalar(),
                };
            printed || (FIELDS.contains(&key.as_str()) && admitted(value, Some(key)))
        }),
        Node::Arr(items) => items.iter().all(|item| admitted(item, field)),
        Node::Str(_) | Node::Bool(_) => {
            let Some(field) = field else { return false };
            if DATA.contains(&field) {
                return true;
            }
            let value = match node {
                Node::Str(s) => s.as_str(),
                Node::Bool(true) => "true",
                _ => "false",
            };
            VALUES
                .iter()
                .find(|(name, _)| *name == field)
                .is_some_and(|(_, values)| values.contains(&value))
        }
        Node::Null | Node::Number => true,
    }
}

#[derive(Debug)]
struct Decline;
type Proof<T> = Result<T, Decline>;

/// Structural effects and the scope their members take.
const STRUCTURAL: &[(&str, &str)] = &[
    ("create-delayed-trigger", "nested-ability"),
    ("create-reflexive-trigger", "nested-ability"),
    ("create-replacement", "replacement"),
    ("for-each", "iteration"),
    ("modal", "member-steps"),
    ("modify-characteristics", "continuous-effect"),
    ("optional-group", "member-steps"),
    ("self-replacement", "replacement"),
    ("simultaneous", "member-steps"),
];

/// Every step of the block, in printed order.
fn steps(ability: &Node) -> Vec<Value> {
    fn collect(node: &Node, path: &str, out: &mut Vec<Value>) {
        match node {
            Node::Arr(items) => {
                for (i, item) in items.iter().enumerate() {
                    collect(item, &format!("{path}/{i}"), out);
                }
            }
            Node::Obj(fields) => {
                for (key, child) in fields {
                    let child_path = format!("{path}/{}", esc(key));
                    if let ("steps", Node::Arr(steps)) = (key.as_str(), child) {
                        for (i, step) in steps.iter().enumerate() {
                            let Some(effect) = step.str("effect") else {
                                continue;
                            };
                            let at = format!("{child_path}/{i}");
                            out.push(match STRUCTURAL.iter().find(|(e, _)| *e == effect) {
                                Some((_, scope)) => {
                                    json!({"path": at, "astEffect": effect, "scope": scope})
                                }
                                None => json!({"path": at, "astEffect": effect, "event": effect}),
                            });
                        }
                    }
                    collect(child, &child_path, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    collect(ability, "", &mut out);
    out
}

/// CR 702: keyword abilities that are activated or triggered abilities.
const ACTIVATED_OR_TRIGGERED_KEYWORDS: &[&str] = &[
    "aura swap",
    "commander ninjutsu",
    "craft",
    "cumulative upkeep",
    "cycling",
    "echo",
    "embalm",
    "encore",
    "equip",
    "eternalize",
    "fortify",
    "level up",
    "ninjutsu",
    "outlast",
    "reconfigure",
    "recover",
    "reinforce",
    "scavenge",
    "transfigure",
    "transmute",
    "typecycling",
    "unearth",
];
/// Statics whose player is a prospective controller or caster.
const PROSPECTIVE_STATICS: &[&str] = &[
    "alternative-cost",
    "as-enters",
    "enters-tapped",
    "enters-with-counters",
    "entry-choice",
    "entry-copy",
    "play-permission",
];
const EVALUATED_OBJECTS: &[&str] = &["all", "commander", "each", "filter", "zone-cards"];
const EVALUATED_PLAYERS: &[&str] = &[
    "a-player",
    "an-opponent",
    "controller",
    "each-opponent",
    "each-player",
    "owner",
];
const TARGET_PLAYERS: &[&str] = &["target-opponent", "target-player"];
/// "You"/"your" in a relation field.
const YOUR: &[(&str, &str)] = &[
    ("control", "you"),
    ("controller", "you"),
    ("during", "your"),
    ("own", "you"),
    ("owner", "your"),
    ("turn", "your"),
    ("whose", "your"),
];
const RELATION_FIELDS: &[&str] = &[
    "battlefieldController",
    "control",
    "controller",
    "during",
    "own",
    "owner",
    "to",
    "turn",
    "whose",
];
const OTHER_PLAYERS: &[&str] = &[
    "active-player",
    "activator",
    "an-opponent",
    "each-affected-objects-controller",
    "each-opponent",
    "its-owner",
    "not-you",
    "opponent",
    "owner",
    "that-player",
    "their",
];
/// Effects whose unprinted creator or recipient is the controller.
const IMPLICIT_WHO: &[&str] = &["create-token", "move-zone", "put-counters"];
const INTRINSIC_PAYMENTS: &[&str] = &[
    "blight",
    "choice",
    "collect-evidence",
    "forage",
    "waterbend",
];
/// Actions that move an object to another zone (CR 400.7).
const ZONE_MOVES: &[&str] = &[
    "destroy",
    "discard",
    "exile",
    "move-zone",
    "phase-out",
    "put-into-graveyard",
    "put-on-library",
    "return-to-hand",
    "sacrifice",
    "shuffle-into-library",
];
/// Instructions after which a named object is a new object.
const NEW_OBJECT_MOVES: &[&str] = &[
    "discard",
    "exile",
    "move-zone",
    "phase-out",
    "put-into-graveyard",
    "put-on-library",
    "put-onto-battlefield",
    "return",
    "return-to-battlefield",
    "return-to-hand",
    "sacrifice",
    "shuffle-into-library",
];
/// Instructions that bring objects into the block no reference names: a
/// created token, milled, scried or surveilled cards, a keyword action's
/// tokens.
const INTRODUCING: &[&str] = &["create-token", "keyword-action", "mill", "scry", "surveil"];
const LEAVE_TRIGGERS: &[&str] = &[
    "dies",
    "enters-or-dies",
    "enters-or-leaves",
    "leaves",
    "leaves-zone",
    "put-into-graveyard",
    "put-into-zone",
];

#[derive(Clone, Copy, PartialEq)]
enum You {
    Role(&'static str),
    /// A prospective controller this account does not bind.
    Prospective,
}

#[derive(Clone, PartialEq)]
enum Named {
    Source,
    Target(usize),
    /// Named by the trigger event.
    Event,
    Selection,
    Player,
}

struct Walker<'a> {
    kind: &'a str,
    permanent: bool,
    /// The source moves to another zone outside its trigger.
    moved: bool,
    /// The trigger is the source leaving the battlefield.
    left: bool,
    named: Vec<(Named, String)>,
    moved_before: bool,
    /// An instruction introduced an object no reference names.
    introduced: bool,
    /// A cost moved the source.
    source_moved: bool,
    mentioned: bool,
    slots: Vec<String>,
    out: Vec<(String, Value)>,
}

fn moves_source(node: &Node, skip_trigger: bool) -> bool {
    match node {
        Node::Obj(fields) => {
            let moves = ["cost", "effect"]
                .iter()
                .any(|k| node.str(k).is_some_and(|e| ZONE_MOVES.contains(&e)))
                && node.get("what").is_some_and(Node::is_this);
            let leaves = node
                .str("trigger")
                .is_some_and(|t| LEAVE_TRIGGERS.contains(&t))
                && node.get("what").is_some_and(Node::is_this);
            moves
                || leaves
                || fields
                    .iter()
                    .filter(|(k, _)| !(skip_trigger && k == "trigger"))
                    .any(|(_, v)| moves_source(v, false))
        }
        Node::Arr(items) => items.iter().any(|item| moves_source(item, false)),
        _ => false,
    }
}

/// CR 608.2c-d: "If you do"/"If you don't" refers to the one optional
/// instruction of the preceding sentence.
fn decisions_linked(node: &Node) -> bool {
    match node {
        Node::Obj(fields) => fields.iter().all(|(key, value)| {
            let linked = match (key.as_str(), value) {
                ("effects", Node::Arr(sentences))
                    if sentences
                        .iter()
                        .all(|s| matches!(s, Node::Obj(_)) && s.has("steps")) =>
                {
                    sentences.iter().enumerate().all(|(i, sentence)| {
                        let decision = sentence
                            .get("condition")
                            .and_then(|c| c.str("condition"))
                            .is_some_and(|c| matches!(c, "you-do" | "you-dont"));
                        !decision
                            || (i > 0 && {
                                let prior = &sentences[i - 1];
                                let Node::Obj(prior_fields) = prior else {
                                    return false;
                                };
                                let Some(Node::Arr(steps)) = prior.get("steps") else {
                                    return false;
                                };
                                prior_fields.len() == 1
                                    && steps
                                        .iter()
                                        .filter(|s| {
                                            matches!(s.get("optional"), Some(Node::Bool(true)))
                                        })
                                        .count()
                                        == 1
                                    && !steps.iter().any(|s| s.has("decidedBy"))
                            })
                    })
                }
                _ => true,
            };
            linked && decisions_linked(value)
        }),
        Node::Arr(items) => items.iter().all(decisions_linked),
        _ => true,
    }
}

fn controller(you: You) -> Proof<Value> {
    match you {
        You::Role(role) => Ok(json!({"ref": "controller", "role": role})),
        You::Prospective => Err(Decline),
    }
}

/// The block's reference account, sorted by path.
fn refs(ability: &Node, permanent: bool) -> Proof<Vec<Value>> {
    let kind = ability.str("kind").unwrap_or_default();
    let role = match kind {
        "spell" => "spell-controller",
        "static" => "static-controller",
        "activated" | "triggered" | "chapter" | "loyalty" | "keywords" => "ability-controller",
        _ => return Err(Decline),
    };
    let trigger = ability.get("trigger");
    let mut walker = Walker {
        kind,
        permanent,
        moved: moves_source(ability, true),
        left: trigger.is_some_and(|t| {
            t.str("trigger")
                .is_some_and(|t| LEAVE_TRIGGERS.contains(&t))
                && t.get("what").is_some_and(Node::is_this)
        }),
        named: vec![],
        moved_before: false,
        introduced: false,
        source_moved: false,
        mentioned: false,
        slots: vec![],
        out: vec![],
    };
    if !decisions_linked(ability) {
        return Err(Decline);
    }
    walker.walk(ability, "", None, You::Role(role))?;
    // CR 113.10: a granted ability's references belong to its own scope.
    if walker
        .out
        .iter()
        .any(|(path, _)| path.contains("/abilities/"))
    {
        return Err(Decline);
    }
    let mut out = walker.out;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out
        .into_iter()
        .map(|(path, mut entry)| {
            entry["path"] = json!(path);
            entry
        })
        .collect())
}

fn step_of(path: &str) -> Option<&str> {
    static STEP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^/effects/\d+/steps/\d+").unwrap());
    STEP.find(path).map(|m| m.as_str())
}

impl Walker<'_> {
    fn push(&mut self, path: String, entry: Value) {
        self.out.push((path, entry));
    }

    fn target(&mut self, node: &Node) -> Proof<usize> {
        let Some(id) = node.str("selectionId").filter(|id| !id.is_empty()) else {
            return Err(Decline);
        };
        Ok(match self.slots.iter().position(|s| s == id) {
            Some(slot) => slot,
            None => {
                self.slots.push(id.to_owned());
                self.slots.len() - 1
            }
        })
    }

    fn walk(&mut self, node: &Node, path: &str, field: Option<&str>, you: You) -> Proof<()> {
        match node {
            Node::Obj(fields) => self.object(node, fields, path, field, you),
            Node::Arr(items) => {
                for (i, item) in items.iter().enumerate() {
                    self.walk(item, &format!("{path}/{i}"), field, you)?;
                }
                Ok(())
            }
            Node::Str(word) => {
                let field = field.unwrap_or_default();
                if YOUR.contains(&(field, word.as_str())) {
                    let you = controller(you)?;
                    self.push(path.to_owned(), json!({"ref": you}));
                } else if field == "owner" && word == "its-owner" && path.ends_with("/to/owner") {
                    // The library or hand of the moved object's owner.
                } else if RELATION_FIELDS.contains(&field) && OTHER_PLAYERS.contains(&word.as_str())
                {
                    return Err(Decline);
                }
                Ok(())
            }
            Node::Bool(true) if field == Some("other") => self.other(path),
            _ => Ok(()),
        }
    }

    fn object(
        &mut self,
        node: &Node,
        fields: &[(String, Node)],
        path: &str,
        field: Option<&str>,
        mut you: You,
    ) -> Proof<()> {
        if !path.is_empty() && node.str("kind").is_some() {
            return Err(Decline);
        }
        if node
            .str("static")
            .is_some_and(|s| PROSPECTIVE_STATICS.contains(&s))
        {
            you = You::Prospective;
        }
        if node.has("bindings")
            || node.has("variableDefinitions")
            || node.str("amount") == Some("x")
        {
            return Err(Decline);
        }
        match node.get("symbols") {
            Some(Node::Arr(symbols))
                if symbols
                    .iter()
                    .any(|s| matches!(s, Node::Str(x) if x == "X")) =>
            {
                return Err(Decline);
            }
            Some(Node::Str(symbols)) if symbols.contains('X') => return Err(Decline),
            _ => {}
        }
        if field == Some("keywords")
            && let Some(keyword) = node.str("keyword")
        {
            let activated = ACTIVATED_OR_TRIGGERED_KEYWORDS.contains(&keyword);
            if !activated
                && (node.has("cost")
                    || node.has("costModifications")
                    || node.has("additionalCosts"))
            {
                return Err(Decline);
            }
            you = You::Role(if activated {
                "ability-controller"
            } else {
                "static-controller"
            });
        }
        // CR 400.7: a moved object is a new object; a source a cost moved
        // is known only by its last known information (CR 608.2h).
        if node.str("cost").is_some_and(|c| ZONE_MOVES.contains(&c))
            && node.get("what").is_some_and(Node::is_this)
        {
            self.source_moved = true;
        }
        if node
            .str("effect")
            .is_some_and(|e| NEW_OBJECT_MOVES.contains(&e))
        {
            self.moved_before = true;
        }
        let in_trigger = path.starts_with("/trigger");
        let reference = node.str("ref");
        if let Some(r) = reference {
            match r {
                "this" | "self" => {
                    let named = if in_trigger {
                        Named::Event
                    } else {
                        Named::Source
                    };
                    self.named.push((named, path.to_owned()));
                    if self.left && !in_trigger {
                        return Err(Decline);
                    }
                    self.push(path.to_owned(), json!({"ref": {"ref": "source"}}));
                }
                "target" => {
                    let slot = self.target(node)?;
                    self.push(
                        path.to_owned(),
                        json!({"ref": {"ref": "target", "slot": slot}}),
                    );
                    let named = if in_trigger {
                        Named::Event
                    } else {
                        Named::Target(slot)
                    };
                    self.named.push((named, path.to_owned()));
                }
                r if EVALUATED_OBJECTS.contains(&r) => {
                    self.push(path.to_owned(), json!({"evaluated": "selection"}));
                    self.named.push((Named::Selection, path.to_owned()));
                }
                "it" | "that"
                    if fields
                        .iter()
                        .all(|(k, _)| matches!(k.as_str(), "ref" | "noun" | "filter")) =>
                {
                    let named = self.antecedent(path)?;
                    self.push(path.to_owned(), json!({"ref": named}));
                }
                _ => return Err(Decline),
            }
        } else if let Some(player) = node.str("player") {
            match player {
                "you" => {
                    let you = controller(you)?;
                    self.push(path.to_owned(), json!({"ref": you}));
                }
                p if TARGET_PLAYERS.contains(&p) => {
                    let slot = self.target(node)?;
                    self.push(
                        path.to_owned(),
                        json!({"ref": {"ref": "target", "slot": slot}}),
                    );
                    self.named.push((Named::Player, path.to_owned()));
                }
                p if EVALUATED_PLAYERS.contains(&p) => {
                    self.push(path.to_owned(), json!({"evaluated": "selection"}));
                }
                _ => return Err(Decline),
            }
        } else if let (Some(to), Some("to")) = (node.str("to"), field) {
            match to {
                "any-target" => {
                    let slot = self.target(node)?;
                    self.push(
                        path.to_owned(),
                        json!({"ref": {"ref": "target", "slot": slot}}),
                    );
                }
                "object" | "player" | "each" => {}
                _ => return Err(Decline),
            }
        }
        // A cost in a condition is paid by the condition's player
        // ("unless any player pays {2}"), chosen as it resolves.
        if field == Some("condition")
            && node.has("cost")
            && node
                .get("who")
                .is_some_and(|who| !matches!(who, Node::Obj(f) if f.len() == 1 && who.str("player") == Some("you")))
        {
            return Err(Decline);
        }
        if let Some(cost) = node.str("cost") {
            if INTRINSIC_PAYMENTS.contains(&cost) {
                return Err(Decline);
            }
            let payer = controller(you)?;
            self.push(format!("{path}/payer"), json!({"ref": payer.clone()}));
            if cost == "mill" || (cost == "discard" && node.str("what") == Some("hand")) {
                self.push(format!("{path}/zone-owner"), json!({"ref": payer}));
            }
            if cost == "tap-self" {
                self.push(format!("{path}/source"), json!({"ref": {"ref": "source"}}));
            }
        }
        let your_turn = matches!(node.str("condition"), Some("your-turn" | "not-your-turn"))
            || node.str("duration") == Some("your-next-turn");
        if your_turn && !node.has("whose") {
            let you = controller(you)?;
            self.push(format!("{path}/whose"), json!({"ref": you}));
        }
        if node
            .str("effect")
            .is_some_and(|e| IMPLICIT_WHO.contains(&e))
            && !node.has("who")
        {
            let you = controller(you)?;
            self.push(format!("{path}/who"), json!({"ref": you}));
        }
        for (key, child) in fields {
            self.walk(child, &format!("{path}/{}", esc(key)), Some(key), you)?;
        }
        if reference.is_some_and(|r| !matches!(r, "this" | "self")) {
            self.mentioned = true;
        }
        // Later pronouns may name what this instruction introduced.
        if node.str("effect").is_some_and(|e| INTRODUCING.contains(&e)) {
            self.introduced = true;
        }
        Ok(())
    }

    /// CR 608.2c: the one object the block named before `path`, as the
    /// direct object of an earlier instruction.
    fn antecedent(&self, path: &str) -> Proof<Value> {
        static DIRECT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^/effects/\d+/steps/\d+/[A-Za-z]+$").unwrap());
        for (named, at) in &self.named {
            if matches!(named, Named::Target(_))
                && (!DIRECT.is_match(at) || step_of(at) == step_of(path))
            {
                return Err(Decline);
            }
        }
        let mut distinct: Vec<&Named> = vec![];
        for (named, _) in &self.named {
            if !distinct.contains(&named) {
                distinct.push(named);
            }
        }
        let source = self.permanent && self.kind != "spell";
        let entry = match distinct.as_slice() {
            [Named::Target(slot)] => json!({"ref": "target", "slot": slot}),
            [Named::Source] if source => json!({"ref": "source"}),
            _ => return Err(Decline),
        };
        if path.contains("/amount")
            || self.left
            || self.moved_before
            || self.introduced
            || (self.source_moved && !path.ends_with("/source"))
            || self.kind == "triggered"
        {
            return Err(Decline);
        }
        Ok(entry)
    }

    /// CR 201.5: "other"/"another" in a permanent's ability excludes the
    /// permanent itself.
    fn other(&mut self, path: &str) -> Proof<()> {
        static INSTRUCTION: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^/effects/(\d+)/(steps/(\d+))?").unwrap());
        static COST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/costs/\d+/").unwrap());
        static SACRIFICED: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^/costs/\d+/what/filter/other$").unwrap());
        if self.kind == "spell"
            || !self.permanent
            || self.mentioned
            || ((self.moved || self.left) && !path.starts_with("/trigger"))
        {
            return Err(Decline);
        }
        if let Some(m) = INSTRUCTION.captures(path)
            && (&m[1] != "0" || m.get(3).is_some_and(|s| s.as_str() != "0"))
        {
            return Err(Decline);
        }
        if COST.is_match(path) && !SACRIFICED.is_match(path) {
            return Err(Decline);
        }
        self.push(path.to_owned(), json!({"ref": {"ref": "source"}}));
        Ok(())
    }
}

/// Clause pieces of `text` at `separator` (followed by a space or the end)
/// outside quotes and parentheses, each with its separator, leading
/// whitespace skipped.
fn clauses(text: &str, separator: char) -> Vec<(usize, usize)> {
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

/// The one outermost `options` array with `count` entries.
fn options_pointer(ability: &Node, count: usize) -> Option<String> {
    fn all(node: &Node, count: usize, path: &str, out: &mut Vec<String>) {
        match node {
            Node::Arr(items) => {
                for (i, item) in items.iter().enumerate() {
                    all(item, count, &format!("{path}/{i}"), out);
                }
            }
            Node::Obj(fields) => {
                for (key, item) in fields {
                    if let ("options", Node::Arr(items)) = (key.as_str(), item)
                        && items.len() == count
                    {
                        out.push(format!("{path}/options"));
                    }
                    all(item, count, &format!("{path}/{}", esc(key)), out);
                }
            }
            _ => {}
        }
    }
    let mut pointers = vec![];
    all(ability, count, "", &mut pointers);
    let outer: Vec<&String> = pointers
        .iter()
        .filter(|p| {
            !pointers
                .iter()
                .any(|o| o != *p && p.starts_with(&format!("{o}/")))
        })
        .collect();
    match outer.as_slice() {
        [one] => Some((*one).clone()),
        _ => None,
    }
}

enum Owner {
    Fields(Vec<String>),
    Bullet,
}

/// The block's span certificate over its printed line.
fn spans(ability: &Node, text: &str) -> Proof<Value> {
    static LIST_TAIL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^ (([^,. ]+, )*(or|and|and/or) |non[a-z-]+[ ,])").unwrap());
    static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(Activate (only|this ability only|no more)|This ability triggers only|This ability costs|Any player may activate|You may activate|It can be activated|Spend only)",
        )
        .unwrap()
    });
    static NUMERALS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[IVX]+(, [IVX]+)* —").unwrap());
    let mut lines = text.split('\n');
    let header = lines.next().unwrap_or_default();
    let Node::Obj(entries) = ability else {
        return Err(Decline);
    };
    let mut segments: Vec<(usize, usize, Vec<String>)> = vec![];
    let mut pos = 0;
    if let Some(label) = ability.str("abilityWord") {
        let opening = format!("{label} — ");
        if ability.has("chapters") || !header.starts_with(&opening) {
            return Err(Decline);
        }
        segments.push((0, opening.len() - 1, vec!["/abilityWord".into()]));
        pos = opening.len();
    } else if !matches!(ability.get("abilityWord"), None | Some(Node::Null)) {
        return Err(Decline);
    }
    let rest: Vec<String> = entries
        .iter()
        .filter(|(k, v)| {
            !matches!(v, Node::Null) && !matches!(k.as_str(), "kind" | "effects" | "abilityWord")
        })
        .map(|(k, _)| format!("/{}", esc(k)))
        .collect();
    let body = &header[pos..];
    let lead = body.len() - body.trim_start().len();
    match ability.get("effects") {
        None | Some(Node::Null) => {
            if !body.trim().is_empty() {
                segments.push((pos + lead, pos + body.trim_end().len(), vec![String::new()]));
            }
        }
        Some(effects) => {
            let Node::Arr(effects) = effects else {
                return Err(Decline);
            };
            let kind = ability.str("kind").unwrap_or_default();
            let mut prefix = 0;
            if kind == "activated" || (kind == "loyalty" && ability.has("cost")) {
                prefix = clauses(body, ':').first().ok_or(Decline)?.1;
            } else if kind == "triggered" {
                let commas: Vec<(usize, usize)> = clauses(body, ',')
                    .into_iter()
                    .filter(|c| !LIST_TAIL.is_match(&body[c.1..]))
                    .collect();
                prefix = commas.first().ok_or(Decline)?.1;
                if ability.has("condition") {
                    if !body[prefix..].trim_start().starts_with("if ") {
                        return Err(Decline);
                    }
                    prefix = commas.iter().find(|c| c.0 >= prefix).ok_or(Decline)?.1;
                }
            } else if kind == "chapter" {
                prefix = NUMERALS.find(body).ok_or(Decline)?.end();
            } else if !rest.is_empty() && kind != "spell" {
                return Err(Decline);
            }
            let sentences: Vec<(usize, usize)> = clauses(&body[prefix..], '.')
                .into_iter()
                .map(|(a, b)| (prefix + a, prefix + b))
                .collect();
            if prefix > 0 {
                if rest.is_empty() {
                    return Err(Decline);
                }
                segments.push((pos + lead, pos + prefix, rest.clone()));
            }
            // Folded clauses complete an earlier sentence's field.
            let mut folded: Vec<(usize, usize, Vec<String>)> = vec![];
            let mut kept: Vec<(usize, usize)> = vec![];
            for (a, b) in sentences {
                let sentence = &body[a..b];
                if !kept.is_empty() && sentence.starts_with("Spend this mana only") {
                    folded.push((a, b, vec![format!("/effects/{}", kept.len() - 1)]));
                } else if !kept.is_empty()
                    && matches!(
                        sentence,
                        "It can't be regenerated." | "They can't be regenerated."
                    )
                {
                    let i = kept.len() - 1;
                    let forbidden: Vec<usize> = match effects.get(i).and_then(|e| e.get("steps")) {
                        Some(Node::Arr(steps)) => steps
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| {
                                matches!(s.get("regenerationForbidden"), Some(Node::Bool(true)))
                            })
                            .map(|(j, _)| j)
                            .collect(),
                        _ => vec![],
                    };
                    let [j] = forbidden.as_slice() else {
                        return Err(Decline);
                    };
                    folded.push((
                        a,
                        b,
                        vec![format!("/effects/{i}/steps/{j}/regenerationForbidden")],
                    ));
                } else {
                    kept.push((a, b));
                }
            }
            let mut n = kept.len();
            let mut limits = vec![];
            while n > effects.len() && LIMIT.is_match(&body[kept[n - 1].0..kept[n - 1].1]) {
                limits.insert(0, kept[n - 1]);
                n -= 1;
            }
            if n != effects.len()
                || (!limits.is_empty() && rest.is_empty())
                || (prefix == 0 && !rest.is_empty() && limits.is_empty())
            {
                return Err(Decline);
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
    if !options.is_empty() {
        if options
            .iter()
            .any(|l| !(l.starts_with("• ") || l.starts_with("+ ")))
        {
            return Err(Decline);
        }
        let pointer = options_pointer(ability, options.len()).ok_or(Decline)?;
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
    let segments: Vec<Value> = out
        .into_iter()
        .map(|(start, end, owner)| match owner {
            Owner::Fields(fields) => json!({"start": start, "end": end, "fields": fields}),
            Owner::Bullet => json!({"start": start, "end": end, "trivia": "bullet"}),
        })
        .collect();
    Ok(json!({"certificate": {"bytes": text.len(), "segments": segments}}))
}

/// Every field name a claimed block may carry.
const FIELDS: &[&str] = &[
    "a",
    "abilities",
    "abilityKind",
    "action",
    "additional",
    "all",
    "allOf",
    "allowance",
    "among",
    "amount",
    "anyOf",
    "atLeast",
    "attackers",
    "attribute",
    "b",
    "before",
    "blockers",
    "blocking",
    "by",
    "capacity",
    "cardTypes",
    "caster",
    "change",
    "chapters",
    "characteristic",
    "chosenBy",
    "cls",
    "color",
    "colorOnly",
    "colorless",
    "colors",
    "combat",
    "comparison",
    "condition",
    "conditionKind",
    "conditionPosition",
    "conditions",
    "control",
    "controlledBy",
    "controller",
    "cost",
    "costModifications",
    "costs",
    "count",
    "counter",
    "counterConstraints",
    "defender",
    "defenders",
    "direction",
    "duration",
    "during",
    "effect",
    "effects",
    "event",
    "events",
    "exactly",
    "extremum",
    "factors",
    "family",
    "filter",
    "forEach",
    "frequency",
    "from",
    "gained",
    "grouping",
    "in",
    "inAddition",
    "keyword",
    "keywords",
    "kind",
    "limit",
    "mana",
    "max",
    "maximum",
    "min",
    "mode",
    "modifier",
    "modifiers",
    "monocolored",
    "multicolored",
    "multiplier",
    "nextOnly",
    "nonColors",
    "nonSubtypes",
    "nonSupertypes",
    "nonToken",
    "nonTypes",
    "occurrence",
    "of",
    "on",
    "op",
    "operation",
    "optional",
    "options",
    "orPlayer",
    "ordinal",
    "other",
    "otherThan",
    "own",
    "owner",
    "per",
    "period",
    "permanent",
    "permission",
    "phase",
    "player",
    "position",
    "power",
    "predefined",
    "pretend",
    "pretense",
    "properties",
    "property",
    "random",
    "ref",
    "refs",
    "regenerationForbidden",
    "relation",
    "removal",
    "restriction",
    "restrictions",
    "round",
    "rule",
    "scope",
    "sign",
    "source",
    "spec",
    "spells",
    "stat",
    "static",
    "status",
    "steps",
    "subtypes",
    "supertypes",
    "tapped",
    "targets",
    "timing",
    "to",
    "token",
    "toughness",
    "trigger",
    "turn",
    "type",
    "types",
    "upTo",
    "use",
    "uses",
    "value",
    "what",
    "who",
    "whose",
    "withAbility",
    "withoutAbility",
    "withoutDying",
    "zone",
];

/// Every value a claimed block may give each named field (booleans as
/// `true`/`false`); a field absent here admits no string or boolean value.
const VALUES: &[(&str, &[&str])] = &[
    ("abilityKind", &["activated", "triggered"]),
    (
        "action",
        &[
            "attack",
            "attack-or-block",
            "be-blocked",
            "be-countered",
            "block",
            "cast",
            "investigate",
            "populate",
            "proliferate",
        ],
    ),
    ("all", &["true"]),
    (
        "amount",
        &[
            "attribute",
            "attribute-extremum",
            "attribute-sum",
            "count",
            "counter-count",
            "distinct-count",
            "fixed",
            "half",
            "life-total",
            "mana-symbols",
            "minus",
            "plus",
            "product",
            "starting-life-total",
            "twice",
        ],
    ),
    ("attribute", &["mana-value", "power", "toughness"]),
    ("before", &["declare-attackers"]),
    ("characteristic", &["basic-land-type", "card-type", "color"]),
    ("cls", &["ability", "card", "permanent", "spell", "token"]),
    ("colorOnly", &["false", "true"]),
    ("colorless", &["false", "true"]),
    ("combat", &["true"]),
    (
        "condition",
        &[
            "all-of",
            "any-of",
            "cards-in-hand",
            "cast-count",
            "compare",
            "control",
            "control-count",
            "count",
            "life-total",
            "not",
            "not-your-turn",
            "pays",
            "remains",
            "status",
            "you-do",
            "you-dont",
            "your-turn",
        ],
    ),
    ("conditionKind", &["if", "unless"]),
    ("conditionPosition", &["after"]),
    ("control", &["you"]),
    ("controller", &["you"]),
    (
        "cost",
        &[
            "discard",
            "exile",
            "mana",
            "pay-life",
            "remove-counters",
            "sacrifice",
            "tap-objects",
            "tap-self",
        ],
    ),
    ("defender", &["object", "player"]),
    ("direction", &["increase", "reduce"]),
    (
        "duration",
        &["as-long-as", "end-of-turn", "this-turn", "your-next-turn"],
    ),
    ("during", &["this-turn", "your"]),
    (
        "effect",
        &[
            "add-mana",
            "additional-land-plays",
            "become",
            "cant",
            "combat-rule",
            "counter",
            "create-delayed-trigger",
            "create-token",
            "damage",
            "destroy",
            "discard",
            "draw",
            "exile",
            "fight",
            "gain-abilities",
            "gain-control",
            "gain-life",
            "get-counters",
            "keyword-action",
            "lose-life",
            "mill",
            "modal",
            "move-zone",
            "pay-cost",
            "pump",
            "put-counters",
            "regenerate",
            "return-to-hand",
            "sacrifice",
            "scry",
            "set-pt",
            "simultaneous",
            "surveil",
            "tap",
            "transform",
            "untap",
        ],
    ),
    ("event", &["discard", "draw", "exile", "mill"]),
    ("extremum", &["maximum"]),
    ("family", &["creature", "land"]),
    ("frequency", &["each-combat"]),
    ("from", &["battlefield"]),
    ("gained", &["keyword"]),
    ("grouping", &["one-or-more"]),
    ("inAddition", &["types"]),
    (
        "keyword",
        &[
            "affinity",
            "afflict",
            "afterlife",
            "annihilator",
            "battle cry",
            "bushido",
            "changeling",
            "convoke",
            "crew",
            "cycling",
            "deathtouch",
            "defender",
            "delve",
            "dethrone",
            "double strike",
            "echo",
            "enchant",
            "encore",
            "exalted",
            "fear",
            "first strike",
            "flanking",
            "flash",
            "flying",
            "haste",
            "hexproof",
            "horsemanship",
            "improvise",
            "indestructible",
            "intimidate",
            "landwalk",
            "lifelink",
            "melee",
            "menace",
            "mentor",
            "myriad",
            "protection",
            "prowess",
            "rampage",
            "reach",
            "retrace",
            "shadow",
            "shroud",
            "skulk",
            "soulshift",
            "training",
            "trample",
            "typecycling",
            "unearth",
            "vigilance",
        ],
    ),
    (
        "kind",
        &[
            "activated",
            "chapter",
            "keywords",
            "loyalty",
            "spell",
            "static",
            "triggered",
        ],
    ),
    (
        "mana",
        &[
            "any-color",
            "any-one-color",
            "choice",
            "combination",
            "commander-color",
            "could-produce",
            "fixed",
        ],
    ),
    ("maximum", &["unlimited"]),
    ("mode", &["exclude", "only"]),
    (
        "modifier",
        &[
            "abilities",
            "base-pt",
            "cant",
            "colors",
            "combat-rule",
            "lose-abilities",
            "pt",
            "types",
        ],
    ),
    ("monocolored", &["true"]),
    ("multicolored", &["true"]),
    ("nextOnly", &["true"]),
    ("nonToken", &["true"]),
    ("occurrence", &["next"]),
    ("of", &["affected-creature"]),
    ("op", &["eq", "ge", "gt", "le", "lt"]),
    ("operation", &["add", "increase", "none", "reduce", "set"]),
    ("optional", &["true"]),
    ("options", &["colors"]),
    ("orPlayer", &["true"]),
    ("other", &["true"]),
    ("own", &["you"]),
    (
        "owner",
        &["all-opponents", "all-players", "any", "its-owner", "your"],
    ),
    ("per", &["player"]),
    ("period", &["turn"]),
    ("permanent", &["true"]),
    (
        "phase",
        &[
            "combat",
            "draw-step",
            "end-step",
            "postcombat-main",
            "precombat-main",
            "second-main",
            "upkeep",
        ],
    ),
    (
        "player",
        &[
            "a-player",
            "an-opponent",
            "controller",
            "each-opponent",
            "each-player",
            "owner",
            "target-opponent",
            "target-player",
            "you",
        ],
    ),
    ("position", &["bottom", "top"]),
    ("predefined", &["Clue", "Food", "Gold", "Treasure"]),
    ("pretend", &["lacks-keyword"]),
    ("property", &["mana-value", "power", "toughness"]),
    ("random", &["true"]),
    (
        "ref",
        &[
            "all",
            "commander",
            "each",
            "filter",
            "it",
            "self",
            "target",
            "that",
            "this",
            "zone-cards",
        ],
    ),
    ("regenerationForbidden", &["true"]),
    ("relation", &["event-result"]),
    ("removal", &["all"]),
    (
        "restriction",
        &[
            "activation-limit",
            "all-of",
            "condition",
            "once-each-turn",
            "only",
            "sorcery",
            "timing",
        ],
    ),
    ("round", &["up"]),
    (
        "rule",
        &[
            "as-though",
            "attack-requirement",
            "attack-restriction",
            "block-capacity",
            "blocker-count",
            "blocker-filter",
            "blocking-filter",
            "damage-assignment-value",
            "maximum-hand-size",
        ],
    ),
    ("scope", &["all-colors", "color", "this-way"]),
    ("stat", &["both", "power", "toughness"]),
    (
        "static",
        &[
            "additional-land-plays",
            "cant",
            "cda-pt",
            "cda-types",
            "combat-rule",
            "conditional",
            "cost-modification",
            "enters-tapped",
            "enters-with-counters",
            "group",
            "modify",
            "must-attack",
            "play-permission",
            "player-rule",
        ],
    ),
    ("status", &["attacking", "blocking", "tapped", "untapped"]),
    ("tapped", &["true"]),
    ("targets", &["delayed-ability", "enclosing-ability"]),
    ("timing", &["as-though-flash"]),
    (
        "to",
        &["any", "any-target", "each", "object", "player", "your"],
    ),
    (
        "trigger",
        &[
            "any-of",
            "attacks",
            "attacks-and-isnt-blocked",
            "becomes-blocked",
            "becomes-tapped",
            "becomes-target",
            "blocks",
            "cast",
            "cycle",
            "deals-damage",
            "dies",
            "discards",
            "draws",
            "enters",
            "gains-life",
            "is-dealt-damage",
            "leaves",
            "phase",
            "put-into-graveyard",
            "sacrifices",
        ],
    ),
    ("turn", &["your"]),
    ("upTo", &["true"]),
    ("use", &["activate", "cast"]),
    ("what", &["hand"]),
    ("whose", &["each-player", "your"]),
    (
        "withAbility",
        &[
            "defender",
            "flying",
            "horsemanship",
            "islandwalk",
            "menace",
            "reach",
        ],
    ),
    ("withoutAbility", &["flying"]),
    ("withoutDying", &["true"]),
    ("zone", &["battlefield", "graveyard", "hand", "library"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    const SOULS_ATTENDANT: &str = include_str!(
        "../../../../tests/fixtures/phase1-r5/045a9d3d-c20d-427f-a77b-0bffc6f55526.json"
    );
    const DAWNBRINGER_CLERIC: &str = include_str!(
        "../../../../tests/fixtures/phase1-r5/0146f430-da82-48d3-a576-c2b05101797f.json"
    );
    const VAMPIRE_HOUNDS: &str = include_str!(
        "../../../../tests/fixtures/phase1-r5/0184d74b-e9aa-4b5a-8db0-b15cecbc17fb.json"
    );
    const SCAVENGING_OOZE: &str = include_str!(
        "../../../../tests/fixtures/phase1-r5/1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67.json"
    );

    /// The record's first block, in archive order, and its printed line.
    fn block(raw: &str) -> (Node, String) {
        let record: Node = serde_json::from_str(raw).unwrap();
        let Some(Node::Arr(faces)) = record.get("faces") else {
            panic!("faces")
        };
        let result = faces[0].get("result").unwrap();
        let (Some(Node::Arr(abilities)), Some(Node::Arr(lines))) =
            (result.get("abilities"), result.get("lines"))
        else {
            panic!("blocks")
        };
        let mut abilities = abilities.iter();
        let ability = abilities.next().unwrap();
        let text = lines[0].str("text").unwrap().to_owned();
        (serde_json::from_str(&json_text(ability)).unwrap(), text)
    }

    fn json_text(node: &Node) -> String {
        match node {
            Node::Null => "null".into(),
            Node::Bool(b) => b.to_string(),
            Node::Number => "1".into(),
            Node::Str(s) => Value::from(s.as_str()).to_string(),
            Node::Arr(items) => format!(
                "[{}]",
                items.iter().map(json_text).collect::<Vec<_>>().join(",")
            ),
            Node::Obj(fields) => format!(
                "{{{}}}",
                fields
                    .iter()
                    .map(|(k, v)| format!("{}:{}", Value::from(k.as_str()), json_text(v)))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }

    fn archived(raw: &str) -> Value {
        serde_json::from_str::<Value>(raw).unwrap()["resolution"]["faces"][0]["blocks"][0].clone()
    }

    fn proved(ability: &Node, text: &str, permanent: bool) -> Proof<Value> {
        Ok(json!({
            "refs": refs(ability, permanent)?,
            "steps": steps(ability),
            "spans": spans(ability, text)?,
            "engineFeatures": [],
            "residuals": [],
        }))
    }

    /// CR 109.5, 201.5, 602.1, 603.1, 608.2c, 700.2: an "another" trigger
    /// filter, modal bullets with targets, and a discard cost each prove
    /// exactly the archived account of their block.
    #[test]
    fn printed_blocks_prove_their_archived_account() {
        for raw in [SOULS_ATTENDANT, DAWNBRINGER_CLERIC, VAMPIRE_HOUNDS] {
            let (ability, text) = block(raw);
            assert!(admitted(&ability, None));
            assert_eq!(proved(&ability, &text, true).unwrap(), archived(raw));
        }
    }

    #[test]
    fn unproved_shapes_decline() {
        // CR 110.4: "another" in a nonpermanent's ability names no source.
        let (attendant, text) = block(SOULS_ATTENDANT);
        assert!(refs(&attendant, false).is_err());
        // CR 400.7: "it" after an exile names a new object.
        let (ooze, ooze_text) = block(SCAVENGING_OOZE);
        assert!(refs(&ooze, true).is_err());
        assert!(spans(&ooze, &ooze_text).is_ok());
        // A field outside the vocabulary.
        let unknown =
            SOULS_ATTENDANT.replace(r#""optional":true"#, r#""optional":true,"unvocabulary":1"#);
        assert!(!admitted(&block(&unknown).0, None));
        // A sentence the AST does not carry, and a missing modal bullet.
        assert!(spans(&attendant, &format!("{text} Draw a card.")).is_err());
        let (cleric, cleric_text) = block(DAWNBRINGER_CLERIC);
        let (shortened, _) = cleric_text.rsplit_once('\n').unwrap();
        assert!(spans(&cleric, shortened).is_err());
        // CR 608.2c-d: "If you do" after a sentence with two optional steps.
        let two_optional: Node = serde_json::from_str(
            r#"{"kind": "spell", "effects": [
                {"steps": [{"effect": "draw", "optional": true}, {"effect": "discard", "optional": true}]},
                {"steps": [{"effect": "draw"}], "condition": {"condition": "you-do"}}]}"#,
        )
        .unwrap();
        assert!(refs(&two_optional, false).is_err());
        let one_optional: Node = serde_json::from_str(
            r#"{"kind": "spell", "effects": [
                {"steps": [{"effect": "draw", "optional": true}]},
                {"steps": [{"effect": "draw"}], "condition": {"condition": "you-do"}}]}"#,
        )
        .unwrap();
        assert!(refs(&one_optional, false).is_ok());
        // A pronoun after a created token, or after a cost moved the
        // source, names no earlier object (CR 400.7, 608.2c).
        let after_token: Node = serde_json::from_str(
            r#"{"kind": "spell", "effects": [
                {"steps": [{"effect": "tap", "what": {"ref": "target", "selectionId": "t"}}]},
                {"steps": [{"effect": "create-token"}]},
                {"steps": [{"effect": "pump", "what": {"ref": "it"}}]}]}"#,
        )
        .unwrap();
        assert!(refs(&after_token, false).is_err());
        let without_token: Node = serde_json::from_str(
            r#"{"kind": "spell", "effects": [
                {"steps": [{"effect": "tap", "what": {"ref": "target", "selectionId": "t"}}]},
                {"steps": [{"effect": "pump", "what": {"ref": "it"}}]}]}"#,
        )
        .unwrap();
        assert!(refs(&without_token, false).is_ok());
        let sacrificed: Node = serde_json::from_str(
            r#"{"kind": "activated", "costs": [{"cost": "sacrifice", "what": {"ref": "this"}}],
                "effects": [{"steps": [{"effect": "pump", "what": {"ref": "it"}}]}]}"#,
        )
        .unwrap();
        assert!(refs(&sacrificed, true).is_err());
        let fanatic: Node = serde_json::from_str(
            r#"{"kind": "activated", "costs": [{"cost": "sacrifice", "what": {"ref": "this"}}],
                "effects": [{"steps": [{"effect": "damage", "source": {"ref": "it"}}]}]}"#,
        )
        .unwrap();
        assert!(refs(&fanatic, true).is_ok());
        // CR 113.10: a granted ability's references are its own.
        let granted: Node = serde_json::from_str(
            r#"{"kind": "static", "static": "grant", "abilities": [{"cost": "tap-self"}]}"#,
        )
        .unwrap();
        assert!(refs(&granted, true).is_err());
    }
}
