// Generate the typed instruction walk from the pinned Rust decoder. Keeping
// this pass separate preserves the archive's printed decoder fingerprint.
import fs from "node:fs";

const directory = new URL("../packages/game-engine/crates/oracle-ast/src/", import.meta.url);
const source = fs.readFileSync(new URL("generated.rs", directory), "utf8");
const output = new URL("steps.rs", directory);

interface StepField {
  key: string;
  field: string;
  type: string;
}

interface StepVariant {
  variant: string;
  type: string | undefined;
  tag: string | undefined;
}

// Instruction lists and their operands can be nested through a recursive
// graph (for example, a token can grant a triggered ability). Visit the
// fields that can reach a node, using the keys of the archive decoder.
function renderSteps(structs: Map<string, StepField[]>, unions: Map<string, StepVariant[]>): string {
  const triggerModifiers = unions.get("Trigger")?.map(({ variant, type }) => {
    const payload = type?.match(/^Box<(\w+)>$/)?.[1];
    const fields = payload && structs.get(payload);
    for (const [field, expected] of [
      ["during", "Option<TurnOwner>"],
      ["occurrence", "Option<Box<TriggerAnyOfOccurrence>>"],
      ["grouping", "Option<LitOneOrMore>"],
    ]) {
      if (!fields || fields.find(member => member.field === field)?.type !== expected) {
        throw new Error(`Trigger::${variant} is missing the common ${field} field`);
      }
    }
    return `            Self::${variant}(t) => take(&mut t.during, &mut t.occurrence, &mut t.grouping, fold_grouping),`;
  });
  if (!triggerModifiers?.length) throw new Error("missing Trigger variants");
  const names = [...structs.keys(), ...unions.keys()];
  const dependencies = (type: string | undefined) => type?.match(/\b(?:[A-Z]\w*|i64)\b/g) ?? [];
  const isSteps = ({ key, type }: StepField) => key === "steps" && type === "Vec<Effect>";
  const nodes = new Map([
    ["Ability", "Ability"],
    ["Sentence", "Sentence"],
    ["Condition", "Condition"],
    ["Cost", "Cost"],
    ["Trigger", "Trigger"],
    ["Effect", "Effect"],
    ["ObjectRef", "Object"],
    ["ObjectFilter", "Filter"],
    ["TriggerCastWhatObjectFilter", "CastFilter"],
    ["StaticEffectCastRestrictionWhat", "CastRestrictionObject"],
    ["StaticEffectCommanderPregameChoiceWhat", "PregameChoiceObject"],
    ["StaticEffectPaymentRestrictionWhat", "PaymentRestrictionObject"],
    ["UnanimousChoiceDamageSource", "UnanimousChoiceSource"],
    ["AmountLifeLostOnEntryWhat", "EntryObject"],
    ["EffectGainAbilitiesWhatRecipient", "AbilityRecipient"],
    ["EffectGrantCastKeywordWhat", "CastKeywordRecipient"],
    ["PlayerRef", "Player"],
    ["PlayerFilter", "PlayerFilter"],
    ["VoteChoicesPlayers", "VotePlayers"],
    ["DamageTarget", "DamageTarget"],
    ["ObjectFilterZoneChangeHistoryFromZoneRefOwner", "ZoneOwner"],
  ]);
  // A single step's antecedent and X facts need these operands. The ability
  // walk keeps its existing node stream for the block's account evidence.
  const operandNodes = new Map([
    ["Amount", "Amount"],
    ["KeywordInstanceAmount", "KeywordAmount"],
    ["AbilityLoyaltyCostAmount", "LoyaltyCostAmount"],
    ["GainedAbility", "GainedAbility"],
    ["ObjectFilterOtherThan", "OtherThan"],
    ["ObjectRefTargetedBySource", "TargetedBySource"],
    ["AmountTargetCountOf", "TargetCountOf"],
    ["AmountTimesCastWhat", "TimesCastWhat"],
    ["EffectPutCountersOfCountersRef", "CountersRef"],
    ["CascadeExiledCards", "CascadeExiledCards"],
    ["TextReplacement", "TextReplacement"],
    ["StaticEffect", "StaticEffect"],
    ["ConditionProposedSpellMatchesTriggerManaValueTriggerSpell", "TriggerSpell"],
  ]);
  // Integer literals used by the printed clause proof. The mixed number/X
  // unions reach i64 through their Number variants.
  const numericEnums = new Map<string, readonly (readonly [string, number])[]>([
    ["SignedAmountSign", [["N1", 1], ["Minus1", -1]]],
    ["AbilityLoyaltyCostSign", [["N0", 0], ["N1", 1], ["Minus1", -1]]],
  ]);
  const counterSpecs = new Set([
    "CounterSpec",
    "ObjectFilterCounterConstraintsItemCounterCounterSpec",
    "EffectDoubleCountersCounterCounterSpec",
  ]);
  // Literal discriminants are stripped from the payload by the decoder.
  // Emit their clause at the discriminant's archive path.
  const clauseTags = new Map<string, [string, string]>([
    ["EffectOptionalGroup", ["effect", "May"]],
    ["EffectGrantPlayPermission", ["effect", "May"]],
    ["EffectAdditionalLandPlays", ["effect", "May"]],
    ["StaticEffectAdditionalLandPlays", ["static", "May"]],
    ["StaticEffectEntryChoice", ["static", "May"]],
    ["StaticEffectMustAttack", ["static", "Condition"]],
    ["EffectCreateReplacement", ["effect", "Would"]],
    ["StaticEffectReplacement", ["static", "Would"]],
    ["DurationAsLongAs", ["duration", "Duration"]],
    ["EffectGrantPlayPermissionDurationAsLongAs", ["duration", "Duration"]],
    ["CombatRuleAttackRequirement", ["rule", "Condition"]],
    ["CombatRuleBlockRequirement", ["rule", "Condition"]],
    ["CombatRuleBlockedRequirement", ["rule", "Condition"]],
    ["PlayerCombatRuleAttackRequirement", ["rule", "Condition"]],
  ]);
  function printedMembers(name: string, fields: StepField[]): string[] {
    const tags = clauseTags.get(name);
    const clause = (key: string, fact: string) =>
      `walk.clause(path, "${key}", PrintedClause::${fact});`;
    const result = tags ? [clause(tags[0], tags[1])] : [];
    if (name === "Sentence") result.push('walk.fact(path, PrintedCarrier::Sentence);');
    if (name === "CostTapSelf") result.push('walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Tap));');
    if (name === "EffectGetCounters") result.push(
      'if self.counter.r#type == "energy" { walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Energy(&self.count))); }'
    );
    if (name === "EffectSelfReplacement") result.push('walk.fact(path, PrintedCarrier::Replacement);');
    const conditionKind = fields.find(field => field.key === "conditionKind");
    for (const { key, field, type } of fields) {
      const child = `self.${field}`;
      const present = type.startsWith("Option<") ? `${child}.is_some()` : "";
      if (key === "symbols") {
        if (type !== "Vec<String>") throw new Error(`${name}: unsupported symbol carrier ${type}`);
        result.push(`walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Mana(&${child})));`);
      }
      if (key === "options") {
        if (type.startsWith("Vec<")) {
          result.push(`walk.member(path, "options", PrintedCarrier::Options(${child}.len()));`);
        } else if (type.startsWith("Option<Vec<")) {
          result.push(`if let Some(options) = &${child} { walk.member(path, "options", PrintedCarrier::Options(options.len())); }`);
        } else if (type.startsWith("(")) {
          const arity = type.split(", ").length;
          result.push(`walk.member(path, "options", PrintedCarrier::Options(${arity}));`);
        } else if (type === "Box<ManaProductionCombinationOptions>") {
          result.push(`if let ManaProductionCombinationOptions::Array(options) = &*${child} { walk.member(path, "options", PrintedCarrier::Options(options.len())); }`);
        } else {
          throw new Error(`${name}: unsupported options ${type}`);
        }
      }
      if (key === "riders" || key === "token" || key === "regenerationForbidden" ||
          (key === "abilities" && name.startsWith("TokenSpec"))) {
        const write = `walk.member(path, ${JSON.stringify(key)}, PrintedCarrier::Field);`;
        result.push(present ? `if ${present} { ${write} }` : write);
      }
      const onlyIf = (predicate: string, fact: string) => {
        const write = clause(key, fact);
        result.push(predicate ? `if walk.printed.is_some() && ${predicate} { ${write} }` : write);
      };
      const trueFlag = type === "True" ? "" : type === "Option<True>" ? present
        : type === "bool" ? child : type === "Option<bool>" ? `${child} == Some(true)` : undefined;
      if (key === "optional" && trueFlag !== undefined) onlyIf(trueFlag, "May");
      if (key === "upTo" && trueFlag !== undefined) onlyIf(trueFlag, "Limit");
      if (key === "allowRepeat" || key === "permission") onlyIf(present, "May");
      if (key === "countered") onlyIf(present, "Condition");
      if (key === "conditionalCount") {
        onlyIf(present, "May");
        onlyIf(present, "Condition");
      }
      if (key === "conditionKind") {
        if (type === "Option<LitIf>") {
          onlyIf(present, "Condition");
        } else if (type === "Option<SentenceConditionKind>") {
          onlyIf(`${child} == Some(SentenceConditionKind::If)`, "Condition");
          onlyIf(`${child} == Some(SentenceConditionKind::Unless)`, "Unless");
        } else {
          throw new Error(`${name}: unsupported condition kind ${type}`);
        }
      }
      if (key === "condition" && (type === "Box<Condition>" || type === "Option<Box<Condition>>") && tags?.[0] !== "duration")
        onlyIf([present, conditionKind && `self.${conditionKind.field}.is_none()`].filter(Boolean).join(" && "), "Condition");
      if (key === "declined" && type === "Box<StaticEffectEntryChoiceDeclined>")
        onlyIf("", "Condition");
      if (key === "eventScope" && type === "Box<DamagePreventionEventScope>")
        onlyIf(`${child}.sources == DamagePreventionEventScopeSources::Each && ${child}.recipients == DamagePreventionEventScopeSources::Each`, "Would");
    }
    return result;
  }
  const clauses = new Map<string, string[]>();
  for (const [name, fields] of structs) {
    const members = printedMembers(name, fields);
    if (members.length) clauses.set(name, members);
  }
  for (const name of clauseTags.keys()) {
    if (!clauses.has(name)) throw new Error(`${name}: missing printed-clause carrier`);
  }
  const closure = (seeds: Iterable<string>) => {
    const reachable = new Set(seeds);
    const reaches = (type: string | undefined) => dependencies(type).some(name => reachable.has(name));
    let previousSize = -1;
    while (previousSize !== reachable.size) {
      previousSize = reachable.size;
      for (const [name, fields] of structs)
        if (fields.some(field => isSteps(field) || reaches(field.type))) reachable.add(name);
      for (const [name, variants] of unions)
        if (variants.some(variant => reaches(variant.type))) reachable.add(name);
    }
    return reachable;
  };
  const stepTypes = closure([]);
  const abilityTypes = closure(nodes.keys());
  const operandTypes = closure([...nodes.keys(), ...operandNodes.keys()]);
  const canVisit = closure([...operandTypes, "i64", "Int", ...counterSpecs, ...numericEnums.keys(), ...clauses.keys()]);
  const visits = (type: string | undefined) => dependencies(type).some(name => canVisit.has(name));

  const reachable = new Set<string>();
  function include(name: string): void {
    if (!canVisit.has(name) || reachable.has(name)) return;
    reachable.add(name);
    for (const member of structs.get(name) ?? unions.get(name) ?? []) {
      if (!("key" in member && isSteps(member))) dependencies(member.type).forEach(include);
    }
  }
  include("Ability");
  include("Effect");
  if (!reachable.has("Ability") || !reachable.has("Effect")) throw new Error("missing ability step lists");

  const visitType = (type: string) => {
    const tuple = type.match(/^\(([^(),]+, [^(),]+(?:, [^(),]+)?)\)$/);
    if (tuple && tuple[1].split(", ").every(visits)) return;
    if (!/^(?:(?:Vec|Box|Option)<)*(?:[A-Z]\w*|i64|Int<-?\d+>)>*$/.test(type))
      throw new Error(`unsupported step visitor field ${type}`);
  };
  const visit = "fn visit<'a>(&'a self, path: &mut String, walk: &mut Walk<'_, 'a>)";
  const emit = (name: string, body: string) => {
    const kind = nodes.get(name);
    const operand = operandNodes.get(name);
    const abilityType = abilityTypes.has(name);
    const prune = !operandTypes.has(name) ? "        if walk.printed.is_none() { return; }"
      : !abilityType ? "        if !walk.operands { return; }"
      : stepTypes.has(name) ? "" : "        if walk.steps_only { return; }";
    const node = kind ?? operand;
    const call = node ? `walk.node(path, AbilityNode::${node}(self));` : "";
    const observe = operand && abilityType ? `        if walk.operands { ${call} }` : call && `        ${call}`;
    const facts = clauses.get(name)?.map(fact => `        ${fact}`).join("\n");
    const content = [prune, observe, facts, body].filter(Boolean).join("\n");
    return `impl Visit for ${name} {\n    ${visit} {\n${content}\n    }\n}`;
  };
  const impls = names.filter(name => reachable.has(name)).map(name => {
    if (counterSpecs.has(name)) {
      return emit(name, '        visit_counter_numbers(&self.r#type, path, walk);');
    }
    const numeric = numericEnums.get(name);
    if (numeric) {
      if (unions.get(name)?.map(({ variant }) => variant).join() !== numeric.map(([variant]) => variant).join())
        throw new Error(`${name}: printed integer cases differ from decoder`);
      const arms = numeric.map(([variant, value]) => `            Self::${variant} => ${value},`);
      return emit(name, `        walk.number(path, match self {\n${arms.join("\n")}\n        });`);
    }
    const fields = structs.get(name);
    if (fields) {
      return emit(name, fields.filter(field => isSteps(field) || visits(field.type)).map(field => {
        visitType(field.type);
        if (field.key === "steps" && !isSteps(field))
          throw new Error(`${name}: unsupported instruction list ${field.type}`);
        const key = JSON.stringify(field.key.replaceAll("~", "~0").replaceAll("/", "~1"));
        const child = `self.${field.field}`;
        const call = isSteps(field) ? `visit_list(&${child}, path, walk)` : `${child}.visit(path, walk)`;
        const visit = `at(path, ${key}, |path| ${call});`;
        return dependencies(field.type).some(type => operandTypes.has(type)) || isSteps(field)
          ? `        ${visit}` : `        if walk.printed.is_some() { ${visit} }`;
      }).join("\n"));
    }
    const variants = unions.get(name)!;
    const children = variants.filter(variant => visits(variant.type));
    if (children.length === 1 && children.length !== variants.length) {
      const { variant, type } = children[0];
      visitType(type!);
      return emit(name, `        if let Self::${variant}(member) = self {\n            member.visit(path, walk);\n        }`);
    }
    const arms = children.map(({ variant, type }) => {
      visitType(type!);
      return `            Self::${variant}(member) => member.visit(path, walk),`;
    });
    if (arms.length === 0) return emit(name, "");
    if (arms.length !== variants.length) arms.push("            _ => {}");
    return emit(name, `        match self {\n${arms.join("\n")}\n        }`);
  });
  const tags = unions.get("Effect")!.map(({ variant, tag }) => {
    if (!tag) throw new Error(`Effect::${variant} has no archived effect tag`);
    return `            Self::${variant}(${tag.startsWith('"') ? "_" : "member"}) => ${tag},`;
  });

  const headers = unions.get("Ability")!.map(({ variant, type }) => {
    const payload = type?.match(/^Box<(\w+)>$/)?.[1];
    const fields = payload && structs.get(payload);
    if (!fields) throw new Error(`Ability::${variant}: expected a struct payload`);
    const members = fields.map(({ key, field, type }) => {
      const push = `fields.push(${JSON.stringify(key)});`;
      return type.startsWith("Option<") ? `if member.${field}.is_some() { ${push} }` : push;
    });
    const label = fields.find(({ key }) => key === "abilityWord");
    if (label && label.type !== "Option<String>") throw new Error(`Ability::${variant}: invalid ability word`);
    const sentences = fields.find(({ key }) => key === "effects");
    if (sentences && sentences.type !== "Vec<Sentence>") throw new Error(`Ability::${variant}: invalid sentences`);
    const bound = fields.some(({ type }) => type.startsWith("Option<")) || sentences;
    return [
      `            Self::${variant}(${bound ? "member" : "_"}) => {`,
      ...members.map(member => `                ${member}`),
      `                (${label ? "member.ability_word.as_deref()" : "None"}, ${sentences ? "Some(member.effects.as_slice())" : "None"})`,
      "            }",
    ].join("\n");
  });

  return `// @generated by scripts/generate-rust-step-visitor.ts; do not edit.
use super::generated::*;
use super::Int;
use std::fmt::{Display, Write as _};

/// A typed node and its archive path in an ability or effect.
#[derive(Clone, Copy)]
pub enum AbilityNode<'a> {
    Ability(&'a Ability),
    Sentence(&'a Sentence),
    Condition(&'a Condition),
    Cost(&'a Cost),
    Trigger(&'a Trigger),
    /// A direct member of a step list, visited before the list's descendants.
    Step(&'a Effect),
    Effect(&'a Effect),
    Object(&'a ObjectRef),
    Filter(&'a ObjectFilter),
    CastFilter(&'a TriggerCastWhatObjectFilter),
    CastRestrictionObject(&'a StaticEffectCastRestrictionWhat),
    PregameChoiceObject(&'a StaticEffectCommanderPregameChoiceWhat),
    PaymentRestrictionObject(&'a StaticEffectPaymentRestrictionWhat),
    UnanimousChoiceSource(&'a UnanimousChoiceDamageSource),
    EntryObject(&'a AmountLifeLostOnEntryWhat),
    AbilityRecipient(&'a EffectGainAbilitiesWhatRecipient),
    CastKeywordRecipient(&'a EffectGrantCastKeywordWhat),
    Player(&'a PlayerRef),
    PlayerFilter(&'a PlayerFilter),
    VotePlayers(&'a VoteChoicesPlayers),
    DamageTarget(&'a DamageTarget),
    ZoneOwner(&'a ObjectFilterZoneChangeHistoryFromZoneRefOwner),
${[...operandNodes].map(([type, node]) => `    ${node}(&'a ${type}),`).join("\n")}
}

/// A word or phrase whose semantic carrier is certified at an archive path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintedClause {
    May,
    Condition,
    Unless,
    Limit,
    Duration,
    Would,
}

