//! AST tree walk, path predicates, scalar choice evidence and reference constructors.
use super::*;

pub(super) use mtg_contracts::kir::EventObjectRole;

/// A choice an instruction makes: its block, step and category.
#[derive(Clone)]
pub(super) struct Choice {
    pub(super) block: usize,
    pub(super) step: String,
    pub(super) category: String,
}

/// CR 607.2d, 614.12: the choices "as this enters" abilities and triggered
/// abilities that only choose make, which the face's other abilities name as
/// "the chosen" value. A static group's
/// sentences ("This land enters tapped. As it enters, choose a color") are
/// one block, so an "as this enters" member is an entry block too.
pub(super) fn kept_choices(abilities: &[ast::Ability]) -> Vec<Choice> {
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
        // CR 607.1: a departure trigger can refer to the player
        // affected by this permanent's arrival.
        if let ast::Ability::Triggered(triggered) = ability
            && printed_events::one(Some(&triggered.trigger)).is_some_and(|event| {
                event.act == ast::HappenedAct::Enters
                    && matches!(
                        event.what.as_deref().and_then(super::super::events::object),
                        Some(ast::ObjectRef::This(_))
                    )
            })
        {
            ability.visit_operands(|path, node| {
                if let ast::AbilityNode::Player(ast::PlayerRef::TargetPlayer(_)) = node
                    && let Some(step) = path.strip_suffix("/who")
                {
                    choices.push(Choice {
                        block,
                        step: step.to_owned(),
                        category: "affected-player".into(),
                    });
                }
            });
        }
        if match ability {
            ast::Ability::Static(ability) => entry(&ability.effect),
            ast::Ability::Triggered(ability) => crate::rules::kept_by_trigger(ability).is_some(),
            _ => false,
        } {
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

/// "The chosen" value a carrier names (CR 607.2d).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum NamedChoice<'a> {
    /// The chosen type, of whichever type category the choice made.
    Type,
    /// The chosen value of one category.
    Value(Option<&'a str>),
}

/// Whether "the chosen" value names a choice of `category`.
pub(super) fn names_choice(chosen: NamedChoice<'_>, category: &str) -> bool {
    match chosen {
        NamedChoice::Type => category.ends_with("type"),
        NamedChoice::Value(named) => named == Some(category),
    }
}

/// "Choose a player", "choose target opponent": whom "the chosen player"
/// names.
fn chooses_player(effect: &ast::Effect) -> bool {
    match effect {
        ast::Effect::ChooseObject(choice) => {
            matches!(
                choice.what.as_ref(),
                ast::ConditionTargetsTarget::PlayerRef(_)
            )
        }
        ast::Effect::DeclareTarget(target) => {
            matches!(
                target.what.as_ref(),
                ast::ConditionTargetsTarget::PlayerRef(_)
            )
        }
        _ => false,
    }
}

/// The typed facts a block's archived strings establish: each instruction
/// that chooses a value (CR 607.2d) with its category, each "the chosen"
/// carrier, and each mana cost or production that prints `{X}`.
pub(super) struct ScalarEvidence<'a> {
    pub(super) made: BTreeMap<String, &'a str>,
    pub(super) named: BTreeMap<String, NamedChoice<'a>>,
    pub(super) x_symbols: BTreeSet<String>,
}

impl<'a> ScalarEvidence<'a> {
    pub(super) fn new(ability: &'a ast::Ability) -> Self {
        let mut choosers = BTreeSet::new();
        let mut made = BTreeMap::new();
        ability.visit_operands(|path, node| {
            let ast::AbilityNode::Effect(effect) = node else {
                return;
            };
            if effect.tag() == "choose-value" {
                choosers.insert(path.to_owned());
            } else if chooses_player(effect) {
                made.insert(path.to_owned(), "player");
            }
        });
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
                    NamedChoice::Type
                } else {
                    NamedChoice::Value(categories.get(&path).copied())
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
pub(super) fn source_nouns(
    paths: &AbilityPaths<'_>,
    type_line: &str,
    permanent: bool,
) -> Proof<()> {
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
            // CR 702.103b, 611.2c: a permanent becomes an Aura or a creature.
            || (matches!(noun, "permanent" | "creature" | "aura") && permanent)
            || words().any(|word| word.eq_ignore_ascii_case(noun));
        if !names {
            return Err(no("ref:source-noun"));
        }
    }
    Ok(())
}

/// CR 113.10: `path` is inside an ability a static grants in quotes.
pub(super) fn in_quoted(path: &str) -> bool {
    path.match_indices("/ability")
        .map(|(at, found)| &path[..at + found.len()])
        .filter(|prefix| path[prefix.len()..].is_empty() || path[prefix.len()..].starts_with('/'))
        .any(quoted_at)
}

/// CR 110.4: a permanent card's main types (before its subtypes).
pub(super) fn permanent(type_line: &str) -> bool {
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
pub(super) fn aura(type_line: &str) -> bool {
    type_line
        .split('—')
        .nth(1)
        .is_some_and(|subtypes| subtypes.split_whitespace().any(|word| word == "Aura"))
}

/// CR 113.10: an ability a static grants in quotes.
pub(super) fn quoted_at(path: &str) -> bool {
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
pub(super) fn ability_node(node: ast::AbilityNode<'_>) -> Option<bool> {
    use ast::{Ability, AbilityNode};
    match node {
        AbilityNode::Ability(ability) => Some(matches!(
            ability,
            Ability::Activated(_)
                | Ability::AdditionalCost(_)
                | Ability::CaseSolve(_)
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
pub(super) fn enters_replacement(effect: &ast::StaticEffect) -> bool {
    matches!(
        effect,
        ast::StaticEffect::AsEnters(_)
            | ast::StaticEffect::EntersPrepared(_)
            | ast::StaticEffect::EntersTapped(_)
            | ast::StaticEffect::EntersWithAbilities(_)
            | ast::StaticEffect::EntersWithCounterChoice(_)
            | ast::StaticEffect::EntersWithCounters(_)
            | ast::StaticEffect::EntryChoice(_)
            | ast::StaticEffect::EntryCopy(_)
    )
}

pub(super) fn source() -> ResolvedRef {
    ResolvedRef::Source(Box::new(ResolvedRefSource {}))
}

pub(super) fn target_ref(slot: i64) -> ResolvedRef {
    ResolvedRef::Target(Box::new(ResolvedRefTarget { slot }))
}

pub(super) fn event_object(role: EventObjectRole) -> ResolvedRef {
    ResolvedRef::EventObject(Box::new(ResolvedRefEventObject {
        role: crate::resolution::object_role_label(role).into(),
    }))
}

/// CR 603.12: the permanent sacrificed as a created trigger's event.
pub(super) fn paid_event() -> ResolvedRef {
    ResolvedRef::EventObject(Box::new(ResolvedRefEventObject {
        role: resolution::PAID.into(),
    }))
}

pub(super) fn event_members(role: EventObjectRole) -> ResolvedRef {
    ResolvedRef::Past(Past::Event {
        role: resolution::object_role_label(role).into(),
    })
}

pub(super) fn event_player_ref(role: &str) -> ResolvedRef {
    ResolvedRef::EventPlayer(Box::new(ResolvedRefEventPlayer { role: role.into() }))
}

pub(super) fn kernel_player_ref(role: mtg_contracts::kir::EventPlayerRole) -> ResolvedRef {
    event_player_ref(resolution::player_role_label(role))
}

pub(super) fn controller(role: You) -> ResolvedRef {
    ResolvedRef::Controller(Box::new(ResolvedRefController { role }))
}

/// The printed number of the objects an instruction names: `Some(true)` for
/// one ("a land", "up to one", "one of them"), `Some(false)` for a group
/// ("all creatures", "up to two", "the rest"), `None` where the text does not fix it.
pub(super) fn printed_number(object: &ast::ObjectRef) -> Option<bool> {
    match object {
        ast::ObjectRef::All(_) | ast::ObjectRef::Rest(_) => Some(false),
        ast::ObjectRef::Filter(chosen) => fixed_one(&chosen.count),
        ast::ObjectRef::FromPool(chosen) => fixed_one(&chosen.count),
        ast::ObjectRef::Target(target) => fixed_one(&target.count),
        ast::ObjectRef::AnyTarget(target) => {
            (target.count.as_deref()).map_or(Some(true), fixed_one)
        }
        _ => None,
    }
}

/// Whether a printed count is one, when the text fixes it.
fn fixed_one(count: &ast::Amount) -> Option<bool> {
    match count {
        ast::Amount::Fixed(fixed) => Some(fixed.value == 1),
        _ => None,
    }
}

pub(super) fn bound_var(id: &str) -> ResolvedRef {
    ResolvedRef::BoundVar(Box::new(ResolvedRefBoundVar { id: id.into() }))
}

pub(super) fn announced_x() -> ResolvedRef {
    ResolvedRef::AnnouncedX(Box::new(ResolvedRefAnnouncedX {}))
}

pub(super) fn reference_entry(path: String, reference: ResolvedRef) -> RefEntry {
    RefEntry::Ref(Box::new(RefEntryRef {
        path,
        scope: None,
        r#ref: Box::new(reference),
    }))
}

pub(super) fn path_and_scope(entry: &mut RefEntry) -> (&mut String, &mut Option<String>) {
    match entry {
        RefEntry::Ref(row) => (&mut row.path, &mut row.scope),
        RefEntry::Derived(row) => (&mut row.path, &mut row.scope),
        RefEntry::Evaluated(row) => (&mut row.path, &mut row.scope),
    }
}

/// Root the instruction and binding paths a reference names at its grant.
pub(super) fn reroot(reference: &mut ResolvedRef, at: &str) {
    let path = match reference {
        ResolvedRef::Past(past) => past.path_mut(),
        ResolvedRef::BoundVar(binding) => Some(&mut binding.id),
        _ => None,
    };
    if let Some(path) = path {
        path.insert_str(0, at);
    }
}

/// The block's typed walk in field order: each object's path, the field it
/// fills and its members (its archived words and its member objects), and
/// the typed nodes at each path.
pub(super) struct Tree<'a> {
    pub(super) objects: Vec<Object<'a>>,
    pub(super) at: BTreeMap<String, usize>,
    pub(super) nodes: BTreeMap<String, Vec<ast::AbilityNode<'a>>>,
}

pub(super) struct Object<'a> {
    pub(super) path: String,
    pub(super) field: Option<String>,
    pub(super) members: Vec<Member<'a>>,
}

pub(super) enum Member<'a> {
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
pub(super) fn holder(path: &str) -> Option<(&str, &str)> {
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
    pub(super) fn new(ability: &'a ast::Ability, omit: Option<&str>) -> Self {
        Self::new_omitting(
            ability,
            &omit.map(str::to_owned).into_iter().collect::<Vec<_>>(),
        )
    }

    pub(super) fn new_omitting(ability: &'a ast::Ability, omit: &[String]) -> Self {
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

    pub(super) fn nodes(&self, path: &str) -> impl Iterator<Item = ast::AbilityNode<'a>> + '_ {
        self.nodes.get(path).into_iter().flatten().copied()
    }

    /// The word an object prints as its own `name` field.
    pub(super) fn word(&self, object: usize, name: &str) -> Option<&'a str> {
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

/// The instruction list and (sentence, step) position of a step path.
pub(super) fn step_position(path: &str) -> Option<(&str, (u32, u32))> {
    let (list, rest) = path.rsplit_once("/effects/")?;
    let (sentence, step) = rest.split_once("/steps/")?;
    Some((list, (sentence.parse().ok()?, step.parse().ok()?)))
}

/// The block's first instruction, or the first member of it.
pub(super) fn first_instruction(step: &str) -> bool {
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
pub(super) fn direct(path: &str) -> bool {
    let Some(step) = step_of(path) else {
        return false;
    };
    let rest = &path[step.len()..];
    rest == "/to/ref" || rest.strip_prefix('/').is_some_and(letters)
}

/// CR 400.7: an instruction acts on the object at `path`, not reading its
/// facts. A damage source performs the instruction (CR 113.7a).
pub(super) fn acts_on(path: &str) -> bool {
    direct(path) && !path.ends_with("/source")
}

/// An instruction's own operand, also of an instruction a delayed trigger
/// of this block makes.
pub(super) fn operand(path: &str) -> bool {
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

pub(super) fn letters(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphabetic())
}

/// CR 700.2, 706.3a–b: a mode or a die result has its own list of
/// instructions. Results from a different row cannot be antecedents.
pub(super) fn instruction_scope(path: &str) -> (&str, &str) {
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
pub(super) fn in_scope(at: &str, path: &str) -> bool {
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

/// CR 603.2: the innermost trigger alternative (`…/events/N`, or
/// `…/things/N` of a list one event names) holding `path`.
pub(super) fn alternative(path: &str) -> Option<&str> {
    let start = (path.rfind("/events/"))
        .max(path.rfind("/things/"))
        .filter(|_| path.starts_with("/trigger/"))?
        + 8;
    let end = path[start..].find('/').map_or(path.len(), |at| start + at);
    Some(&path[..end])
}

/// Whether `path` is a mention in the trigger event. CR 603.2: the objects
/// and players a "while" gate names are what its condition checks, as an
/// intervening "if"'s are (CR 603.4), not objects of the event.
pub(super) fn event_mention(path: &str) -> bool {
    path.starts_with("/trigger") && !path.contains("/of/whileTrue/")
}

/// Whether `path` lies in an instruction after the step at `step`: a later
/// sentence, or a later step of its sentence. Within one mode the order is
/// the mode's own sentences' (CR 700.2, 608.2c).
pub(super) fn after(step: &str, path: &str) -> bool {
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
/// step that groups instructions. The instructions a static ability's
/// replacement performs instead are sentences too (CR 614.1a).
pub(super) fn step_of(path: &str) -> Option<&str> {
    let replaced = |path| str::split_once(path, "/replacement/replace/effects/");
    let sentences = match path.strip_prefix("/effect/") {
        Some(replacement) => replaced(replacement)?.1,
        None => path.strip_prefix("/effects/")?,
    };
    let (_, sentence) = index(sentences)?;
    let (_, mut rest) = index(sentence.strip_prefix("/steps/")?)?;
    while let Some((_, member)) = rest.strip_prefix("/steps/").and_then(index) {
        rest = member;
    }
    Some(&path[..path.len() - rest.len()])
}

/// The step before `step` in its own sentence's step list.
pub(super) fn previous_step(step: &str) -> Option<String> {
    let (list, index) = step.rsplit_once("/steps/")?;
    let index: usize = index.parse().ok()?;
    Some(format!("{list}/steps/{}", index.checked_sub(1)?))
}

/// The list index that starts `path`, and the rest of the path.
pub(super) fn index(path: &str) -> Option<(usize, &str)> {
    let end = path
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(path.len());
    Some((path[..end].parse().ok()?, &path[end..]))
}
