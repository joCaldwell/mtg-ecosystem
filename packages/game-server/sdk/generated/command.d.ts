/* Generated from Rust mtg-server schema; do not edit. */

/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CommandBody".
 */
export type CommandBody =
  | {
      answer: Answer;
      kind: "decision";
      token: string;
    }
  | {
      kind: "concede";
    };
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "Answer".
 */
export type Answer =
  | {
      answer: "pick";
      picks: number[][];
    }
  | {
      answer: "order";
      order: number[];
    }
  | {
      amounts: ExactQuantity[];
      answer: "distribute";
    }
  | {
      answer: "number";
      value: ExactQuantity;
    }
  | {
      answer: "pay";
      pay: PayAnswer;
    };
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ExactQuantity".
 */
export type ExactQuantity = string;
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "PayAnswer".
 */
export type PayAnswer =
  | {
      source: number;
      step: "activate";
    }
  | {
      step: "finish";
      undo_on_failure: boolean;
    }
  | {
      step: "spend";
      unrestricted: {
        B?: ExactQuantity;
        C?: ExactQuantity;
        G?: ExactQuantity;
        R?: ExactQuantity;
        U?: ExactQuantity;
        W?: ExactQuantity;
      };
    }
  | {
      restricted: RestrictedMana[];
      step: "spend_restricted";
      unrestricted: {
        B?: ExactQuantity;
        C?: ExactQuantity;
        G?: ExactQuantity;
        R?: ExactQuantity;
        U?: ExactQuantity;
        W?: ExactQuantity;
      };
    };
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "Color".
 */
export type Color = "W" | "U" | "B" | "R" | "G" | "C";
/**
 * CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * One conjunct of an object predicate. Card types, supertypes and subtypes
 * are the object's current ones (CR 205, 613.1d); colors are current colors
 * (CR 105, 613.1e); power, toughness and keywords are fully derived
 * (CR 613.4, 613.1f).
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
      counter?: CounterKind | null;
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "Cmp".
 */
export type Cmp = "at_least" | "at_most" | "exactly";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
      defender?: HistoryPlayer | null;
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "HistoryZone".
 */
export type HistoryZone = "any" | "battlefield" | "hand" | "own_hand" | "graveyard" | "exile" | "command";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "HistoryPhase".
 */
export type HistoryPhase = "beginning" | "main" | "precombat_main" | "combat" | "postcombat_main" | "ending";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "HistoryPlayer".
 */
export type HistoryPlayer = "any" | "controller" | "opponents" | "event_player" | "candidate_controller";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "HistoryCombatRole".
 */
export type HistoryCombatRole = "attacker" | "blocker" | "either";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "HistoryWindow".
 */
export type HistoryWindow =
  "turn" | "previous_turn" | "combat" | "event_prefix" | "cast_in_progress" | "committed_cast" | "game";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CardKind".
 */
export type CardKind = "land" | "creature" | "instant" | "sorcery" | "enchantment" | "artifact" | "planeswalker";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "StepRole".
 */
export type StepRole = "objects" | "player" | "amount";
/**
 * Conditions evaluated against the current invocation and its results.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
      counter?: CounterKind | null;
      object: Ref;
    }
  | {
      amount: "player_counters";
      counter?: PlayerCounterKind | null;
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ResultZone".
 */
export type ResultZone = "battlefield" | "exile";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "Stat".
 */
export type Stat = "power" | "toughness" | "mana_value";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "PlayerCounterKind".
 */
export type PlayerCounterKind = "poison" | "energy";
/**
 * The characteristic an [`Amount::Distinct`] counts the values of.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "DistinctCharacteristic".
 */
export type DistinctCharacteristic = "card_type" | "basic_land_type" | "color";
/**
 * CR 725.1: a designation belongs to a player, independently of any card.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "PlayerDesignation".
 */
export type PlayerDesignation = "monarch";
/**
 * A measurement read only as an activation begins (CR 602.5); its
 * filters contain only the atoms [`super::check_cond`] admits for it.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "StepDecision".
 */
export type StepDecision = "accepted" | "declined" | "unable";
/**
 * A conjunction of atoms. The empty predicate admits every object of the
 * zone it is evaluated in.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "Pred".
 */
export type Pred = Atom[];
/**
 * CR 712.8a,d-f and 715.4: a two-part card has its front (or normal)
 * characteristics until its back face (or Adventure) is chosen for the
 * stack or battlefield, or the permanent transforms.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CardFace".
 */
export type CardFace = "front" | "back";
/**
 * CR 601.2h, 602.2b, 608.2d: purchases whose cost a mana unit can pay.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "DecimalU64Counter".
 */
export type DecimalU64Counter = string;

export interface CommandEnvelope {
  command: CommandBody;
  command_id: string;
  expected_revision: DecimalU64Counter;
  protocol_version: number;
}
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "RestrictedMana".
 */
export interface RestrictedMana {
  amount: ExactQuantity;
  color: Color;
  restriction: ManaUnitRule;
}
/**
 * CR 106.6: permissions form a disjunction over purchases. A spend effect
 * applies to the paid spell only when this exact unit pays part of its cost.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ManaUnitRule".
 */
export interface ManaUnitRule {
  on_spend?: ManaSpendEffect | null;
  permit: ManaSpendPermit[];
}
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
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
 * CR 603.7e: the object whose mana ability produced a unit.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ManaOrigin".
 */
export interface ManaOrigin {
  card: number;
  face?: CardFace;
  incarnation: number;
}