#[derive(Clone, Copy)]
pub enum PrintedCarrier<'a> {
    Number(i64),
    Clause(PrintedClause),
    Symbol(PrintedSymbol<'a>),
    /// A self-replacement whose original may print in a different clause.
    Replacement,
    Options(usize),
    Sentence,
    /// A member that can own a folded printed clause.
    Field,
}

/// Symbols read by a typed block member (CR 107.4, 107.5, 107.14).
#[derive(Clone, Copy)]
pub enum PrintedSymbol<'a> {
    Mana(&'a [String]),
    Tap,
    Energy(&'a Amount),
}

/// The top-level AST members that a printed ability block must cover.
pub struct PrintedBlock<'a> {
    pub ability_word: Option<&'a str>,
    pub effects: Option<&'a [Sentence]>,
    pub fields: Vec<&'static str>,
}

impl Ability {
    /// The printed top-level fields, excluding the ability discriminant.
    pub fn printed_block(&self) -> PrintedBlock<'_> {
        let mut fields = Vec::new();
        let (ability_word, effects) = match self {
${headers.join("\n")}
        };
        PrintedBlock { ability_word, effects, fields }
    }

    /// Visit typed instructions and operands at their block-relative paths.
    pub fn visit_nodes<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: false, node: &mut node, printed: None });
    }

    /// Visit every instruction in a typed step list at its block-relative path.
    /// A list records all its direct members before visiting their children.
    pub fn visit_steps<'a>(&'a self, mut step: impl FnMut(&str, &'a Effect)) {
        let mut visitor = |path: &str, node| {
            if let AbilityNode::Step(effect) = node {
                step(path, effect);
            }
        };
        self.visit(&mut String::new(), &mut Walk { steps_only: true, operands: false, node: &mut visitor, printed: None });
    }

    /// Visit every typed node, operands included, at its block-relative path.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, node: &mut node, printed: None });
    }

    /// Visit typed printed-clause carriers and integers at their archive paths.
    pub fn visit_printed<'a>(&'a self, mut fact: impl FnMut(&str, PrintedCarrier<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, node: &mut |_, _| {}, printed: Some(&mut fact) });
    }
}

