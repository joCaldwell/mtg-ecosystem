// Generate the typed instruction walk from the pinned Rust decoder. Keeping
// this pass separate preserves the archive's printed decoder fingerprint.
import fs from "node:fs";
import path from "node:path";

const dirIdx = process.argv.indexOf("--dir");
const dirArg = dirIdx >= 0 ? process.argv[dirIdx + 1] : undefined;
if (process.argv.includes("--check") && !dirArg) process.exit(0);
const directory = dirArg ? path.resolve(dirArg) : new URL("../packages/game-engine/crates/oracle-ast/src/", import.meta.url);
const source = fs.readFileSync(typeof directory === "string" ? path.join(directory, "generated.rs") : new URL("generated.rs", directory), "utf8");
const output = typeof directory === "string" ? path.join(directory, "steps.rs") : new URL("steps.rs", directory);

interface StepField {
  key: string;
  field: string;
  type: string;
}

interface StepVariant {
  variant: string;
  type: string | undefined;
  tag: string | undefined;
  /// The archived serialization: a string, a tagged object or the payload's own.
  encoding?: { spelling: string } | { number: true } | { pairs: [string, unknown][] } | { untagged: true };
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
    ["EffectGainAbilitiesWhatRecipient", "AbilityRecipient"],
    ["EffectGrantCastKeywordWhat", "CastKeywordRecipient"],
    ["PlayerRef", "Player"],
    ["PlayerFilter", "PlayerFilter"],
    ["VoteChoicesPlayers", "VotePlayers"],
    ["DamageTarget", "DamageTarget"],
    ["ZoneRefOwner", "ZoneOwner"],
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
    ["HappenedThingObjectWhat", "HappenedObject"],
    ["EffectPutCountersOfCountersThoseCounters", "CountersRef"],
    ["CascadeExiledCards", "CascadeExiledCards"],
    ["TextReplacement", "TextReplacement"],
    ["StaticEffect", "StaticEffect"],
    ["ConditionProposedSpellMatchesTriggerManaValueTriggerSpell", "TriggerSpell"],
  ]);
  // The block account's scoped walk reads these carriers' typed variants.
  // Only the tree walk observes them, so the other walks keep their streams.
  const treeNodes = new Map([
    ["KeywordInstance", "Keyword"],
    ["CounterSpec", "Counter"],
    ["Duration", "Duration"],
    ["EffectGrantPlayPermissionDuration", "PermissionDuration"],
    ["CardPlayInstructionAlternativeCost", "PlayCost"],
    ["CostModificationScope", "CostScope"],
    ["ConditionPlayerComparisonThan", "ComparedPlayer"],
    ["ManaSpendingRiderEntryEffect", "RiderEntry"],
    ["AbilityCaseSolvedAbility", "SolvedAbility"],
    ["AbilityAnchorWordsOptionsItemAbility", "AnchorAbility"],
    ["StaticAbility", "StaticAbility"],
    ["TriggeredAbility", "TriggeredAbility"],
  ]);
  // Integer literals used by the printed clause proof. The mixed number/X
  // unions reach i64 through their Number variants.
  const numericEnums = new Map<string, readonly (readonly [string, number])[]>([
    ["SignedAmountSign", [["N1", 1], ["Minus1", -1]]],
    ["AbilityLoyaltyCostSign", [["N0", 0], ["N1", 1], ["Minus1", -1]]],
  ]);
  // Every spelling of `CounterSpec`: the decoder names one inside a union after the first field that holds it.
  const counterSpecs = new Set([...structs.keys()].filter(name => name.endsWith("CounterSpec")));
  // Literal discriminants are stripped from the payload by the decoder.
  // Emit their clause at the discriminant's archive path.
  // A play permission's "may" is carried once, by its `permission` field.
  const clauseTags = new Map<string, [string, string]>([
    ["EffectOptionalGroup", ["effect", "May"]],
    ["EffectAdditionalLandPlays", ["effect", "May"]],
    ["StaticEffectAdditionalLandPlays", ["static", "May"]],
    ["StaticEffectEntryChoice", ["static", "May"]],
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
    if (name === "CostUntapSelf") result.push('walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Untap));');
    if (name === "ManaProductionScaledSymbol") result.push(
      'walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::OneMana(&self.symbol)));'
    );
    if (name === "CostEnergy") result.push(
      'walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Energy(&self.amount)));'
    );
    if (name === "EffectGetCounters") result.push(
      'if self.counter.r#type == "energy" { walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Energy(&self.count))); }'
    );
    // CR 106.6, 107.3: "costs that contain {X}" prints its one symbol.
    if (name === "ManaSpendingUsePayCostContaining") result.push(
      'walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::OneMana(self.symbol.as_str())));'
    );
    // CR 106.12a: "is tapped for {C}" prints its one symbol.
    if (name === "TriggerTapsForMana") result.push(
      'if let Some(symbol) = self.producing { walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::OneMana(symbol.as_str()))); }'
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
      if (key === "manaCostContains") {
        if (type !== "Option<Vec<String>>") throw new Error(`${name}: unsupported symbol carrier ${type}`);
        result.push(`if let Some(symbols) = &${child} { walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Mana(symbols))); }`);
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
          // CR 106.1a: each listed symbol is printed once.
          result.push(`if let ManaProductionCombinationOptions::Array(options) = &*${child} { walk.member(path, "options", PrintedCarrier::Options(options.len())); walk.fact(path, PrintedCarrier::Symbol(PrintedSymbol::Mana(options))); }`);
        } else {
          throw new Error(`${name}: unsupported options ${type}`);
        }
      }
      if (key === "riders" || key === "token" || key === "regenerationForbidden" || key === "keptUntil" ||
          (key === "costDefinition" && name === "GainedAbilityKeyword") ||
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
      // CR 609.4: a chooser makes this assignment optional.
      if (name === "CombatRuleAssignAsUnblocked" && key === "chooser") onlyIf(present, "May");
      if (key === "upTo" && trueFlag !== undefined) onlyIf(trueFlag, "Limit");
      if (key === "allowRepeat" || key === "permission") onlyIf(present, "May");
      if (key === "countered") onlyIf(present, "Condition");
      // CR 707.9f: an entry counter's "if it's a creature".
      if (key === "entrantType" || key === "entrant") onlyIf(present, "Condition");
      // The nested condition already carries the printed "if".
      if (key === "conditionalCount") onlyIf(present, "May");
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
      // CR 611.3a: a prohibition's window prints its "during" condition.
      if (key === "when" && type === "Option<Box<ProhibitionWindow>>") onlyIf(present, "Condition");
      if (key === "declined" && type === "Box<StaticEffectEntryChoiceDeclined>")
        onlyIf("", "Condition");
      // CR 615.10: a per-event prevention prints "if ... would"; either
      // per-event scope makes it one.
      if (key === "eventScope" && type === "Box<DamagePreventionEventScope>")
        onlyIf(`(${child}.sources == DamagePreventionEventScopeSources::Each || ${child}.recipients == DamagePreventionEventScopeSources::Each)`, "Would");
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
  // Unions whose archive value can be a bare string, and the fields and
  // tags that spell a reference operand or a scalar player relation.
  const baseType = (type: string) => type.replace(/^(?:(?:Option|Box)<)+/, "").replace(/>+$/, "");
  const spelled = new Set<string>();
  for (let size = -1; size !== spelled.size;) {
    size = spelled.size;
    for (const [name, variants] of unions)
      if (variants.some(({ type, encoding }) => encoding && ("spelling" in encoding ||
          ("untagged" in encoding && type && !type.startsWith("Vec<") &&
            (baseType(type) === "String" || spelled.has(baseType(type)))))))
        spelled.add(name);
  }
  const spells = (type: string) => !type.startsWith("Vec<") && !type.startsWith("(") &&
    (baseType(type) === "String" || spelled.has(baseType(type)));
  const listItem = (type: string) => type.match(/^(?:Option<)?Vec<(\w+)>>?$/)?.[1];
  const scalars = new Map<string, string[]>();
  // A struct's spelled fields, emitted at their own place in field order.
  const fieldScalars = new Map<string, Map<string, string>>();
  const spellingTypes = new Set<string>();
  const needSpelling = (type: string) => {
    const name = baseType(type);
    if (name === "String" || spellingTypes.has(name)) return;
    spellingTypes.add(name);
    for (const { type, encoding } of unions.get(name)!)
      if (type && encoding && "untagged" in encoding && spells(type)) needSpelling(type);
  };
  const member = (key: string) => JSON.stringify(key.replaceAll("~", "~0").replaceAll("/", "~1"));
  for (const [name, fields] of structs) {
    const facts = new Map(fields.flatMap(({ key, field, type }): [string, string][] => {
      if (spells(type)) {
        needSpelling(type);
        return [[key, `        if let Some(value) = self.${field}.spelling() { at(path, ${member(key)}, |path| walk.scalar(path, value)); }`]];
      }
      const item = listItem(type);
      if (item && spells(item)) {
        needSpelling(item);
        return [[key, `        at(path, ${member(key)}, |path| walk.scalar_items(path, ${type.startsWith("Option<") ? `self.${field}.iter().flatten()` : `&self.${field}`}));`]];
      }
      return [];
    }));
    if (facts.size) {
      scalars.set(name, [...facts.values()]);
      fieldScalars.set(name, facts);
    }
  }
  for (const [name, variants] of unions) {
    const arms = variants.flatMap(({ variant, encoding }) => {
      const pairs = encoding && "pairs" in encoding ? encoding.pairs : [];
      const facts = pairs.filter(([, value]) => typeof value === "string")
        .map(([key, value]) => `at(path, ${member(key)}, |path| walk.scalar(path, ${JSON.stringify(value)}));`);
      return facts.length ? [{ pattern: `Self::${variant}(_)`, facts: facts.join(" ") }] : [];
    });
    if (arms.length === 1 && variants.length > 1) {
      scalars.set(name, [`        if let ${arms[0].pattern} = self { ${arms[0].facts} }`]);
    } else if (arms.length) {
      const lines = arms.map(({ pattern, facts }) => `            ${pattern} => { ${facts} }`);
      if (arms.length !== variants.length) lines.push("            _ => {}");
      scalars.set(name, [`        match self {\n${lines.join("\n")}\n        }`]);
    }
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
  const operandTypes = closure([...nodes.keys(), ...operandNodes.keys(), ...scalars.keys()]);
  if ([...closure([...operandTypes, ...treeNodes.keys()])].some(type => !operandTypes.has(type)))
    throw new Error("tree walk nodes must lie inside the operand walk");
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
    const tree = treeNodes.get(name);
    const abilityType = abilityTypes.has(name);
    const prune = !operandTypes.has(name) ? "        if walk.printed.is_none() { return; }"
      : !abilityType ? "        if !walk.operands { return; }"
      : stepTypes.has(name) ? "" : "        if walk.steps_only { return; }";
    const node = kind ?? operand ?? tree;
    const call = node ? `walk.node(path, AbilityNode::${node}(self));` : "";
    const observe = tree ? `        if walk.tree { ${call} }`
      : operand && abilityType ? `        if walk.operands { ${call} }` : call && `        ${call}`;
    const facts = clauses.get(name)?.map(fact => `        ${fact}`).join("\n");
    const scalar = fieldScalars.has(name) ? undefined : scalars.get(name)?.join("\n");
    const content = [prune, observe, facts, scalar, body].filter(Boolean).join("\n");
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
      const spelledFields = fieldScalars.get(name);
      return emit(name, fields.filter(field => isSteps(field) || visits(field.type) || spelledFields?.has(field.key)).map(field => {
        const scalar = spelledFields?.get(field.key);
        if (!(isSteps(field) || visits(field.type))) return scalar!;
        visitType(field.type);
        if (field.key === "steps" && !isSteps(field))
          throw new Error(`${name}: unsupported instruction list ${field.type}`);
        const key = JSON.stringify(field.key.replaceAll("~", "~0").replaceAll("/", "~1"));
        const child = `self.${field.field}`;
        const call = isSteps(field) ? `visit_list(&${child}, path, walk)` : `${child}.visit(path, walk)`;
        const visit = `at(path, ${key}, |path| ${call});`;
        const line = dependencies(field.type).some(type => operandTypes.has(type)) || isSteps(field)
          ? `        ${visit}` : `        if walk.printed.is_some() { ${visit} }`;
        return scalar ? `${scalar}\n${line}` : line;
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
  const spellings = [...spellingTypes].sort().map(name => {
    const arms = unions.get(name)!.flatMap(({ variant, type, encoding }) =>
      encoding && "spelling" in encoding ? [`Self::${variant} => Some(${JSON.stringify(encoding.spelling)})`]
        : encoding && "untagged" in encoding && type && spells(type) ? [`Self::${variant}(member) => member.spelling()`] : []);
    if (arms.length !== unions.get(name)!.length) arms.push("_ => None");
    return `spelling! { ${name}: ${arms.join(", ")} }`;
  });

  // A printed {"ref":"self"} is an empty self variant or a struct holding only
  // the self literal. Every type that can reach one gets a mutable rewrite.
  const selfVariant = (variants: StepVariant[]) => variants.find(({ type, encoding }) => {
    const payload = type?.match(/^Box<(\w+)>$/)?.[1];
    return encoding && "pairs" in encoding && JSON.stringify(encoding.pairs) === '[["ref","self"]]' &&
      payload && structs.get(payload)?.length === 0;
  });
  const selfCarriers = new Set<string>();
  for (const [name, variants] of unions) if (selfVariant(variants)) selfCarriers.add(name);
  for (const [name, fields] of structs) {
    const literal = fields.length === 1 && fields[0].key === "ref" ? unions.get(fields[0].type) : undefined;
    if (literal?.length === 1 && JSON.stringify(literal[0].encoding) === '{"spelling":"self"}') selfCarriers.add(name);
  }
  const rewritable = new Set(selfCarriers);
  for (let size = -1; size !== rewritable.size;) {
    size = rewritable.size;
    const reaches = (type: string | undefined) => dependencies(type).some(name => rewritable.has(name));
    for (const [name, fields] of structs) if (fields.some(({ type }) => reaches(type))) rewritable.add(name);
    for (const [name, variants] of unions) if (variants.some(({ type }) => reaches(type))) rewritable.add(name);
  }
  if (!rewritable.has("Ability")) throw new Error("abilities cannot reach a self reference");
  const rewrite = "fn rewrite(&mut self, path: &mut String, f: &mut dyn FnMut(&str, SelfReference<'_>) -> Result<(), ()>) -> Result<(), ()>";
  const rewriteCall = (value: string, type: string): string => {
    const tuple = type.match(/^\(([^()]+?),?\)$/);
    if (tuple) {
      const calls = tuple[1].split(", ").flatMap((member, index) =>
        dependencies(member).some(name => rewritable.has(name))
          ? [`at(path, ${index}, |path| ${rewriteCall(`${value}.${index}`, member)})?;`] : []);
      return `{ ${calls.join(" ")} Ok(()) }`;
    }
    if (!/^(?:(?:Vec|Box|Option)<)*[A-Z]\w*>*$/.test(type)) throw new Error(`unsupported self rewrite field ${type}`);
    return `${value}.rewrite(path, f)`;
  };
  const rewrites = names.filter(name => rewritable.has(name)).map(name => {
    const fields = structs.get(name);
    let body: string;
    if (selfCarriers.has(name) && fields) {
      body = `f(path, SelfReference::${name}(this))`;
    } else if (fields) {
      const children = fields.filter(({ type }) => dependencies(type).some(type => rewritable.has(type))).map(({ key, field, type }) =>
        `at(path, ${JSON.stringify(key.replaceAll("~", "~0").replaceAll("/", "~1"))}, |path| ${rewriteCall(`this.${field}`, type)})?;`);
      body = `{ ${[...children, "Ok(())"].join(" ")} }`;
    } else {
      const variants = unions.get(name)!;
      const carrier = selfCarriers.has(name) ? selfVariant(variants)! : undefined;
      const arms = variants.filter(({ type }) => dependencies(type).some(type => rewritable.has(type))).map(({ variant, type }) =>
        `${name}::${variant}(member) => ${rewriteCall("member", type!)},`);
      if (arms.length !== variants.length) arms.push("_ => Ok(()),");
      const head = carrier ? `${name}::${carrier.variant}(_) => f(path, SelfReference::${name}(this)), ` : "";
      body = `match this { ${head}${arms.join(" ")} }`;
    }
    return `rewrite! { ${name}, |this, path, f| ${body} }`;
  });
  const carriers = [...selfCarriers].map(name => `    ${name}(&'a mut ${name}),`);

  // Sentence lists and step lists at any depth, for a typed fold that joins
  // or removes list items. Every type that can reach one gets a mutable walk.
  const listKind = ({ key, type }: StepField) =>
    /^(?:Option<)?Vec<Sentence>>?$/.test(type) ? "Sentences" : key === "steps" && type === "Vec<Effect>" ? "Steps" : undefined;
  const listy = new Set([...structs].filter(([, fields]) => fields.some(field => listKind(field))).map(([name]) => name));
  for (let size = -1; size !== listy.size;) {
    size = listy.size;
    const reaches = (type: string | undefined) => dependencies(type).some(name => listy.has(name));
    for (const [name, fields] of structs) if (fields.some(({ type }) => reaches(type))) listy.add(name);
    for (const [name, variants] of unions) if (variants.some(({ type }) => reaches(type))) listy.add(name);
  }
  if (!listy.has("Ability")) throw new Error("abilities cannot reach a step list");
  const reachesList = (type: string | undefined) => dependencies(type).some(name => listy.has(name));
  const listCall = (value: string, type: string): string => {
    const tuple = type.match(/^\(([^()]+?),?\)$/);
    if (tuple) {
      const calls = tuple[1].split(", ").flatMap((member, index) =>
        reachesList(member) ? [`at(path, ${index}, |path| ${listCall(`${value}.${index}`, member)});`] : []);
      return `{ ${calls.join(" ")} }`;
    }
    if (!/^(?:(?:Vec|Box|Option)<)*[A-Z]\w*>*$/.test(type)) throw new Error(`unsupported list rewrite field ${type}`);
    return `${value}.rewrite_lists(path, f)`;
  };
  const listRewrites = names.filter(name => listy.has(name)).map(name => {
    const fields = structs.get(name);
    let body: string;
    if (fields) {
      const children = fields.filter(field => listKind(field) || reachesList(field.type)).map(field => {
        const key = JSON.stringify(field.key.replaceAll("~", "~0").replaceAll("/", "~1"));
        const kind = listKind(field);
        if (!kind) return `at(path, ${key}, |path| ${listCall(`this.${field.field}`, field.type)});`;
        const visit = `at(path, ${key}, |path| { list.rewrite_lists(path, f); f(path, StepList::${kind}(list)) });`;
        return field.type.startsWith("Option<") ? `if let Some(list) = &mut this.${field.field} { ${visit} }`
          : `let list = &mut this.${field.field}; ${visit}`;
      });
      body = `{ ${children.join(" ")} }`;
    } else {
      const variants = unions.get(name)!;
      const reaching = variants.filter(({ type }) => reachesList(type));
      if (reaching.length === 1 && reaching.length !== variants.length) {
        const { variant, type } = reaching[0];
        body = `if let ${name}::${variant}(member) = this { ${listCall("member", type!)} }`;
      } else {
        const arms = reaching.map(({ variant, type }) =>
          `${name}::${variant}(member) => ${listCall("member", type!)},`);
        if (arms.length !== variants.length) arms.push("_ => {}");
        body = `match this { ${arms.join(" ")} }`;
      }
    }
    return `rewrite_lists! { ${name}, |this, path, f| ${body} }`;
  });

  const tagArms = (name: string) => {
    const variants = unions.get(name);
    if (!variants?.length) throw new Error(`missing ${name} variants`);
    return variants.map(({ variant, tag }) => {
      if (!tag) throw new Error(`${name}::${variant} has no archived tag`);
      return `            Self::${variant}(${tag.startsWith('"') ? "_" : "member"}) => ${tag},`;
    }).join("\n");
  };
  const stepModifiers = unions.get("Effect")!.map(({ variant, type }) => {
    const payload = type?.match(/^Box<(\w+)>$/)?.[1];
    const fields = payload && structs.get(payload);
    for (const [field, expected] of [["optional", "Option<True>"], ["decided_by", "Option<Box<PlayerRef>>"]]) {
      if (!fields || fields.find(member => member.field === field)?.type !== expected) {
        throw new Error(`Effect::${variant} is missing the common ${field} field`);
      }
    }
    return `            Self::${variant}(m) => StepModifiers { optional: m.optional.is_some(), decided_by: m.decided_by.as_deref() },`;
  });
  const offers = unions.get("Effect")!.map(({ variant }) =>
    `            Self::${variant}(m) => (&mut m.optional, &mut m.decided_by),`);
  const triggerGrouped = unions.get("Trigger")!.map(({ variant }) => `            Self::${variant}(t) => t.grouping.is_some(),`);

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
use std::fmt::Write as _;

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
    AbilityRecipient(&'a EffectGainAbilitiesWhatRecipient),
    CastKeywordRecipient(&'a EffectGrantCastKeywordWhat),
    Player(&'a PlayerRef),
    PlayerFilter(&'a PlayerFilter),
    VotePlayers(&'a VoteChoicesPlayers),
    DamageTarget(&'a DamageTarget),
    ZoneOwner(&'a ZoneRefOwner),
${[...operandNodes, ...treeNodes].map(([type, node]) => `    ${node}(&'a ${type}),`).join("\n")}
}

/// One event of the ordered typed walk: a node, or an archived string at
/// its own path.
#[derive(Clone, Copy)]
pub enum TreeEvent<'a> {
    Node(AbilityNode<'a>),
    Scalar(&'a str, ScalarPlace),
}
/// Where an archived string sits: an object member (a field or a union
/// tag) or an item of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarPlace {
    Member,
    ListItem,
}

/// A printed source self-reference (\`{"ref":"self"}\`) and the typed
/// carrier that holds it, for rewriting in place.
pub enum SelfReference<'a> {
${carriers.join("\n")}
}

/// A sentence list or a step list, for a typed fold that joins or removes items.
pub enum StepList<'a> {
    Sentences(&'a mut Vec<Sentence>),
    Steps(&'a mut Vec<Effect>),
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
    OneMana(&'a str),
    Tap,
    Untap,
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
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: false, tree: false, node: &mut node, printed: None, scalars: None });
    }

    /// Visit every instruction in a typed step list at its block-relative path.
    /// A list records all its direct members before visiting their children.
    pub fn visit_steps<'a>(&'a self, mut step: impl FnMut(&str, &'a Effect)) {
        let mut visitor = |path: &str, node| {
            if let AbilityNode::Step(effect) = node {
                step(path, effect);
            }
        };
        self.visit(&mut String::new(), &mut Walk { steps_only: true, operands: false, tree: false, node: &mut visitor, printed: None, scalars: None });
    }

    /// Visit every typed node, operands included, at its block-relative path.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }

    /// Visit typed printed-clause carriers and integers at their archive paths.
    pub fn visit_printed<'a>(&'a self, mut fact: impl FnMut(&str, PrintedCarrier<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut |_, _| {}, printed: Some(&mut fact), scalars: None });
    }

    /// Visit each archived string of a spelled type (an object member or
    /// union tag, or a list item) at its own path, with the string it
    /// spells. Strings of unspelled types, such as counter kinds and card
    /// type lists, are not visited.
    pub fn visit_scalars<'a>(&'a self, mut scalar: impl FnMut(&str, &'a str, ScalarPlace)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut |_, _| {}, printed: None, scalars: Some(&mut scalar) });
    }

    /// Visit every typed node, operands included, and the strings
    /// [\`Self::visit_scalars\`] visits, in one stream in visit order: a node,
    /// then its own strings, then its fields' members.
    pub fn visit_tree<'a>(&'a self, event: impl FnMut(&str, TreeEvent<'a>)) {
        let event = std::cell::RefCell::new(event);
        let mut node = |path: &str, node| (event.borrow_mut())(path, TreeEvent::Node(node));
        let mut scalar = |path: &str, value, place| (event.borrow_mut())(path, TreeEvent::Scalar(value, place));
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: true, node: &mut node, printed: None, scalars: Some(&mut scalar) });
    }
    /// Visit every printed \`{"ref":"self"}\` carrier mutably at its block-relative path.
    pub fn rewrite_self_references<E>(&mut self, mut f: impl FnMut(&str, SelfReference<'_>) -> Result<(), E>) -> Result<(), E> {
        let mut err = None;
        let _ = self.rewrite(&mut String::new(), &mut |path, carrier| match f(path, carrier) {
            Ok(()) => Ok(()),
            Err(e) => {
                err = Some(e);
                Err(())
            }
        });
        match err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    /// Visit every sentence list and step list mutably at its block-relative
    /// path, inner lists before the list that holds them.
    pub fn rewrite_step_lists(&mut self, mut f: impl FnMut(&str, StepList<'_>)) {
        self.rewrite_lists(&mut String::new(), &mut f)
    }
}

impl Sentence {
    /// Visit a sentence's steps, bindings and their operands at sentence-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }
}

impl ObjectFilter {
    /// Visit a filter's nested operands at filter-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }
}

impl Trigger {
    /// Visit an event's operands at trigger-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }
}

impl TriggerCastWhatObjectFilter {
    /// Visit a trigger's filter as [\`ObjectFilter::visit_operands\`] does.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }
}

impl Amount {
    /// Visit an amount and its nested operands at amount-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }
}

impl Effect {
    /// Visit an instruction and its nested operands at their step-relative paths.
    pub fn visit_operands<'a>(&'a self, mut node: impl FnMut(&str, AbilityNode<'a>)) {
        self.visit(&mut String::new(), &mut Walk { steps_only: false, operands: true, tree: false, node: &mut node, printed: None, scalars: None });
    }

    /// The archive spelling of this instruction's discriminant.
    pub fn tag(&self) -> &'static str {
        match self {
${tagArms("Effect")}
        }
    }

    /// The modifiers every instruction may print.
    pub fn modifiers(&self) -> StepModifiers<'_> {
        match self {
${stepModifiers.join("\n")}
        }
    }

    fn offer_fields(&mut self) -> (&mut Option<crate::True>, &mut Option<Box<PlayerRef>>) {
        match self {
${offers.join("\n")}
        }
    }

    /// CR 608.2d: the printed "may" of this instruction, and the instruction
    /// without it.
    pub fn take_offer(&self) -> (Option<Offer>, Self) {
        let mut bare = self.clone();
        let (optional, decided_by) = bare.offer_fields();
        let offer = optional.take().map(|_| Offer { who: decided_by.take() });
        (offer, bare)
    }

    /// This instruction with the player \`who\` named beside it.
    pub fn named_beside(mut self, who: Option<Box<PlayerRef>>) -> Self {
        *self.offer_fields().1 = who;
        self
    }
}

/// CR 608.2d: "[who] may" or "[who] may have"; you when no one is named.
pub struct Offer {
    pub who: Option<Box<PlayerRef>>,
}

/// The archived modifiers common to every instruction.
pub struct StepModifiers<'a> {
    /// The instruction is printed optional ("may", CR 608.2d).
    pub optional: bool,
    /// The player printed as deciding whether it happens.
    pub decided_by: Option<&'a PlayerRef>,
}

impl Ability {
    /// The archive spelling of this block's kind.
    pub fn tag(&self) -> &'static str {
        match self {
${tagArms("Ability")}
        }
    }
}

impl StaticEffect {
    /// The archive spelling of this static effect's discriminant.
    pub fn tag(&self) -> &'static str {
        match self {
${tagArms("StaticEffect")}
        }
    }
}

trait Visit {
    ${visit};
}

type PrintedVisitor<'f, 'a> = &'f mut dyn FnMut(&str, PrintedCarrier<'a>);
type ScalarVisitor<'f, 'a> = &'f mut dyn FnMut(&str, &'a str, ScalarPlace);

struct Walk<'f, 'a> {
    steps_only: bool,
    operands: bool,
    tree: bool,
    node: &'f mut dyn FnMut(&str, AbilityNode<'a>),
    printed: Option<PrintedVisitor<'f, 'a>>,
    scalars: Option<ScalarVisitor<'f, 'a>>,
}

/// The archive string a typed value encodes as, when it is a bare string.
trait Spelling {
    fn spelling(&self) -> Option<&str>;
}

impl Spelling for String {
    fn spelling(&self) -> Option<&str> {
        Some(self)
    }
}

impl<T: Spelling> Spelling for Box<T> {
    fn spelling(&self) -> Option<&str> {
        (**self).spelling()
    }
}

impl<T: Spelling> Spelling for Option<T> {
    fn spelling(&self) -> Option<&str> {
        self.as_ref().and_then(T::spelling)
    }
}

macro_rules! spelling {
    ($name:ident: $($arm:tt)*) => {
        impl Spelling for $name {
            fn spelling(&self) -> Option<&str> {
                match self { $($arm)* }
            }
        }
    };
}

${spellings.join("\n")}

trait Rewrite {
    ${rewrite};
}

impl<T: Rewrite> Rewrite for Box<T> {
    ${rewrite} {
        (**self).rewrite(path, f)
    }
}

impl<T: Rewrite> Rewrite for Option<T> {
    ${rewrite} {
        match self {
            Some(child) => child.rewrite(path, f),
            None => Ok(()),
        }
    }
}

impl<T: Rewrite> Rewrite for Vec<T> {
    ${rewrite} {
        for (index, child) in self.iter_mut().enumerate() {
            at(path, index, |path| child.rewrite(path, f))?;
        }
        Ok(())
    }
}

macro_rules! rewrite {
    ($name:ident, |$this:ident, $path:ident, $f:ident| $body:expr) => {
        impl Rewrite for $name {
            ${rewrite.replace("path:", "$path:").replace("f:", "$f:")} {
                let $this = self;
                $body
            }
        }
    };
}

${rewrites.join("\n")}

trait RewriteLists {
    fn rewrite_lists(&mut self, path: &mut String, f: &mut dyn FnMut(&str, StepList<'_>));
}

impl<T: RewriteLists> RewriteLists for Box<T> {
    fn rewrite_lists(&mut self, path: &mut String, f: &mut dyn FnMut(&str, StepList<'_>)) {
        (**self).rewrite_lists(path, f)
    }
}

impl<T: RewriteLists> RewriteLists for Option<T> {
    fn rewrite_lists(&mut self, path: &mut String, f: &mut dyn FnMut(&str, StepList<'_>)) {
        if let Some(child) = self {
            child.rewrite_lists(path, f)
        }
    }
}

impl<T: RewriteLists> RewriteLists for Vec<T> {
    fn rewrite_lists(&mut self, path: &mut String, f: &mut dyn FnMut(&str, StepList<'_>)) {
        for (index, child) in self.iter_mut().enumerate() {
            at(path, index, |path| child.rewrite_lists(path, f));
        }
    }
}

macro_rules! rewrite_lists {
    ($name:ident, |$this:ident, $path:ident, $f:ident| $body:expr) => {
        impl RewriteLists for $name {
            #[allow(unused_braces)]
            fn rewrite_lists(&mut self, $path: &mut String, $f: &mut dyn FnMut(&str, StepList<'_>)) {
                let $this = self;
                $body
            }
        }
    };
}

${listRewrites.join("\n")}

impl<'a> Walk<'_, 'a> {
    fn node(&mut self, path: &str, node: AbilityNode<'a>) {
        if !self.steps_only || matches!(node, AbilityNode::Step(_)) {
            (self.node)(path, node);
        }
    }

    fn scalar(&mut self, path: &str, value: &'a str) {
        if let Some(visit) = &mut self.scalars {
            visit(path, value, ScalarPlace::Member);
        }
    }

    fn scalar_items<T: Spelling + 'a>(&mut self, path: &mut String, items: impl IntoIterator<Item = &'a T>) {
        for (index, item) in items.into_iter().enumerate() {
            if let Some(value) = item.spelling() {
                at(path, index, |path| {
                    if let Some(visit) = &mut self.scalars {
                        visit(path, value, ScalarPlace::ListItem);
                    }
                });
            }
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

trait PathSeg {
    fn push_segment(self, path: &mut String);
}

impl PathSeg for &str {
    #[inline]
    fn push_segment(self, path: &mut String) {
        path.push('/');
        path.push_str(self);
    }
}

impl PathSeg for usize {
    #[inline]
    fn push_segment(self, path: &mut String) {
        path.push('/');
        let _ = write!(path, "{self}");
    }
}

#[inline]
fn at<R>(path: &mut String, segment: impl PathSeg, f: impl FnOnce(&mut String) -> R) -> R {
    let end = path.len();
    segment.push_segment(path);
    let result = f(path);
    path.truncate(end);
    result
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

    /// The trigger matches one or more objects at once (its printed grouping).
    pub fn grouped(&self) -> bool {
        match self {
${triggerGrouped.join("\n")}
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
      variants.push({
        variant: variant[1], type: variant[2], tag: undefined,
        encoding: variant[2] ? undefined : { spelling: rename ?? variant[1] },
      });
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

// Custom encoders spell unit variants, tag object variants and pass untagged
// payloads through. Derived unions only spell unit variants.
const rustString = (literal: string) => JSON.parse(literal) as string;
for (const [, name, body] of source.matchAll(/^impl (\w+) \{\n    #\[inline\(never\)\]\n    fn to_json_value\(&self\) -> Result<Value, String> \{\n([\s\S]+?)^\}/gm)) {
  const variants = unions.get(name);
  if (!variants) continue;
  for (const variant of variants) variant.encoding = undefined;
  for (const [, owner, variant, rest] of body.matchAll(/^ {12}(\w+)::(\w+)(.*)$/gm)) {
    const member = owner === name ? variants.find(v => v.variant === variant) : undefined;
    if (!member) continue;
    const spelled = rest.match(/^ => Ok\(Value::String\(String::from\(("(?:[^"\\]|\\.)*")\)\)\),$/);
    const tagged = rest.match(/^\(member\) => tagged_value\(member, &\[(.*)\]\),$/);
    if (spelled) member.encoding = { spelling: rustString(spelled[1]) };
    else if (/^ => Ok\(Value::Number\(\(-?\d+i64\)\.into\(\)\)\),$/.test(rest)) member.encoding = { number: true };
    else if (/^\(member\) => serde_json::to_value\(member\)\.map_err\(\|e\| e\.to_string\(\)\),$/.test(rest)) member.encoding = { untagged: true };
    else if (tagged) member.encoding = {
      pairs: [...tagged[1].matchAll(/\(("(?:[^"\\]|\\.)*"), ("(?:[^"\\]|\\.)*")\)/g)]
        .map(([, key, value]) => [rustString(key), JSON.parse(rustString(value))]),
    };
  }
  const missing = variants.find(v => !v.encoding);
  if (missing) throw new Error(`${name}::${missing.variant}: unrecognized archive encoding`);
}
for (const [name, variants] of unions) {
  const missing = variants.find(v => !v.encoding);
  if (missing) throw new Error(`${name}::${missing.variant}: derived payload variants are not archived`);
}

// A union's archived discriminant: the literal pair its encoder adds, else
// its payload's own literal field.
for (const [name, key] of [["Effect", "effect"], ["Ability", "kind"], ["StaticEffect", "static"]]) {
  const encoder = source.match(new RegExp(`^impl ${name} \\{\\n    #\\[inline\\(never\\)\\]\\n    fn to_json_value\\(&self\\) -> Result<Value, String> \\{\\n[\\s\\S]+?^\\}`, "m"));
  if (!encoder) throw new Error(`missing ${name} encoder`);
  const pair = new RegExp(`${name}::(\\w+)\\(member\\) => tagged_value\\(member, &\\[.*?\\("${key}", ("(?:[^"\\\\]|\\\\.)*")\\)`, "g");
  const tags = new Map([...encoder[0].matchAll(pair)]
    .map(([, variant, encodedTag]) => [variant, JSON.parse(encodedTag) as string]));
  for (const variant of unions.get(name) ?? []) {
    variant.tag = tags.get(variant.variant);
    if (variant.tag) continue;
    const payload = variant.type?.match(/^Box<(\w+)>$/)?.[1];
    const field = payload && structs.get(payload)?.find(field => field.key === key);
    const choices = field && literals.get(field.type);
    if (!field || !choices?.size) throw new Error(`missing ${name}::${variant.variant} discriminant`);
    variant.tag = choices.size === 1 ? JSON.stringify([...choices][0]) : `member.${field.field}.as_str()`;
  }
}

const steps = renderSteps(structs, unions);
if (process.argv.includes("--check")) {
  if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== steps) {
    console.error("oracle-ast/src/steps.rs is stale; run: node scripts/generate-rust-step-visitor.ts");
    process.exitCode = 1;
  }
} else if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== steps) {
  fs.writeFileSync(output, steps);
}
