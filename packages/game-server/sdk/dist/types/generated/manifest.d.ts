/* Generated from Rust mtg-server schema; do not edit. */

/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CostTerm".
 */
export type CostTerm =
  | {
      cost: ManaCost;
      term: "mana";
    }
  | {
      term: "tap_source";
    }
  | {
      cost: ObjectCost;
      term: "object";
    }
  | {
      amount: ExactQuantity;
      term: "pay_life";
    }
  | {
      cost: RemoveCounterCost;
      term: "remove_source_counters";
    }
  | {
      change: ExactQuantity;
      term: "loyalty";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Color".
 */
export type Color = "W" | "U" | "B" | "R" | "G" | "C";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ExactQuantity".
 */
export type ExactQuantity = string;
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ObjectCost".
 */
export type ObjectCost =
  | {
      action: ChosenCostAction;
      subject: "source";
    }
  | {
      action: ChosenCostAction;
      /**
       * CR 109.1: "another" excludes the paying ability's source.
       */
      another: boolean;
      count: number;
      filter: Pred;
      /**
       * CR 702.122a: if set, choose any positive number with this total power.
       */
      minimum_power?: number | null;
      subject: "chosen";
    };
/**
 * CR 118.1, 701.9, 701.13, 701.21, 701.26. Discard takes an owned hand
 * card, exile takes an owned graveyard card, and tap and sacrifice take a
 * controlled battlefield permanent. Written tap also requires it untapped.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ChosenCostAction".
 */
export type ChosenCostAction = "discard" | "exile_from_graveyard" | "sacrifice" | "tap";
/**
 * One conjunct of an object predicate. Card types, supertypes and subtypes
 * are the object's current ones (CR 205, 613.1d); colors are current colors
 * (CR 105, 613.1e); power, toughness and keywords are fully derived
 * (CR 613.4, 613.1f).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Atom".
 */
export type Atom =
  | {
      atom: "history";
      cmp: Cmp;
      query: HistoryQuery;
      value: ExactQuantity;
    }
  | {
      atom: "type";
      kind: CardKind;
    }
  | {
      atom: "not_type";
      kind: CardKind;
    }
  | {
      atom: "any_type";
      kinds: CardKind[];
    }
  | {
      atom: "subtype";
      subtype: string;
    }
  | {
      atom: "not_subtype";
      subtype: string;
    }
  | {
      atom: "legendary";
    }
  | {
      atom: "not_legendary";
    }
  | {
      atom: "basic";
    }
  | {
      atom: "not_basic";
    }
  | {
      atom: "named";
      name: string;
    }
  | {
      atom: "not_named";
      name: string;
    }
  | {
      atom: "color";
      color: Color;
    }
  | {
      atom: "not_color";
      color: Color;
    }
  | {
      atom: "source_chosen_color";
    }
  | {
      atom: "source_chosen_creature_type";
    }
  | {
      atom: "chosen_value";
      var: number;
    }
  | {
      atom: "controlled_by";
      player: PlayerExpr;
    }
  | {
      atom: "owned_by";
      player: PlayerExpr;
    }
  | {
      atom: "commander_of";
      player: PlayerExpr;
    }
  | {
      atom: "shares_creature_type_with";
      set: SetExpr;
    }
  | {
      atom: "tapped";
    }
  | {
      atom: "untapped";
    }
  | {
      atom: "attacking";
    }
  | {
      atom: "blocking";
    }
  | {
      atom: "token";
    }
  | {
      atom: "not_token";
    }
  | {
      atom: "keyword";
      keyword: KeywordAbility;
    }
  | {
      atom: "not_keyword";
      keyword: KeywordAbility;
    }
  | {
      atom: "power";
      cmp: Cmp;
      value: Amount;
    }
  | {
      atom: "toughness";
      cmp: Cmp;
      value: Amount;
    }
  | {
      atom: "mana_value";
      cmp: Cmp;
      value: Amount;
    }
  | {
      atom: "counters";
      cmp: Cmp;
      counter: CounterKind | null;
      value: ExactQuantity;
    }
  | {
      atom: "is";
      object: Ref;
    }
  | {
      atom: "is_not";
      object: Ref;
    }
  | {
      atom: "attached_to";
      host: Ref;
    }
  | {
      alternatives: Pred[];
      atom: "any_of";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Cmp".
 */
export type Cmp = "at_least" | "at_most" | "exactly";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryAggregate".
 */
export type HistoryAggregate =
  | {
      aggregate: "exists";
    }
  | {
      aggregate: "count";
    }
  | {
      aggregate: "sum";
      field: HistoryField;
    }
  | {
      aggregate: "distinct_defenders";
    }
  | {
      aggregate: "max_count_per_player";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryField".
 */
export type HistoryField =
  | {
      field: "amount";
    }
  | {
      field: "mana_value";
    }
  | {
      color: Color;
      field: "mana_spent";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryEvent".
 */
export type HistoryEvent =
  | {
      event: "cast";
      filter: HistoryCast;
    }
  | {
      event: "activate";
      from: HistoryZone;
    }
  | {
      event: "move";
      from: HistoryZone;
      object: Pred;
      to: HistoryZone;
    }
  | {
      candidate?: boolean;
      counterpart?: Pred | null;
      defender: HistoryPlayer | null;
      event: "combat_declaration";
      participant: Pred;
      role: HistoryCombatRole;
    }
  | {
      combat: boolean;
      event: "damage";
      source: Pred;
    }
  | {
      event: "life";
      gain: boolean;
    }
  | {
      event: "draw";
    }
  | {
      cycled: boolean;
      event: "discard";
    }
  | {
      event: "create_token";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryZone".
 */
export type HistoryZone = "any" | "battlefield" | "hand" | "own_hand" | "graveyard" | "exile" | "command";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryPhase".
 */
export type HistoryPhase = "beginning" | "main" | "precombat_main" | "combat" | "postcombat_main" | "ending";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryPlayer".
 */
export type HistoryPlayer = "any" | "controller" | "opponents" | "event_player" | "candidate_controller";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryCombatRole".
 */
export type HistoryCombatRole = "attacker" | "blocker" | "either";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryWindow".
 */
export type HistoryWindow =
  "turn" | "previous_turn" | "combat" | "event_prefix" | "cast_in_progress" | "committed_cast" | "game";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CardKind".
 */
export type CardKind = "land" | "creature" | "instant" | "sorcery" | "enchantment" | "artifact" | "planeswalker";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayerExpr".
 */
export type PlayerExpr =
  | {
      player: "is";
      who: Ref;
    }
  | {
      object: Ref;
      player: "controller_of";
    }
  | {
      object: Ref;
      player: "owner_of";
    }
  | {
      of: PlayerExpr;
      player: "opponents_of";
    }
  | {
      player: "each_player";
    }
  | {
      members: PlayerExpr[];
      player: "union";
    }
  | {
      condition: Cond;
      player: "where";
      players: PlayerExpr;
      var: number;
    };
/**
 * The closed reference vocabulary. Every operand that is not a literal is
 * built from these, and the reference binder emits exactly these.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Ref".
 */
export type Ref =
  | {
      ref: "source";
    }
  | {
      ref: "controller";
      role: ControllerRole;
    }
  | {
      ref: "active_player";
    }
  | {
      ref: "target";
      slot: number;
    }
  | {
      ref: "attached_to";
    }
  | {
      ref: "event_object";
      role: EventObjectRole;
    }
  | {
      ref: "event_player";
      role: EventPlayerRole;
    }
  | {
      ref: "step_result";
      role: StepRole;
      step: number;
    }
  | {
      ref: "cost_result";
      role: StepRole;
    }
  | {
      id: number;
      ref: "bound_var";
    }
  | {
      ref: "announced_x";
    }
  | {
      ref: "event_amount";
    }
  | {
      ref: "event_stack_object";
    }
  | {
      ref: "grantor";
    };
/**
 * Whose "you" a controller reference means (CR 109.5). The role is fixed by
 * where the text is printed, so a reference states it instead of leaving the
 * reader to infer it from the surrounding ability.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ControllerRole".
 */
export type ControllerRole =
  | "spell_controller"
  | "ability_controller"
  | "static_controller"
  | "entering_controller"
  | "prospective_caster"
  | "special_action_player"
  | "card_owner"
  | "ability_holder";
/**
 * The object an event reference names (CR 603.2, 603.10).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EventObjectRole".
 */
export type EventObjectRole =
  | ("entered" | "died" | "dealt_damage" | "damaged" | "cast_spell" | "attacked" | "sacrificed" | "left_battlefield")
  | "mana_producer"
  | "combat_counterpart"
  | "zone_change_successor";
/**
 * The player an event reference names.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EventPlayerRole".
 */
export type EventPlayerRole =
  | ("damaged_player" | "controller_of_event_object")
  | "caster"
  | "activating_player"
  | "drawing_player"
  | "defending_player"
  | "attacking_player"
  | "attacking_opponent"
  | "active_player";
/**
 * What an earlier step of the same node produced.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StepRole".
 */
export type StepRole = "objects" | "player" | "amount";
/**
 * Conditions evaluated against the current invocation and its results.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Cond".
 */
export type Cond =
  | {
      cmp: Cmp;
      cond: "compare";
      left: Amount;
      right: Amount;
    }
  | {
      cond: "among";
      player: PlayerExpr;
      players: PlayerExpr;
    }
  | {
      cond: "exists";
      set: SetExpr;
    }
  | {
      cond: "satisfies";
      filter: Pred;
      object: Ref;
    }
  | {
      cond: "any_player";
      condition: Cond;
      players: PlayerExpr;
      var: number;
    }
  | {
      cond: "designated";
      designation: PlayerDesignation;
      players: PlayerExpr;
    }
  | {
      cmp: Cmp;
      cond: "measured";
      measure: Measure;
      value: ExactQuantity;
    }
  | {
      cond: "decision";
      is: StepDecision;
      step: number;
    }
  | {
      cond: "not";
      condition: Cond;
    }
  | {
      cond: "all";
      conditions: Cond[];
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Amount".
 */
export type Amount =
  | {
      amount: "history";
      query: HistoryQuery;
    }
  | {
      amount: "fixed";
      value: ExactQuantity;
    }
  | {
      amount: "var";
      of: Ref;
    }
  | {
      amount: "count";
      set: SetExpr;
    }
  | {
      amount: "count_players";
      players: PlayerExpr;
    }
  | {
      amount: "stat_of";
      object: Ref;
      stat: Stat;
    }
  | {
      amount: "greatest";
      set: SetExpr;
      stat: Stat;
    }
  | {
      amount: "times";
      factor: ExactQuantity;
      of: Amount;
    }
  | {
      amount: "devotion";
      colors: Color[];
      player: PlayerExpr;
    }
  | {
      amount: "life_of";
      player: PlayerExpr;
    }
  | {
      amount: "counters_on";
      counter: CounterKind | null;
      object: Ref;
    }
  | {
      amount: "player_counters";
      counter: PlayerCounterKind | null;
      player: PlayerExpr;
    }
  | {
      amount: "blockers_of";
      beyond: number;
      object: Ref;
    }
  | {
      amount: "sum";
      terms: Amount[];
    }
  | {
      amount: "difference";
      minuend: Amount;
      subtrahend: Amount;
    }
  | {
      amount: "half";
      of: Amount;
      round_up?: boolean;
    }
  | {
      amount: "total";
      set: SetExpr;
      stat: Stat;
    }
  | {
      amount: "upkeeps_in_control";
      object: Ref;
      player: PlayerExpr;
    }
  | {
      amount: "distinct";
      characteristic: DistinctCharacteristic;
      set: SetExpr;
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SetExpr".
 */
export type SetExpr =
  | {
      object: Ref;
      set: "one";
    }
  | {
      filter: Pred;
      set: "matching";
      zone: ZoneExpr;
    }
  | {
      pool: Ref;
      set: "pool";
    }
  | {
      set: "targets";
      slots: number[];
    }
  | {
      role: EventObjectRole;
      set: "event_members";
    }
  | {
      set: "captured";
    }
  | {
      filter?: Pred;
      set: "live_result";
      step: number;
      zone: ResultZone;
    }
  | {
      except?: number | null;
      filter: Pred;
      set: "revealed";
      var: number;
    }
  | {
      /**
       * The destination recorded by the action, even if the object later left it.
       */
      destination?: ZoneExpr | null;
      filter: Pred;
      set: "result";
      step: number;
    }
  | {
      parts: SetExpr[];
      set: "union";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ZoneExpr".
 */
export type ZoneExpr =
  | {
      zone: "anywhere";
    }
  | {
      zone: "battlefield";
    }
  | {
      zone: "graveyards";
    }
  | {
      of: PlayerExpr;
      zone: "graveyard";
    }
  | {
      of: PlayerExpr;
      zone: "hand";
    }
  | {
      of: PlayerExpr;
      zone: "library";
    }
  | {
      zone: "exile";
    }
  | {
      zone: "stack";
    };
/**
 * The public destination whose exact successor a later instruction names.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ResultZone".
 */
export type ResultZone = "battlefield" | "exile";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Stat".
 */
export type Stat = "power" | "toughness" | "mana_value";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CounterKind".
 */
export type CounterKind =
  | {
      counter: "plus_one_plus_one";
    }
  | {
      counter: "loyalty";
    }
  | {
      counter: "minus_one_minus_one";
    }
  | {
      counter: "keyword";
      keyword: KeywordAbility;
    }
  | {
      counter: "stun";
    }
  | {
      counter: "lore";
    }
  | {
      counter: "named";
      name: string;
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "KeywordAbility".
 */
export type KeywordAbility =
  | "flash"
  | "hexproof"
  | "shroud"
  | "defender"
  | "flying"
  | "reach"
  | "vigilance"
  | "haste"
  | "lifelink"
  | "deathtouch"
  | "indestructible"
  | "trample"
  | "first strike"
  | "double strike"
  | "menace"
  | "plainswalk"
  | "islandwalk"
  | "swampwalk"
  | "mountainwalk"
  | "forestwalk"
  | "protection_from_white"
  | "protection_from_blue"
  | "protection_from_black"
  | "protection_from_red"
  | "protection_from_green"
  | "protection_from_each_color"
  | "protection_from_everything"
  | "intimidate"
  | "shadow"
  | "horsemanship"
  | "fear"
  | "skulk"
  | "flanking";
/**
 * Player counters for poison and energy (CR 107.14, 122.1f, 704.5c).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayerCounterKind".
 */
export type PlayerCounterKind = "poison" | "energy";
/**
 * The characteristic an [`Amount::Distinct`] counts the values of.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DistinctCharacteristic".
 */
export type DistinctCharacteristic = "card_type" | "basic_land_type" | "color";
/**
 * CR 725.1: a designation belongs to a player, independently of any card.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayerDesignation".
 */
export type PlayerDesignation = "monarch";
/**
 * A measurement read only as an activation begins (CR 602.5); its
 * filters contain only the atoms [`super::check_cond`] admits for it.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Measure".
 */
export type Measure =
  | {
      filter: Pred;
      measure: "opponent_controls";
    }
  | {
      filter: Pred;
      measure: "shared_name";
    }
  | {
      measure: "life_above_starting";
    }
  | {
      measure: "source_entered_this_turn";
    };
/**
 * CR 118.3, 118.12: the decision a resolving optional action or cost
 * recorded. "Does" is `Accepted`; "doesn't" is anything else (for a
 * mandatory cost, the player could not start it); "can't" is `Unable`.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StepDecision".
 */
export type StepDecision = "accepted" | "declined" | "unable";
/**
 * A conjunction of atoms. The empty predicate admits every object of the
 * zone it is evaluated in.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Pred".
 */
export type Pred = Atom[];
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SpellCostChange".
 */
export type SpellCostChange =
  | {
      increase: {
        mana: ManaCost;
      };
    }
  | {
      reduce: {
        mana: ManaCost;
      };
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "FunctioningZone".
 */
export type FunctioningZone = ("hand" | "graveyard" | "battlefield" | "stack") | "any";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HybridPayment".
 */
export type HybridPayment = "pay_two_life" | "pay_two_generic" | Color;
/**
 * Mana added to the spell's total for its mode announcement (CR 601.2b,
 * 601.2f, 702.42, 702.120).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ModeCost".
 */
export type ModeCost =
  | {
      for: "all";
      mana: ManaCost;
    }
  | {
      for: "each_beyond_first";
      mana: ManaCost;
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Instruction".
 */
export type Instruction = {
  node: Node;
  op: "kernel";
  source_block: number;
};
/**
 * Control over verbs. A node is performed in written order (CR 608.2c).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Node".
 */
export type Node =
  | {
      do: Verb;
    }
  | {
      seq: Node[];
    }
  | {
      if: {
        condition: Cond;
        otherwise?: Node | null;
        then: Node;
      };
    }
  | {
      optional: {
        chooser: PlayerExpr;
        node: Node;
      };
    }
  | {
      for_each: {
        body: Node;
        over: Domain;
        var: number;
      };
    }
  | {
      choose: {
        body: Node;
        chooser: ChoiceBy;
        domain: ChoiceDomain;
        var: number;
      };
    }
  | {
      inspect: {
        body: Node;
        source: InspectSource;
        var: number;
        viewer: PlayerExpr;
        visibility: InspectVisibility;
      };
    }
  | {
      unless_pays: {
        node: Node;
        payer: PlayerExpr;
        payment: CostTerm2;
      };
    }
  | {
      if_pays: {
        node: Node;
        payer: PlayerExpr;
        payment: CostTerm2;
        /**
         * A player who can pay must start payment.
         */
        required?: boolean;
      };
    }
  | {
      delayed: {
        /**
         * Index of the preceding instruction whose actual result supplies
         * the captured incarnations: the source its entry move returned, or
         * each token its creation made (CR 111.1, 400.7, 603.7c).
         */
        capture_from?: number | null;
        event: DelayedEvent;
        program: SpellProgram;
      };
    }
  | {
      reflexive: {
        program: SpellProgram;
        when: ReflexiveWhen;
      };
    };
/**
 * One game action. A verb acts on every member of its operands as one
 * simultaneous event unless its rule says otherwise (CR 608.2c, 101.4).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Verb".
 */
export type Verb =
  | {
      copier: PlayerExpr;
      count: Amount;
      may_retarget: boolean;
      verb: "copy_spell";
      what: Ref;
    }
  | {
      mode: RetargetMode;
      verb: "retarget_spell";
      what: Ref;
    }
  | {
      verb: "return_from_linked_exile";
    }
  | {
      designation: PlayerDesignation;
      holder: PlayerExpr;
      verb: "set_designation";
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      verb: "draw";
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      verb: "gain_life";
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      verb: "lose_life";
    }
  | {
      first: Ref;
      second: Ref;
      verb: "fight";
    }
  | {
      hits: DamageHit[];
      source: Ref;
      verb: "damage";
    }
  | {
      /**
       * CR 701.19c.
       */
      regeneration_forbidden?: boolean;
      verb: "destroy";
      what: SetExpr;
    }
  | {
      to: Destination;
      verb: "move";
      what: SetExpr;
    }
  | {
      verb: "tap";
      what: SetExpr;
    }
  | {
      verb: "untap";
      what: SetExpr;
    }
  | {
      amount: Amount;
      counter: PlayerCounterKind;
      player: PlayerExpr;
      verb: "give_counters";
    }
  | {
      parts: CounterPart[];
      verb: "put_counters";
    }
  | {
      amount: Amount;
      on: SetExpr;
      players: PlayerExpr;
      verb: "add_existing_counters";
    }
  | {
      amount: ExactQuantity;
      counter: CounterKind;
      from: Ref;
      verb: "remove_counters";
    }
  | {
      controller: PlayerExpr;
      count: Amount;
      /**
       * CR 111.1, 614.1c: the tokens enter tapped.
       */
      tapped?: boolean;
      token: TokenSpec;
      verb: "create_tokens";
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      verb: "mill";
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      until?: Pred | null;
      verb: "exile_library_top";
    }
  | {
      action: PlayAction;
      until: Until;
      verb: "grant_play";
      what: SetExpr;
    }
  | {
      action: PlayAction;
      any_number?: boolean;
      /**
       * CR 614.1a: "if that spell would be put into a graveyard, exile it
       * instead" for each spell cast this way.
       */
      graveyard_exile?: boolean;
      verb: "play";
      what: SetExpr;
      without_mana_cost?: boolean;
    }
  | {
      /**
       * Omitting the count discards the entire hand without a choice.
       */
      amount?: Amount | null;
      player: PlayerExpr;
      random?: boolean;
      verb: "discard";
      /**
       * CR 701.9a-b, 609.3: the cards to discard, with no count and no
       * choice: `player` discards those members still in their own hand,
       * in one event (another player may have chosen them).
       */
      what?: SetExpr | null;
    }
  | {
      count?: Amount | null;
      /**
       * CR 608.2h: only the highest-power members of each chooser's
       * controlled set are eligible, including every tied member.
       */
      greatest_power?: boolean;
      player: PlayerExpr;
      verb: "sacrifice";
      what: SetExpr;
    }
  | {
      player: PlayerExpr;
      production: ManaProduction;
      spend_restriction?: ManaUnitRule | null;
      verb: "add_mana";
    }
  | {
      player: PlayerExpr;
      search: SearchSpec;
      verb: "search";
    }
  | {
      verb: "counter";
      what: Ref;
    }
  | {
      amount: Amount;
      player: PlayerExpr;
      verb: "additional_land_plays";
    }
  | {
      to: Ref;
      verb: "attach";
      what: Ref;
    }
  | {
      changes: Change[];
      until: Until;
      verb: "continuous";
      what: SetExpr;
    }
  | {
      affects: CombatProhibitionScope;
      restriction: CombatRequirement;
      until: Until;
      verb: "restrict_combat";
    }
  | {
      rule: ReplacementRule;
      until: Until;
      verb: "install_replacement";
    }
  | {
      rule: InstallableRule;
      until: Until;
      verb: "install_rule";
    }
  | {
      change: FaceChange;
      verb: "change_face";
      what: Ref;
    }
  | {
      amount: Amount;
      destination: LibraryPartitionDestination;
      player: PlayerExpr;
      verb: "partition_library_top";
    }
  | {
      player: PlayerExpr;
      verb: "shuffle";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "RetargetMode".
 */
export type RetargetMode = "choose_new" | "change_all";
/**
 * Who or what damage is dealt to (CR 120.1-120.3).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageTo".
 */
export type DamageTo =
  | {
      to: "ref";
      who: Ref;
    }
  | {
      players: PlayerExpr;
      to: "players";
    }
  | {
      set: SetExpr;
      to: "objects";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Destination".
 */
export type Destination =
  | {
      to: "exile";
    }
  | {
      to: "exile_until_source_leaves";
    }
  | {
      to: "exile_linked_to_source";
    }
  | {
      to: "owner_hand";
    }
  | {
      to: "owner_library_top";
    }
  | {
      to: "owner_library_bottom";
    }
  | {
      to: "owner_library_bottom_random";
    }
  | {
      to: "owner_library_shuffled";
    }
  | {
      to: "one_tapped_rest_owner_hand";
    }
  | {
      to: "owner_graveyard";
    }
  | {
      controller: PlayerExpr;
      tapped?: boolean;
      to: "battlefield";
    }
  | {
      exile_on_leave: boolean;
      haste: boolean;
      to: "battlefield_with_effects";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TokenSpec".
 */
export type TokenSpec =
  | {
      spec: CreatureToken;
      token: "creature";
    }
  | {
      kind: PredefinedToken;
      token: "predefined";
    }
  | {
      original: Ref;
      token: "copy";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PredefinedToken".
 */
export type PredefinedToken = "treasure" | "gold" | "food" | "clue" | "blood";
/**
 * CR 305.1, 601.2, 611.2: what a permission to play an exiled card allows.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayAction".
 */
export type PlayAction = "play" | "cast";
/**
 * How long a continuous effect lasts (CR 611.2a-b).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Until".
 */
export type Until =
  | "end_of_combat"
  | "end_of_turn"
  | "controller_next_turn"
  | "end_of_controller_next_turn"
  | {
      as_long_as: {
        cond: Cond;
      };
    }
  | "indefinite";
/**
 * CR 106.1, 106.4: the mana added by one resolving instruction.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaProduction".
 */
export type ManaProduction =
  | {
      mana: "fixed";
      symbols: Color[];
    }
  | {
      count: Amount;
      mana: "repeated";
      symbols: Color[];
    }
  | {
      mana: "bundles";
      options: Color[][];
    }
  | {
      mana: "any_color";
    }
  | {
      mana: "source_chosen_color";
    }
  | {
      mana: "commander_color";
    }
  | {
      amount: ExactQuantity;
      colors: Color[];
      mana: "choose";
      source_chosen?: boolean;
    }
  | {
      mana: "choose_devotion";
    }
  | {
      colors_only: boolean;
      controller: ManaLandController;
      mana: "lands_could_produce";
    }
  | {
      mana: "event_produced_type";
    }
  | {
      condition: ManaReplacementCondition;
      mana: "instead";
      original: ManaProduction;
      replacement: ManaProduction;
    };
/**
 * Whose lands a "could produce" ability inspects, relative to the mana
 * ability's controller (CR 109.5, 102.3).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaLandController".
 */
export type ManaLandController = "you" | "opponents";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaReplacementCondition".
 */
export type ManaReplacementCondition =
  | {
      condition: Cond;
      test: "controlled";
    }
  | {
      test: "land_played_this_turn";
    };
/**
 * CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaSpendEffect".
 */
export type ManaSpendEffect =
  | {
      effect: "cannot_be_countered";
      spell: Pred;
    }
  | {
      ability: number;
      effect: "trigger";
      origin?: ManaOrigin | null;
    };
/**
 * CR 712.8a,d-f and 715.4: a two-part card has its front (or normal)
 * characteristics until its back face (or Adventure) is chosen for the
 * stack or battlefield, or the permanent transforms.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CardFace".
 */
export type CardFace = "front" | "back";
/**
 * CR 601.2h, 602.2b, 608.2d: purchases whose cost a mana unit can pay.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaSpendPermit".
 */
export type ManaSpendPermit =
  | {
      filter: Pred;
      purchase: "spell";
    }
  | {
      battlefield: boolean;
      purchase: "activation";
      source: Pred;
    }
  | {
      purchase: "resolution";
    };
/**
 * The zone of its chooser that a [`SearchSpec`] selects from (CR 400.1).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SelectionZone".
 */
export type SelectionZone = "library" | "hand" | "graveyard";
/**
 * Additional criteria for the cards found in one hidden library search
 * (CR 608.2c, 701.23a–b, 701.23h).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SearchGroup".
 */
export type SearchGroup =
  | "different_names"
  | {
      separate: {
        slots: Pred[];
      };
    }
  | "shared_land_type";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Change".
 */
export type Change =
  | {
      change: "power_toughness";
      power: Amount;
      toughness: Amount;
    }
  | {
      change: "set_power_toughness";
      power?: Amount | null;
      toughness?: Amount | null;
    }
  | {
      change: "add_keywords";
      keywords: KeywordAbility[];
    }
  | {
      change: "remove_keywords";
      keywords: KeywordAbility[];
    }
  | {
      change: "remove_all_abilities";
      except_own_grants: boolean;
    }
  | {
      change: "forbid_keywords";
      keywords: KeywordAbility[];
    }
  | {
      ability: GrantedAbility;
      change: "grant_ability";
    }
  | {
      change: "set_colors";
      colors: Color[];
    }
  | {
      change: "add_types";
      kinds: CardKind[];
    }
  | {
      change: "subtypes";
      family: SubtypeFamily;
      op: SubtypeOp;
      subtypes: string[];
    }
  | {
      change: "set_card_types";
      kinds: CardKind[];
    }
  | {
      change: "remove_card_types";
      kinds: CardKind[];
    }
  | {
      change: "all_creature_types";
    }
  | {
      change: "controller";
      player: PlayerExpr;
    };
/**
 * A quoted ability a layer-6 effect grants (CR 113.10, 613.1f).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "GrantedAbility".
 */
export type GrantedAbility =
  | {
      ability: ManaAbility;
      kind: "mana";
    }
  | {
      ability: ActivatedAbility;
      kind: "activated";
    }
  | {
      ability: TriggeredAbility;
      kind: "triggered";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaActivationRestriction".
 */
export type ManaActivationRestriction = "once_each_turn";
/**
 * CR 603.2: an ordinary triggered ability's event, and the intervening
 * "if" it checks when the event occurs and again as it resolves (CR 603.4).
 * [`kir::check_event`] admits the pattern and [`kir::check_cond`] at the
 * trigger site the condition.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TriggerCondition".
 */
export type TriggerCondition = {
  event: {
    intervening_if?: Cond | null;
    /**
     * CR 603.2: a condition of the triggering occurrence itself, read
     * once as the event occurs: a turn ordinal, or a printed "while"
     * ([`kir::check_trigger_gate`]). Never beside `intervening_if`.
     */
    match_if?: Cond | null;
    /**
     * "This ability triggers only once each turn": each incarnation of
     * the source triggers this ability at most once per turn (CR 400.7).
     */
    once_each_turn?: boolean;
    pattern: EventPattern;
    /**
     * "[Event] during your turn": the event occurs while the ability's
     * controller is the active player (CR 102.1, 500.1).
     */
    your_turn?: boolean;
  };
};
/**
 * One event an ordinary triggered ability triggers on (CR 603.2).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EventPattern".
 */
export type EventPattern =
  | {
      counter: CounterKind;
      event: "counter_threshold";
      increasing: boolean;
      object: Pred;
      threshold: number;
    }
  | {
      counter: CounterKind;
      event: "counters_placed";
      object: Pred;
      placer?: PlayerExpr | null;
    }
  | {
      event: "enters";
      object: Pred;
    }
  | {
      event: "dies";
      object: Pred;
    }
  | {
      /**
       * CR 106.12, 106.12a: qualify the tap by the mana it produced
       * as its own ability's cost. Match at production, after the tap.
       */
      activator?: PlayerExpr | null;
      event: "becomes_tapped";
      object: Pred;
    }
  | {
      event: "turned_face_up";
      object: Pred;
    }
  | {
      attacker: Pred;
      defender?: AttackDefenderTest | null;
      event: "attacks";
    }
  | {
      attackers: Pred;
      cmp: Cmp;
      count: number;
      defender?: AttackDefenderTest | null;
      event: "attack_declaration";
      per_defender?: boolean;
      player: PlayerExpr;
    }
  | {
      attacker: Pred;
      event: "attacks_alone";
    }
  | {
      attacker: Pred;
      event: "attacks_with_greater_power";
    }
  | {
      attacker: Pred;
      event: "attacks_unblocked";
    }
  | {
      caster: PlayerExpr;
      event: "cast";
      spell: Pred;
      /**
       * CR 115.1, 601.2c: "a spell that targets a [filtered permanent]":
       * some permanent the spell targets as it becomes cast matches.
       */
      target?: Pred;
      /**
       * CR 115.1, 601.2c: "a spell that targets this [permanent]": the
       * source is among the permanents the spell targets as it becomes
       * cast.
       */
      targets_source?: boolean;
    }
  | {
      event: "mana_spent";
      spell: Pred;
    }
  | {
      by: PlayerExpr;
      event: "becomes_target";
      kind: TargetingKind;
      object: Pred;
    }
  | {
      event: "draws";
      player: PlayerExpr;
    }
  | {
      event: "gains_life";
      player: PlayerExpr;
    }
  | {
      event: "sacrifices";
      object: Pred;
      player: PlayerExpr;
    }
  | {
      card?: Pred;
      cycled?: boolean;
      event: "discards";
      player: PlayerExpr;
    }
  | {
      event: "leaves_battlefield";
      object: Pred;
      /**
       * "Leaves the battlefield without dying": not put into a graveyard
       * from the battlefield (CR 700.4).
       */
      without_dying?: boolean;
    }
  | {
      blocker: Pred;
      event: "blocks";
    }
  | {
      attacker: Pred;
      event: "becomes_blocked";
    }
  | {
      attacker: Pred;
      blocker: Pred;
      event: "blocking_pair";
      subject: BlockingSubject;
    }
  | {
      combat: boolean;
      event: "is_dealt_damage";
      object: Pred;
    }
  | {
      active: PlayerExpr;
      event: "step_begins";
      step: BeginningStep;
    }
  | {
      combat: boolean;
      event: "deals_damage";
      permanent_recipient?: Pred | null;
      recipient?: PlayerExpr | null;
      source: Pred;
    }
  | {
      by: EventGroupBy;
      event: "grouped";
      pattern: EventPattern;
    }
  | {
      event: "any_of";
      first: EventPattern;
      second: EventPattern;
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "AttackPlayerTest".
 */
export type AttackPlayerTest =
  | {
      test: "player";
      who: PlayerExpr;
    }
  | {
      test: "attached_player";
    }
  | {
      test: "most_life";
    };
/**
 * CR 115.1: the kind of stack object that announced a target.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TargetingKind".
 */
export type TargetingKind = "spell" | "ability" | "spell_or_ability";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "BlockingSubject".
 */
export type BlockingSubject = "attacker" | "blocker";
/**
 * Exact step predicates; delayed and conditional boundaries are excluded.
 * CR 503-507, 511-513: the beginning of the upkeep, draw, beginning of
 * combat, end of combat and end steps, and of the precombat and postcombat
 * main phases. A turn has one combat phase, so its postcombat main phase is
 * its second main phase (CR 505.1a).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "BeginningStep".
 */
export type BeginningStep =
  "precombat_main" | "upkeep" | "draw" | "end" | "beginning_of_combat" | "end_of_combat" | "postcombat_main";
/**
 * CR 603.2c, 700.1: which matching members make one occurrence.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EventGroupBy".
 */
export type EventGroupBy = "event" | "recipient" | "source";
/**
 * The card type a subtype correlates with (CR 205.3d, 205.3i).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SubtypeFamily".
 */
export type SubtypeFamily = "creature" | "land";
/**
 * Whether a subtype change adds to or replaces a family's subtypes.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SubtypeOp".
 */
export type SubtypeOp = "add" | "set";
/**
 * CR 611.2c: a rules restriction can name one exact object or apply to a
 * live class of creatures. It does not grant or remove an ability.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CombatProhibitionScope".
 */
export type CombatProhibitionScope =
  | {
      scope: "target";
      target: Ref;
    }
  | {
      scope: "creatures";
    }
  | {
      scope: "creatures_without_flying";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CombatRequirement".
 */
export type CombatRequirement =
  | (
      | "cant_attack"
      | "cant_block"
      | "cant_attack_or_block"
      | "cant_be_blocked"
      | "can_block_only_flying"
      | "attack_each_combat"
      | "assign_combat_damage_with_toughness"
      | "unlimited_blocks"
    )
  | {
      additional_blocks: number;
    }
  | "attack_as_though_no_defender";
/**
 * A replacement effect installed by a resolving instruction.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ReplacementRule".
 */
export type ReplacementRule =
  | {
      event: "damage";
      prevention: ResolvedPrevention;
    }
  | {
      event: "destruction";
      what: SetExpr;
    }
  | {
      affects: Scope;
      event: "move";
      from?: ZoneExpr | null;
      instead: Destination;
      to: ZoneExpr;
    };
/**
 * CR 609.7a, 611.2c: the sources whose damage a resolved prevention
 * prevents. `One` is an announced object, bound at resolution; `Matching`
 * is read from the damage source when the damage would be dealt, since
 * prevention modifies no characteristics.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PreventionSources".
 */
export type PreventionSources =
  | {
      object: Ref;
      sources: "one";
    }
  | {
      filter: Pred;
      sources: "matching";
    };
/**
 * CR 120.2, 510.2: the damage a damage rule or prevention effect watches.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageKindFilter".
 */
export type DamageKindFilter = "all" | "combat" | "noncombat";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PreventionShield".
 */
export type PreventionShield =
  | {
      shield: "all";
    }
  | {
      amount: ExactQuantity;
      shield: "next";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Scope".
 */
export type Scope =
  | {
      scope: "source";
    }
  | {
      filter: Pred;
      /**
       * CR 611.3a, 613.1: the variable bound to each object a static
       * continuous effect applies to while its changes are read
       * (`Ref::BoundVar`), as in "its mana value". Only a static
       * `Continuous` effect's `affects` binds one.
       */
      member?: number | null;
      scope: "matching";
    };
/**
 * CR 611.2a-c: a rule a resolving instruction installs for a duration.
 * Each arm carries the payload of the static rule it shares readers with
 * (`StaticRule::PlayerRestriction`, `DamageCantBePrevented`,
 * `ActivationProhibition`). The affected
 * players are read once, as the rule is installed (CR 608.2h); the compiler
 * admits only player sets no game event can grow, since a rules-changing
 * effect is not locked to its first players (CR 611.2c).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "InstallableRule".
 */
export type InstallableRule =
  | {
      action: PlayerAction;
      player: PlayerExpr;
      rule: "player";
    }
  | {
      event: DamageEvent;
      rule: "damage_cant_be_prevented";
    }
  | {
      abilities: ActivationBan;
      affects: Ref;
      rule: "activation";
    };
/**
 * CR 101.2: an action a player rule says a player can't take. Each is
 * enforced where the action would happen.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayerAction".
 */
export type PlayerAction = "gain_life" | "lose_life" | "lose_game" | "win_game";
/**
 * CR 602.5, 605.1a: the activated abilities a prohibition forbids. The
 * wider ban orders greater, so several prohibitions combine by `max`.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ActivationBan".
 */
export type ActivationBan = "non_mana" | "all";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "FaceChange".
 */
export type FaceChange = "other_printed_face" | "reveal_front";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "LibraryPartitionDestination".
 */
export type LibraryPartitionDestination = "bottom" | "graveyard";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Domain".
 */
export type Domain =
  | {
      over: "players";
      players: PlayerExpr;
    }
  | {
      over: "objects";
      set: SetExpr;
    };
/**
 * Who settles a resolving [`Node::Choose`].
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ChoiceBy".
 */
export type ChoiceBy =
  | {
      by: "decision";
      player: PlayerExpr;
    }
  | {
      by: "random";
      player: PlayerExpr;
    };
/**
 * CR 608.2d: what a resolving [`Node::Choose`] chooses from.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ChoiceDomain".
 */
export type ChoiceDomain =
  | {
      domain: "objects";
      maximum: Amount;
      minimum: Amount;
      set: SetExpr;
    }
  | {
      domain: "players";
      maximum: Amount;
      minimum: Amount;
      players: PlayerExpr;
    }
  | {
      domain: "value";
      kind: ValueDomain;
    }
  | {
      domain: "instructions";
      options: Node[];
    };
/**
 * The kinds of value a resolution choice names.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ValueDomain".
 */
export type ValueDomain =
  | {
      value: "creature_type";
    }
  | {
      among: CardTypeName[];
      value: "card_type";
    }
  | {
      called: boolean;
      value: "coin";
    };
/**
 * CR 205.2a: the card types a Commander object can have, including those
 * no admitted object has (battle and kindred cards are rejected at
 * admission, so naming one matches nothing).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CardTypeName".
 */
export type CardTypeName =
  "artifact" | "battle" | "creature" | "enchantment" | "instant" | "kindred" | "land" | "planeswalker" | "sorcery";
/**
 * CR 701.20a, 701.20e: the cards an [`Node::Inspect`] shows.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "InspectSource".
 */
export type InspectSource =
  | {
      count: number;
      from: "library_top";
      player: PlayerExpr;
      until?: RevealUntil | null;
    }
  | {
      from: "hand";
      player: PlayerExpr;
    }
  | {
      from: "objects";
      set: SetExpr;
    };
/**
 * CR 701.20a, 701.20e: who an [`Node::Inspect`] shows its cards to.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "InspectVisibility".
 */
export type InspectVisibility = "public" | "private";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CostTerm2".
 */
export type CostTerm2 =
  | {
      cost: ManaRequirement;
      term: "mana";
    }
  | {
      term: "tap_source";
    }
  | {
      cost: ObjectCost;
      term: "object";
    }
  | {
      amount: Amount;
      term: "pay_life";
    }
  | {
      cost: RemoveCounterCost;
      term: "remove_source_counters";
    }
  | {
      change: ExactQuantity;
      term: "loyalty";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ReflexiveWhen".
 */
export type ReflexiveWhen =
  | {
      performed: "paid";
    }
  | {
      performed: "performed";
      step: number;
    };
/**
 * Permanent resolution is distinct from an empty instruction program.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SpellResolution".
 */
export type SpellResolution = "instructions" | "permanent";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Chooser".
 */
export type Chooser = "controller";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TargetDomain".
 */
export type TargetDomain =
  | (
      | "battlefield_permanent"
      | "controlled_battlefield_permanent"
      | "own_graveyard_creature_card"
      | "own_graveyard_card"
      | "opponent_player"
      | "player_or_planeswalker"
      | "any_player"
    )
  | {
      player_graveyard_cards: {
        maximum: number;
        owner_slot: number;
      };
    }
  | {
      graveyard_card: {
        opponents_only: boolean;
      };
    }
  | {
      stack: {
        classes: StackTargetClass[];
        /**
         * A restriction on the spell alternative (CR 115.1, 202.3).
         * Ability alternatives have no spell characteristics.
         */
        predicate?: Pred | null;
        /**
         * CR 115.7a: exact number of targets announced by the spell.
         */
        target_count?: number | null;
      };
    }
  | "stack_or_battlefield"
  | "any_damage_target";
/**
 * CR 112.1, 113.1c, 115.1: the sorts of objects that may be targets on the
 * stack. An activated mana ability never becomes a stack object (CR 605.3b).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StackTargetClass".
 */
export type StackTargetClass = "spell" | "activated_ability" | "triggered_ability";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CreaturePowerFilter".
 */
export type CreaturePowerFilter =
  | {
      comparison: "at_least";
      value: ExactQuantity;
    }
  | {
      comparison: "at_most";
      value: ExactQuantity;
    }
  | {
      comparison: "less_than_source";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EvaluationStage".
 */
export type EvaluationStage = "announcement";
/**
 * Supported announcement timing; permissions are checked by the runtime.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SpellTiming".
 */
export type SpellTiming = "instant" | "main_phase";
/**
 * CR 601.2b-c: the sole occurrence's cardinality at announcement.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "VariableTargetCount".
 */
export type VariableTargetCount = "any" | "exactly_x" | "up_to_x";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ActivationWindow".
 */
export type ActivationWindow =
  ("your_turn" | "your_upkeep" | "your_turn_before_attackers") | "combat" | "end_of_combat" | "not_your_turn";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Capability".
 */
export type Capability =
  | (
      | "predefined_artifact_tokens_v1"
      | "player_graveyard_shuffle_v1"
      | "protection_from_everything_v1"
      | "basic_landwalk_v1"
      | "evasion_keywords_v1"
      | "fixed_color_protection_v1"
      | "cast_history_v1"
      | "cast_mana_value_sweep_v1"
      | "cast_trigger_v1"
      | "cast_color_predicate_v1"
      | "cast_subtype_predicate_v1"
      | "source_tap_trigger_v1"
      | "attack_trigger_v1"
      | "damage_trigger_v1"
      | "source_damage_trigger_v2"
      | "event_player_discard_v1"
      | "event_player_sacrifice_v1"
      | "filtered_damage_trigger_v1"
      | "damage_controller_discard_v1"
      | "event_player_recipient_v1"
      | "untap_controller_lands_v1"
      | "step_beginning_trigger_v1"
      | "enters_tapped_v1"
      | "entry_life_payment_v1"
      | "entry_reveal_v1"
      | "conditional_entry_tapped_v1"
      | "entry_counters_v1"
      | "entry_choice_v1"
      | "typed_nonbasic_intrinsic_mana_v1"
      | "flash_v1"
      | "enter_as_copy_of_permanent_entered_this_turn_v1"
      | "cast_artifact_v1"
      | "permanent_mana_v1"
      | "composite_activation_cost_v1"
      | "order_costs_v1"
      | "cast_enchantment_v1"
      | "planeswalker_v1"
      | "temporary_power_toughness_v1"
      | "temporary_combat_prohibition_v1"
      | "resolved_control_v1"
      | "resolved_characteristics_v1"
      | "normal_layout_v1"
      | "modal_double_faced_v1"
      | "basic_land_mana_v1"
      | "land_play_v1"
      | "base_creature_v1"
      | "commander_identity_v1"
      | "cast_instant_v1"
      | "cast_creature_v1"
      | "creature_target_v1"
      | "tapped_permanent_target_v1"
      | "power_filtered_removal_v1"
      | "untap_permanent_v1"
      | "optional_object_target_v1"
      | "tap_permanent_v1"
      | "activated_tap_permanent_v1"
      | "activated_creature_tap_v1"
      | "tap_source_destroy_v1"
      | "tap_source_untap_creature_v1"
      | "activated_permanent_owner_hand_v1"
      | "activated_artifact_draw_v1"
      | "owner_hand_move_v1"
      | "permanent_owner_hand_move_v1"
      | "cast_sorcery_v1"
      | "owner_library_top_move_v1"
      | "activated_ability_v1"
      | "sacrifice_source_cost_v1"
      | "controller_draw_v1"
      | "fixed_mill_program_v1"
      | "controller_counted_draw_v1"
      | "controller_discard_v1"
      | "opponent_target_v1"
      | "target_player_sacrifice_creature_v1"
      | "stack_spell_target_v1"
      | "stack_ability_target_v1"
      | "counter_stack_object_v1"
      | "retarget_spell_v1"
      | "regeneration_shield_v1"
      | "resolved_move_replacement_v1"
      | "controlled_creature_spell_copy_v1"
      | "tap_source_cost_v1"
      | "pay_life_cost_v1"
      | "mana_activation_cost_v1"
      | "discard_source_cost_v1"
      | "exile_source_cost_v1"
      | "chosen_object_cost_v1"
      | "vehicle_v1"
      | "any_damage_target_v1"
      | "player_or_planeswalker_target_v1"
      | "any_player_target_v1"
      | "noncombat_damage_v1"
      | "life_gain_v1"
      | "life_loss_v1"
      | "kernel_control_v1"
      | "resolution_object_choice_v1"
      | "target_characteristics_v1"
      | "optional_target_group_v1"
      | "triggered_ability_v1"
      | "self_enters_battlefield_v1"
      | "other_creature_enters_battlefield_v1"
      | "entry_graveyard_exile_v1"
      | "controlled_land_entry_v1"
      | "creature_dies_v1"
      | "self_dies_v1"
      | "intervening_if_v1"
      | "resolution_trigger_v1"
      | "modal_choice_v1"
      | "defender_v1"
      | "flying_v1"
      | "reach_v1"
      | "vigilance_v1"
      | "haste_v1"
      | "lifelink_v1"
      | "deathtouch_v1"
      | "indestructible_v1"
      | "activated_source_keyword_grant_v1"
      | "trample_v1"
      | "first_strike_v1"
      | "double_strike_v1"
      | "menace_v1"
      | "fight_v1"
      | "populate_v1"
      | "player_counters_v1"
      | "proliferate_v1"
      | "creature_tokens_v1"
      | "multi_type_creature_tokens_v1"
      | "plus_one_counters_v1"
      | "saga_v1"
      | "destroy_creature_v1"
      | "graveyard_recursion_v1"
      | "own_graveyard_card_return_v1"
      | "graveyard_card_target_v1"
      | "search_library_top_v1"
      | "search_split_basic_lands_v1"
      | "owner_library_bottom_move_v1"
      | "owner_library_shuffle_move_v1"
      | "creature_anthem_v1"
      | "continuous_statics_v1"
      | "rule_statics_v1"
      | "target_player_draw_v1"
      | "attachments_v1"
      | "permanent_removal_v1"
      | "sacrifice_v1"
      | "fixed_artifact_sacrifice_cost_v1"
      | "board_wipes_v1"
      | "self_spell_protection_v1"
      | "stack_action_restriction_v1"
      | "graveyard_play_permission_v1"
      | "player_attachments_v1"
      | "linked_zone_return_v1"
      | "player_designation_v1"
      | "announced_x_draw_v1"
      | "announced_x_effects_v1"
      | "target_player_discard_v1"
      | "random_player_discard_v1"
      | "composed_ability_v1"
    )
  | "sacrifice_source_v1"
  | "face_down_cast_v1"
  | "damage_prevention_v1"
  | "damage_budget_prevention_v1"
  | "static_damage_replacement_v1"
  | "quantity_replacement_v1"
  | "unpreventable_damage_v1"
  | "activation_prohibition_v1"
  | "player_restriction_v1"
  | "characteristic_power_toughness_v1"
  | "transforming_double_faced_v1"
  | "adventurer_v1"
  | "split_v1"
  | "transform_source_v1"
  | "coin_flip_v1"
  | "counted_target_group_v1"
  | "event_trigger_v1"
  | "trigger_turn_history_v1"
  | "trigger_event_condition_v1"
  | "flanking_v1"
  | "source_relative_power_target_v1"
  | "minus_one_counters_v1"
  | "keyword_counters_v1"
  | "stun_counters_v1"
  | "named_counters_v1"
  | "resolution_card_choice_v1"
  | "granted_mana_abilities_v1"
  | "granted_activated_abilities_v1"
  | "exile_play_permission_v1"
  | "resolution_cast_v1"
  | "library_exile_until_v1";
/**
 * The printed keyword that lets a card be cast face down (CR 702.37a-b).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "FaceDownKind".
 */
export type FaceDownKind = "morph" | "megamorph";
/**
 * How the two printed parts of one physical card relate (CR 712, 715).
 * <https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt>
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "FaceLayout".
 */
export type FaceLayout = "single" | "modal_double_faced" | "transforming" | "adventurer" | "split";
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StaticEffect".
 */
export type StaticEffect =
  | {
      choose_on_entry: {
        choice: EntryChoiceSpec;
      };
    }
  | {
      enters_tapped: {
        affects: Scope;
        condition?: Cond | null;
      };
    }
  | {
      pay_life_or_enter_tapped: {
        amount: ExactQuantity;
      };
    }
  | {
      reveal_or_enter_tapped: {
        filter: Pred;
      };
    }
  | {
      enters_with_counters: {
        count: ExactQuantity;
        kind: CounterKind;
        per?: SetExpr | null;
      };
    }
  | {
      enters_with_announced_x_counters: {
        kind: CounterKind;
      };
    }
  | {
      enters_with_cost_counters: {
        count: ExactQuantity;
        identity: string;
        kind: CounterKind;
        per_payment: boolean;
      };
    }
  | {
      continuous: {
        affects: Scope;
        changes: Change[];
        condition?: Cond | null;
      };
    }
  | {
      rule: {
        condition?: Cond | null;
        rule: StaticRule;
      };
    }
  | {
      define_power_toughness: {
        power?: Amount | null;
        toughness?: Amount | null;
      };
    };
/**
 * CR 614.1c, 614.12: a public value chosen by the entering controller.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EntryChoiceSpec".
 */
export type EntryChoiceSpec =
  | {
      choose: "color";
      excluding?: Color[];
    }
  | {
      choose: "creature_type";
    }
  | {
      choose: "player";
      opponent: boolean;
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StaticRule".
 */
export type StaticRule =
  | {
      affects: Scope;
      requirement: CombatRequirement;
      rule: "combat";
    }
  | {
      affects: Scope;
      rule: "cant_be_countered";
    }
  | {
      rule: "restrict_stack_actions";
    }
  | {
      effect: ReplacementRule;
      rule: "replacement";
    }
  | {
      affects: Scope;
      caster: PlayerExpr;
      change: SpellCostChange;
      multiplier?: Amount | null;
      rule: "spell_cost";
    }
  | {
      change: HandSizeChange;
      player: PlayerExpr;
      rule: "maximum_hand_size";
    }
  | {
      allowance: Allowance;
      player: PlayerExpr;
      rule: "additional_land_plays";
    }
  | {
      action: PlayAction;
      affects: Scope;
      rule: "play_permission";
      use_limit?: TurnUseLimit | null;
      zone: PlayZone;
    }
  | {
      affects: Scope;
      caster: PlayerExpr;
      rule: "cast_as_though_flash";
    }
  | {
      affects: Scope;
      restriction: BlockRestriction;
      rule: "block";
    }
  | {
      affects: Scope;
      defender: PlayerExpr;
      planeswalkers?: boolean;
      rule: "attack_restriction";
    }
  | {
      affects: Scope;
      defender: PlayerExpr;
      mana: ManaCost;
      multiplier?: Amount | null;
      planeswalkers?: boolean;
      rule: "attack_cost";
    }
  | {
      event: DamageEvent;
      prevent: PreventionAmount;
      rule: "prevent_damage";
    }
  | {
      event: DamageEvent;
      rule: "redirect_damage";
      to: Ref;
    }
  | {
      change: DamageModification;
      event: DamageEvent;
      rule: "modify_damage";
    }
  | {
      change: QuantityModification;
      event: QuantityEvent;
      rule: "modify_quantity";
    }
  | {
      event: DamageEvent;
      rule: "damage_cant_be_prevented";
    }
  | {
      abilities: ActivationBan;
      affects: Scope;
      rule: "activation_prohibition";
    }
  | {
      action: PlayerAction;
      player: PlayerExpr;
      rule: "player_restriction";
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HandSizeChange".
 */
export type HandSizeChange =
  | "unlimited"
  | {
      set: {
        size: ExactQuantity;
      };
    }
  | {
      adjust: {
        delta: ExactQuantity;
      };
    };
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Allowance".
 */
export type Allowance =
  | "unlimited"
  | {
      additional: {
        count: ExactQuantity;
      };
    };
/**
 * CR 400.7, 611.2: zone from which a resolved play permission applies.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PlayZone".
 */
export type PlayZone = "exile" | "own_graveyard";
/**
 * CR 509.1b: per-pair and per-attacker block restrictions.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "BlockRestriction".
 */
export type BlockRestriction =
  | {
      filter: Pred;
      only: boolean;
      restriction: "blockers";
    }
  | {
      filter: Pred;
      only: boolean;
      restriction: "attackers";
    }
  | {
      count: number;
      restriction: "at_most";
    }
  | {
      count: number;
      restriction: "at_least";
    };
/**
 * CR 615.1, 615.10: how much of one damage event a prevention prevents.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PreventionAmount".
 */
export type PreventionAmount =
  | {
      prevent: "all";
    }
  | {
      amount: ExactQuantity;
      prevent: "up_to";
    }
  | {
      prevent: "half";
      round_up: boolean;
    };
/**
 * CR 614.1a: the replaced damage amount.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageModification".
 */
export type DamageModification =
  | {
      change: "multiply";
      factor: ExactQuantity;
    }
  | {
      amount: ExactQuantity;
      change: "add";
    };
/**
 * CR 614.1a, 614.5: a quantity change a replacement makes to the
 * number of cards drawn, tokens created, counters put or life gained.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "QuantityModification".
 */
export type QuantityModification =
  | {
      amount: ExactQuantity;
      operation: "add";
    }
  | {
      factor: ExactQuantity;
      operation: "multiply";
    }
  | {
      operation: "skip";
    };
/**
 * The event a quantity replacement watches (CR 111.1, 121.2a, 122.6, 614.1a).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "QuantityEvent".
 */
export type QuantityEvent =
  | {
      event: "draw_cards";
      max_hand_size?: number | null;
    }
  | {
      event: "draw_from_empty_library";
    }
  | {
      event: "gain_life";
    }
  | {
      event: "create_tokens";
      origin: ReplacementOrigin;
    }
  | {
      counter?: CounterKind | null;
      event: "put_counters";
      origin: ReplacementOrigin;
      recipients: CounterRecipients;
    }
  | {
      event: "produce_mana";
    };
/**
 * CR 614.16: whether a quantity replacement watches only events a resolving
 * spell or ability, or another replacement, produces, or any event
 * including costs and rules actions.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ReplacementOrigin".
 */
export type ReplacementOrigin = "effect" | "any";
/**
 * CR 122.1: the permanents whose counters a quantity replacement watches,
 * always among those the static's controller controls.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CounterRecipients".
 */
export type CounterRecipients = "permanents" | "creatures";

/**
 * Only public open-decklist facts. No seed, private profile digest or state ID.
 */
export interface PublicManifest {
  catalog: Catalog;
  catalog_sha256: string;
  /**
   * @minItems 4
   * @maxItems 4
   */
  decks: [Decklist, Decklist, Decklist, Decklist];
  engine_build_id: string;
  match_id: string;
  profile: string;
  protocol_version: number;
  server_build_id: string;
  starting_player: number;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Catalog".
 */
export interface Catalog {
  definitions: Definition[];
  rules_edition: string;
  rules_sha256: string;
  schema_version: 1;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Definition".
 */
export interface Definition {
  activated?: ActivatedAbility[];
  /**
   * CR 118.9, 601.2b: a printed alternative cost (evoke, CR 702.74a) the
   * caster may announce instead of the mana cost when casting from hand
   * or the command zone, or under a normal exile-cast permission when the
   * alternative changes the program. Its identity names the keyword.
   */
  alternative_cost?: OptionalAdditionalManaCost | null;
  /**
   * Instructions and targets for the same spell when its alternative
   * casting cost changes the rules text (CR 612, 702.96a).
   */
  alternative_spell?: SpellProgram | null;
  /**
   * The other printed part of a two-part card: a double-faced card's back
   * face, an adventurer's Adventure, or a split card's right half. Only the root
   * definition owns it.
   */
  back_face?: Definition | null;
  capabilities: Capability[];
  characteristics: Characteristics;
  convoke?: boolean;
  delve?: boolean;
  /**
   * CR 702.138a: the escape cost of a cast from its owner's graveyard.
   */
  escape?: EscapeCost | null;
  /**
   * CR 702.37a-b: the morph or megamorph ability of this card.
   */
  face_down?: FaceDownCast | null;
  /**
   * CR 702.34a: "Flashback [cost]": this instant or sorcery may be cast
   * from its owner's graveyard for this mana instead of its mana cost,
   * and is exiled whenever it would leave the stack.
   */
  flashback?: ManaCost | null;
  /**
   * CR 601.2h, 702.34a, 702.133a: nonmana costs of the printed graveyard route.
   */
  graveyard_costs?: CostTerm[];
  improvise?: boolean;
  intrinsic_zone: FunctioningZone | null;
  keywords?: KeywordAbility[];
  /**
   * How `back_face` relates to this front face.
   */
  layout?: FaceLayout;
  mana_abilities?: ManaAbility[];
  modal_spell?: ModalSpell | null;
  name: string;
  oracle_id: string;
  provenance: SourceProvenance;
  /**
   * CR 702.81a: this instant or sorcery may also be cast from its owner's
   * graveyard by discarding a land card as an additional cost.
   */
  retrace?: boolean;
  /**
   * Offline compiler-owned labels; absent on historical IR and synthetic definitions.
   */
  source_labels?: SourceLabels | null;
  spell: SpellProgram | null;
  static_abilities?: StaticAbility[];
  triggered?: TriggeredAbility[];
  x_mana_cost?: boolean;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ActivatedAbility".
 */
export interface ActivatedAbility {
  cost: CostTerm[];
  /**
   * CR 601.2f, 602.2b: "This ability costs [mana] more/less to activate",
   * in printed order, locked into the total as the activation begins.
   */
  cost_changes?: ActivationCostChange[];
  functioning_zone: FunctioningZone;
  /**
   * CR 107.4e-f, 602.2b: two-color hybrid and single-color Phyrexian
   * symbols of the mana cost, in printed order, each announced as one of
   * its alternatives before targets.
   */
  hybrid_mana?: ColorHybridSymbol[];
  /**
   * CR 602.2b, 700.2: a modal ability chooses its modes as it is
   * activated; `program` then carries timing only.
   */
  modal?: ModalSpell | null;
  program: SpellProgram;
  restriction?: ActivationRestriction | null;
  /**
   * CR 107.3a, 602.2b: the mana cost begins with one `{X}`, announced as
   * the ability is activated and added to its generic mana.
   */
  x_mana_cost?: boolean;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaCost".
 */
export interface ManaCost {
  colored: Color[];
  generic: ExactQuantity;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryQuery".
 */
export interface HistoryQuery {
  aggregate: HistoryAggregate;
  event: HistoryEvent;
  /**
   * The occurrence's actor, or its recipient for damage (CR 120.2a).
   */
  player: HistoryPlayer;
  window: HistoryWindow;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "HistoryCast".
 */
export interface HistoryCast {
  exclude_invocation?: boolean;
  from?: HistoryZone | null;
  own_turn?: boolean;
  paid_cost?: string | null;
  phase?: HistoryPhase | null;
  spell?: Pred;
}
/**
 * CR 118.3, 122.1, 602.2b: remove exactly this many counters from the source.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "RemoveCounterCost".
 */
export interface RemoveCounterCost {
  amount: ExactQuantity;
  kind: CounterKind;
}
/**
 * CR 601.2f, 602.2b (2026-09-25): one printed change to an ability's own
 * activation cost. `multiplier` ("for each ...") and `condition` ("if ...")
 * are read from the source as a static ability reads them, once, as the
 * total cost is determined; increases apply before reductions, and generic
 * mana is never reduced below zero (CR 118.7d).
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ActivationCostChange".
 */
export interface ActivationCostChange {
  change: SpellCostChange;
  condition?: Cond | null;
  multiplier?: Amount | null;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ColorHybridSymbol".
 */
export interface ColorHybridSymbol {
  /**
   * @minItems 2
   * @maxItems 2
   */
  colors: [HybridPayment, HybridPayment];
}
/**
 * CR 601.2b, 602.2b, 603.3c and 700.2a–d: one announcement or placement
 * chooses distinct modes. Each admitted selection is an ordinary program in
 * printed order with only its own target occurrences. Distinct selections
 * use a bitmask. Repeating selections use one-based ordinals of sorted
 * mode lists. Spells, activated and triggered abilities share the declaration.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ModalSpell".
 */
export interface ModalSpell {
  labels: string[];
  max: number;
  min: number;
  mode_cost?: ModeCost | null;
  repeat?: boolean;
  selections: {
    [k: string]: SpellProgram;
  };
  source_block: number;
}
/**
 * This interface was referenced by `undefined`'s JSON-Schema definition
 * via the `patternProperty` "^\d+$".
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SpellProgram".
 */
export interface SpellProgram {
  /**
   * CR 601.2f–h: required printed additional costs on every cast.
   */
  additional_costs?: CostTerm[];
  functioning_zone: FunctioningZone;
  instructions: Instruction[];
  optional_additional_costs?: OptionalAdditionalManaCost[];
  resolution: SpellResolution;
  targets: TargetSpec[];
  timing: SpellTiming;
  /**
   * CR 115.3, 601.2b–c: cardinality of the sole announced occurrence.
   * Its one target specification applies to every distinct chosen member.
   */
  variable_target_count?: VariableTargetCount | null;
}
/**
 * CR 115.3, 120.2: one damage clause. Each listed recipient part is dealt
 * `amount` once; parts are of different kinds (one any-target `Ref`, one
 * player expression, one object set), so a recipient in two parts is still
 * dealt the clause's damage once.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageHit".
 */
export interface DamageHit {
  amount: Amount;
  to: DamageTo[];
}
/**
 * CR 122.6: one counter clause, `amount` counters of `counter` on each
 * object `on` names.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CounterPart".
 */
export interface CounterPart {
  amount: Amount;
  counter: CounterKind;
  on: SetExpr;
}
/**
 * CR 111.3–4: precisely defined creature tokens, never copied card definitions.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "CreatureToken".
 */
export interface CreatureToken {
  additional_types?: CardKind[];
  /**
   * CR 702.73a: the token has changeling.
   */
  all_creature_types?: boolean;
  colors: Color[];
  keywords: KeywordAbility[];
  power: ExactQuantity;
  subtypes: string[];
  toughness: ExactQuantity;
}
/**
 * CR 106.6: permissions form a disjunction over purchases. A spend effect
 * applies to the paid spell only when this exact unit pays part of its cost.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaUnitRule".
 */
export interface ManaUnitRule {
  on_spend?: ManaSpendEffect | null;
  permit: ManaSpendPermit[];
}
/**
 * CR 603.7e: the object whose mana ability produced a unit.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaOrigin".
 */
export interface ManaOrigin {
  card: number;
  face?: CardFace;
  incarnation: number;
}
/**
 * CR 701.23: what a search looks for and where the found cards go. An
 * empty filter is a search "simply for a quantity of cards": the searcher
 * must find `maximum`, or as many as the library holds (CR 701.23d). With a
 * stated quality they may find any number up to `maximum` (CR 701.23b). The
 * found cards move together to `to`; `reveal` shows them first (CR 701.23e).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SearchSpec".
 */
export interface SearchSpec {
  filter: Pred;
  /**
   * The searcher's zone the cards come from. Only a library choice is a
   * search; a hand or graveyard choice is the instruction's own choice
   * at resolution (CR 608.2c-d), which never fails to find.
   */
  from?: SelectionZone;
  group?: SearchGroup | null;
  maximum: Amount;
  /**
   * Hand and graveyard only: "may" or "up to", so the chooser may choose
   * fewer than `maximum`, including none (CR 608.2d). Otherwise they
   * choose as many matching cards as they can up to `maximum`.
   */
  optional?: boolean;
  /**
   * Graveyard only: the cards are selected at random among the matching
   * cards rather than chosen (CR 608.2d), so no player decides.
   */
  random?: boolean;
  reveal?: boolean;
  to: Destination;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaAbility".
 */
export interface ManaAbility {
  /**
   * CR 602.5, 605.3a: "Activate only if"; one
   * [`kir::Cond`] read as the activation begins, admitted by
   * [`kir::check_cond`] at the activation site.
   */
  condition?: Cond | null;
  costs: CostTerm[];
  /**
   * CR 107.4e, 602.2b, 605.3a: two-color hybrid symbols of the mana
   * cost, in printed order, each announced as one of its colors before
   * the nested payment.
   */
  hybrid_mana?: ColorHybridSymbol[];
  production: ManaProduction;
  restriction?: ManaActivationRestriction | null;
  /**
   * CR 605.1a, 605.3b: the ability's other printed instructions, Kernel
   * nodes performed in order after the mana is added, while the ability
   * resolves immediately and without the stack. A mana ability has no
   * targets; [`kir::mana_rider`] admits each node.
   */
  riders?: Node[];
  source_block: number;
  spend_restriction?: ManaUnitRule | null;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TriggeredAbility".
 */
export interface TriggeredAbility {
  /**
   * CR 714.2d, 714.4: the printed chapter of this ability.
   */
  chapter?: number | null;
  condition: TriggerCondition;
  functioning_zone: FunctioningZone;
  /**
   * CR 603.3c, 700.2: a modal trigger's modes are chosen as it is put on
   * the stack; `program` then carries timing only.
   */
  modal?: ModalSpell | null;
  /**
   * This mandatory stack program is placed by the rules, never cast or
   * activated. Its existing Instant shape carries no timing permission.
   */
  program: SpellProgram;
}
/**
 * CR 508.1b, 508.3a–e: the player or planeswalker that was actually
 * attacked. The two branches are alternatives, each specific to its kind
 * of destination. The planeswalker's controller is read at the event.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "AttackDefenderTest".
 */
export interface AttackDefenderTest {
  planeswalker_controller?: PlayerExpr | null;
  player?: AttackPlayerTest | null;
}
/**
 * CR 615.1, 615.7, 611.2a: a prevention effect a resolving spell or
 * ability creates. `to` names an announced recipient or a player set.
 * `by` names the damage
 * source; absent parts match every recipient or source. `Next` is the
 * CR 615.7 shield for exactly one recipient.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ResolvedPrevention".
 */
export interface ResolvedPrevention {
  by?: PreventionSources | null;
  kind: DamageKindFilter;
  shield: PreventionShield;
  to?: DamageTo | null;
}
/**
 * CR 609.7a, 615.1, 614.1a: the damage events a static damage rule watches,
 * read when the damage would be dealt. `by` matches the damage source's
 * damage-time facts, `to` the recipient and `involving` either ("dealt to
 * and dealt by"). Absent parts match every source or recipient.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageEvent".
 */
export interface DamageEvent {
  by?: Scope | null;
  involving?: Scope | null;
  kind: DamageKindFilter;
  to?: DamageRecipients | null;
}
/**
 * CR 120.1: the recipients a damage rule names. A player matches
 * `players`; a creature or planeswalker matches `permanents`.
 * At least one is present.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DamageRecipients".
 */
export interface DamageRecipients {
  permanents?: Scope | null;
  players?: PlayerExpr | null;
}
/**
 * CR 701.20a, 608.2c: reveal "until" cards matching `filter` are found;
 * the found cards are also bound as `BoundVar { id: found }`.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "RevealUntil".
 */
export interface RevealUntil {
  filter: Pred;
  found: number;
}
/**
 * CR 118.12 and 608.2h: the mana the resolving instruction asks for.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ManaRequirement".
 */
export interface ManaRequirement {
  colored: Color[];
  generic: Amount;
  hybrid_mana?: ColorHybridSymbol[];
}
/**
 * CR 603.7b, 603.7c: a delayed watch of an ordinary event pattern.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DelayedEvent".
 */
export interface DelayedEvent {
  next_turn_only?: boolean;
  pattern: EventPattern;
  /**
   * CR 603.7b: register through the end of the current turn.
   */
  this_turn?: boolean;
}
/**
 * CR 702.33a/e: one source-bound optional fixed mana declaration. The
 * identity names the exact archived keyword; conditions cannot link by position.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "OptionalAdditionalManaCost".
 */
export interface OptionalAdditionalManaCost {
  identity: string;
  mana: ManaCost;
  /**
   * An effect of resolving a permanent spell whose alternative cost was paid.
   */
  permanent_completion?: PermanentCompletion | null;
  /**
   * CR 601.2b, 702.33c: the caster may announce this cost more than once.
   */
  repeatable?: boolean;
  source_block: number;
}
/**
 * CR 603.7c, 608.3: effects on the battlefield incarnation produced by the spell.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PermanentCompletion".
 */
export interface PermanentCompletion {
  delayed: Node;
  grant_haste: boolean;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TargetSpec".
 */
export interface TargetSpec {
  announcement?: TargetAnnouncement;
  chooser: Chooser;
  domain: TargetDomain;
  filter?: PermanentFilter | null;
  selection_id: string;
  slot: number;
  stage: EvaluationStage;
}
/**
 * Additional constraints on the choice ordered by CR 601.2c (CR 115.3).
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TargetAnnouncement".
 */
export interface TargetAnnouncement {
  /**
   * Earlier slots that "other" requires to name distinct objects (CR 115.3).
   */
  distinct_from?: number[];
  /**
   * "Up to one" allows the slot to be left empty (CR 601.2c).
   */
  optional?: boolean;
}
/**
 * Finite CR 115 filters; an empty type set means any permanent. Types are
 * alternatives; exclusions, controller and tapped restrictions are intersections.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "PermanentFilter".
 */
export interface PermanentFilter {
  non_colors: Color[];
  non_types: CardKind[];
  opponent: boolean;
  /**
   * Derived creature power at target selection and resolution (CR 601.2c, 608.2b).
   */
  power?: CreaturePowerFilter;
  /**
   * Additional fixed characteristic tests at announcement and resolution.
   */
  predicate?: Pred | null;
  /**
   * Require the current battlefield incarnation to be tapped (CR 110.5,
   * 601.2c, 608.2b). False imposes no tap-status restriction.
   */
  tapped?: boolean;
  types: CardKind[];
}
/**
 * CR 602.5b-d (2026-09-25): restrictions on an individual printed stack
 * activation. Sorcery timing uses the program's existing timing field.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "ActivationRestriction".
 */
export interface ActivationRestriction {
  /**
   * CR 602.1b, 602.5: "Activate only if"; one
   * [`kir::Cond`] read as the activation begins, admitted by
   * [`kir::check_cond`] at the activation site.
   */
  condition?: Cond | null;
  once_each_turn?: boolean;
  /**
   * CR 602.5b: "Activate no more than [N] times each turn", N of at
   * least two; once is `once_each_turn`.
   */
  times_each_turn?: number | null;
  window?: ActivationWindow | null;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Characteristics".
 */
export interface Characteristics {
  /**
   * Other simultaneous card types; empty preserves existing catalog bytes.
   */
  additional_types?: CardKind[];
  /**
   * CR 205.3m, 702.73a: this object is every creature type. Printed
   * changeling and "is every creature type" characteristic-defining
   * abilities set it in every zone (CR 604.3); layer 4 effects set or
   * clear it (CR 613.1d). Omitted when false.
   */
  all_creature_types?: boolean;
  basic: boolean;
  color_identity: Color[];
  colors: Color[];
  /**
   * CR 202.3b, 712.8e: the back face of a nonmodal double-faced card has
   * no mana cost, but its mana value is calculated from its front face's
   * mana cost. Present only on such a back face.
   */
  front_face_mana_value?: ExactQuantity | null;
  hybrid_mana?: ColorHybridSymbol[];
  /**
   * Canonical execution type: creature first, then land, artifact, enchantment.
   */
  kind: CardKind;
  legendary: boolean;
  loyalty?: ExactQuantity | null;
  mana_cost: ManaCost;
  power: ExactQuantity | null;
  /**
   * CR 205.4g; omitted for nonsnow characteristics.
   */
  snow?: boolean;
  subtypes: string[];
  toughness: ExactQuantity | null;
}
/**
 * CR 702.138a: "Escape—[mana], Exile [N] other cards from your graveyard":
 * an alternative cost of a cast from its owner's graveyard.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "EscapeCost".
 */
export interface EscapeCost {
  exile_other: number;
  mana: ManaCost;
}
/**
 * CR 702.37a-b, e: "[Morph] [cost]": the card may be cast as a 2/2
 * face-down creature for {3} (CR 708.2a), and its controller may turn the
 * face-down permanent face up any time they have priority by paying `cost`.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "FaceDownCast".
 */
export interface FaceDownCast {
  cost: ManaCost;
  kind: FaceDownKind;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SourceProvenance".
 */
export interface SourceProvenance {
  abilities_json: string;
  archive_manifest_sha256: string;
  ast_sha256: string;
  parser_sha256: string;
  printing_id: string;
  source_index: number;
  /**
   * Exact compact archive subvalues, not executable text.
   */
  source_json: string;
  source_sha256: string;
}
/**
 * CR702.3: defender is a static prohibition on declaring this creature as
 * an attacker. Power and continuous-control eligibility do not override it.
 * Exact normalized source blocks and compiler index bindings, never executable text.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "SourceLabels".
 */
export interface SourceLabels {
  activated: number[];
  blocks: string[];
  mana: number[];
  statics: number[];
  text: string;
  triggered: number[];
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "StaticAbility".
 */
export interface StaticAbility {
  effect: StaticEffect;
  functioning_zone: FunctioningZone;
}
/**
 * CR 601.2i: an allowance is used when the authorized action completes.
 *
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "TurnUseLimit".
 */
export interface TurnUseLimit {
  maximum: number;
  only_your_turn: boolean;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "Decklist".
 */
export interface Decklist {
  cards: DeckEntry[];
  /**
   * This physical designation is included in the hundred cards below.
   */
  commander: string;
}
/**
 * This interface was referenced by `PublicManifest`'s JSON-Schema
 * via the `definition` "DeckEntry".
 */
export interface DeckEntry {
  count: number;
  oracle_id: string;
}