impl Effect {
    /// Visit an instruction and its nested operands at their step-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, node: &mut node, printed: None });
    }

    /// The archive spelling of this instruction's discriminant.
    pub fn tag(&self) -> &'static str {
        match self {
${tags.join("\n")}
        }
    }
}

trait Visit {
    ${visit};
}

type PrintedVisitor<'f, 'a> = &'f mut dyn FnMut(&str, PrintedCarrier<'a>);

struct Walk<'f, 'a> {
    steps_only: bool,
    operands: bool,
    node: &'f mut dyn FnMut(&str, AbilityNode<'a>),
    printed: Option<PrintedVisitor<'f, 'a>>,
}

impl<'a> Walk<'_, 'a> {
    fn node(&mut self, path: &str, node: AbilityNode<'a>) {
        if !self.steps_only || matches!(node, AbilityNode::Step(_)) {
            (self.node)(path, node);
        }
    }

    fn fact(&mut self, path: &str, fact: PrintedCarrier<'a>) {
        if let Some(visit) = &mut self.printed {
            visit(path, fact);
        }
    }

    fn member(&mut self, path: &mut String, field: &str, fact: PrintedCarrier<'a>) {
        if let Some(visit) = &mut self.printed {
            at(path, field, |path| visit(path, fact));
        }
    }

    fn number(&mut self, path: &str, number: i64) {
        self.fact(path, PrintedCarrier::Number(number));
    }

    fn clause(&mut self, path: &mut String, field: &str, clause: PrintedClause) {
        self.member(path, field, PrintedCarrier::Clause(clause));
    }
}

fn at(path: &mut String, segment: impl Display, f: impl FnOnce(&mut String)) {
    let end = path.len();
    write!(path, "/{segment}").expect("writing to String");
    f(path);
    path.truncate(end);
}

// A power/toughness counter's two signed components (CR 122.1a) are
// numeric spellings. Lowering still decides which counter kinds it admits.
fn visit_counter_numbers(kind: &str, path: &mut String, walk: &mut Walk<'_, '_>) {
    if let Some((power, toughness)) = kind.split_once('/')
        && power.starts_with(['+', '-'])
        && toughness.starts_with(['+', '-'])
        && let (Ok(power), Ok(toughness)) = (power.parse::<i64>(), toughness.parse::<i64>())
    {
        at(path, "type", |path| {
            walk.number(path, power);
            walk.number(path, toughness);
        });
    }
}

impl<T: Visit> Visit for Box<T> {
    ${visit} {
        (**self).visit(path, walk);
    }
}

impl<T: Visit> Visit for Option<T> {
    ${visit} {
        if let Some(child) = self {
            child.visit(path, walk);
        }
    }
}

impl<T: Visit> Visit for Vec<T> {
    ${visit} {
        for (index, child) in self.iter().enumerate() {
            at(path, index, |path| child.visit(path, walk));
        }
    }
}

impl Visit for i64 {
    ${visit} {
        walk.number(path, *self);
    }
}

impl<const N: i64> Visit for Int<N> {
    ${visit} {
        walk.number(path, N);
    }
}

impl<A: Visit, B: Visit> Visit for (A, B) {
    ${visit} {
        at(path, 0, |path| self.0.visit(path, walk));
        at(path, 1, |path| self.1.visit(path, walk));
    }
}

impl<A: Visit, B: Visit, C: Visit> Visit for (A, B, C) {
    ${visit} {
        at(path, 0, |path| self.0.visit(path, walk));
        at(path, 1, |path| self.1.visit(path, walk));
        at(path, 2, |path| self.2.visit(path, walk));
    }
}

fn visit_list<'a>(list: &'a [Effect], path: &mut String, walk: &mut Walk<'_, 'a>) {
    for (index, effect) in list.iter().enumerate() {
        at(path, index, |path| walk.node(path, AbilityNode::Step(effect)));
    }
    for (index, effect) in list.iter().enumerate() {
        at(path, index, |path| effect.visit(path, walk));
    }
}

${impls.join("\n\n")}

/// Root event modifiers consumed before dispatching the base trigger.
#[derive(Default)]
pub struct TriggerModifiers {
    pub during: Option<TurnOwner>,
    pub occurrence: Option<Box<TriggerAnyOfOccurrence>>,
    pub grouped: bool,
}

impl Trigger {
    /// Move the turn window and ordinal out of this trigger. Move grouping
    /// only when the caller is proving it equivalent to a per-object event.
    /// Child triggers retain their own modifiers.
    pub fn take_modifiers(&mut self, fold_grouping: bool) -> TriggerModifiers {
        fn take(
            during: &mut Option<TurnOwner>,
            occurrence: &mut Option<Box<TriggerAnyOfOccurrence>>,
            grouping: &mut Option<LitOneOrMore>,
            fold_grouping: bool,
        ) -> TriggerModifiers {
            TriggerModifiers {
                during: during.take(),
                occurrence: occurrence.take(),
                grouped: fold_grouping && grouping.take().is_some(),
            }
        }
        match self {
${triggerModifiers.join("\n")}
        }
    }
}
`;
}

// The decoder generator emits one field or variant per line. Its serde
// renames and its Effect encoder settle the archive spellings of paths and tags.
const structs = new Map<string, StepField[]>();
const unions = new Map<string, StepVariant[]>();
const literals = new Map<string, Set<string>>();
for (const [, kind, name, body] of source.matchAll(/^pub (struct|enum) (\w+) \{\n([\s\S]*?)^\}/gm)) {
  let rename: string | undefined;
  const fields: StepField[] = [];
  const variants: StepVariant[] = [];
  const names = new Set<string>();
  for (const line of body.trimEnd().split("\n")) {
    if (!line) continue;
    const renamed = line.match(/^    #\[serde\(rename = (".*")\)\]$/);
    if (renamed) {
      rename = JSON.parse(renamed[1]) as string;
    } else if (/^    #\[serde\(skip_serializing_if = /.test(line)) {
      continue;
    } else if (kind === "struct") {
      const field = line.match(/^    pub (\S+): (.+),$/);
      if (!field) throw new Error(`${name}: unrecognized field ${line}`);
      fields.push({ key: rename ?? field[1].replace(/^r#/, ""), field: field[1], type: field[2] });
      rename = undefined;
    } else {
      const variant = line.match(/^    (\w+)(?:\((.+)\))?,$/);
      if (!variant) throw new Error(`${name}: unrecognized variant ${line}`);
      variants.push({ variant: variant[1], type: variant[2], tag: undefined });
      if (rename) names.add(rename);
      rename = undefined;
    }
  }
  if (kind === "struct") structs.set(name, fields);
  else {
    unions.set(name, variants);
    if (names.size) literals.set(name, names);
  }
}

const encoder = source.match(/^impl Serialize for Effect \{\n[\s\S]+?^\}/m);
if (!encoder) throw new Error("missing Effect encoder");
const tags = new Map([...encoder[0].matchAll(/Effect::(\w+)\(member\) => tagged\(member, &\[.*?\("effect", ("(?:[^"\\]|\\.)*")\)/g)]
  .map(([, variant, encodedTag]) => [variant, JSON.parse(encodedTag) as string]));
for (const variant of unions.get("Effect") ?? []) {
  variant.tag = tags.get(variant.variant);
  if (variant.tag) continue;
  const payload = variant.type?.match(/^Box<(\w+)>$/)?.[1];
  const field = payload && structs.get(payload)?.find(field => field.key === "effect");
  const choices = field && literals.get(field.type);
  if (!choices?.size) throw new Error(`missing Effect::${variant.variant} discriminant`);
  variant.tag = choices.size === 1 ? JSON.stringify([...choices][0]) : "member.effect.as_str()";
}

const steps = renderSteps(structs, unions);
if (process.argv.includes("--check")) {
  if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== steps) {
    console.error("oracle-ast/src/steps.rs is stale; run: node scripts/generate-rust-step-visitor.ts");
    process.exitCode = 1;
  }
} else {
  fs.writeFileSync(output, steps);
}
