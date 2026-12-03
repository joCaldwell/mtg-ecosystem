/* Generated from Rust mtg-server schema; do not edit. */

/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ExecutionStatus".
 */
export type ExecutionStatus =
  | {
      status: "queued";
    }
  | {
      status: "running";
    }
  | {
      status: "waiting";
    }
  | {
      status: "applied";
    }
  | {
      status: "cancelled";
    }
  | {
      status: "rejected";
    }
  | {
      status: "resource_paused";
    }
  | {
      status: "faulted";
    }
  | {
      status: "finished";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DecimalU64Counter".
 */
export type DecimalU64Counter = string;
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "RulesResult".
 */
export type RulesResult =
  | {
      outcome: "win";
      player: number;
    }
  | {
      outcome: "draw";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ResumeState".
 */
export type ResumeState =
  | {
      status: "pending";
    }
  | {
      observation: Observation;
      status: "available";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Candidate".
 */
export type Candidate =
  | {
      candidate: "object";
      object: string;
    }
  | {
      candidate: "stack";
      stack: string;
    }
  | {
      candidate: "player";
      player: number;
    }
  | {
      candidate: "trigger";
      trigger: string;
    }
  | {
      candidate: "replacement";
      choice: ReplacementOption;
    }
  | {
      candidate: "color";
      color: Color;
    }
  | {
      candidate: "cost_term";
      order: number[];
    }
  | {
      candidate: "creature_type";
      kind: CreatureType;
    }
  | {
      candidate: "card_type";
      kind: CardTypeName;
    }
  | {
      candidate: "instruction";
      index: number;
    }
  | {
      candidate: "mana_bundle";
      symbols: Color[];
    }
  | {
      ability: ManaAbilityIdentity;
      candidate: "mana_ability";
    }
  | {
      candidate: "additional_cost";
      id: string;
      mana: ManaCost;
    }
  | {
      candidate: "modes";
      /**
       * Zero-based printed mode indices, with repeats.
       */
      chosen_modes?: number[];
      labels: string[];
      /**
       * Selection key within the modal declaration.
       */
      mask: number;
    }
  | {
      candidate: "hybrid_payment";
      payment: HybridPayment;
    }
  | {
      candidate: "flag";
      flag: Flag;
    }
  | {
      action: Action;
      candidate: "action";
    };
/**
 * The offered instance, paired with its hit when a shield may cover several hits.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ReplacementOption".
 */
export type ReplacementOption =
  | {
      kind: "source";
      object: string;
    }
  | {
      damage: string;
      effect: string;
      kind: "damage";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Color".
 */
export type Color = "W" | "U" | "B" | "R" | "G" | "C";
/**
 * A validated choice from CR 205.3m, serialized by its printed name.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CreatureType".
 */
export type CreatureType = string;
/**
 * CR 205.2a: the card types a Commander object can have, including those
 * no admitted object has (battle and kindred cards are rejected at
 * admission, so naming one matches nothing).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CardTypeName".
 */
export type CardTypeName =
  "artifact" | "battle" | "creature" | "enchantment" | "instant" | "kindred" | "land" | "planeswalker" | "sorcery";
/**
 * The intrinsic ability for a basic land type, an index into this source's
 * printed mana abilities, or a mana ability a battlefield static grants it
 * now, named by its grant (`VisibleObject::granted_abilities`, CR 113.10a).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ManaAbilityIdentity".
 */
export type ManaAbilityIdentity =
  | {
      ability: "intrinsic";
      color: Color;
    }
  | {
      ability: "printed";
      index: number;
    }
  | {
      ability: "granted";
      grant: GrantedAbilityId;
    };
/**
 * This interface was referenced by `undefined`'s JSON-Schema definition
 * via the `patternProperty` "^\d+$".
 *
 * This interface was referenced by `undefined`'s JSON-Schema definition
 * via the `patternProperty` "^\d+$".
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ExactQuantity".
 */
export type ExactQuantity = string;
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HybridPayment".
 */
export type HybridPayment = "pay_two_life" | "pay_two_generic" | Color;
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Flag".
 */
export type Flag = "accept" | "decline" | "keep" | "mulligan" | "command_zone" | "destination";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Action".
 */
export type Action =
  | {
      action: "pass";
    }
  | {
      action: "play_land";
      object: string;
    }
  | {
      action: "play_land_back_face";
      object: string;
    }
  | {
      action: "cast";
      card: string;
    }
  | {
      action: "cast_back_face";
      card: string;
    }
  | {
      action: "cast_granted";
      card: string;
      face: CardFace;
      source?: string | null;
    }
  | {
      action: "cast_face_down";
      card: string;
    }
  | {
      action: "turn_face_up";
      object: string;
    }
  | {
      action: "activate_mana";
      object: string;
    }
  | {
      ability: number;
      action: "activate_ability";
      object: string;
    };
/**
 * CR 712.8a,d-f and 715.4: a two-part card has its front (or normal)
 * characteristics until its back face (or Adventure) is chosen for the
 * stack or battlefield, or the permanent transforms.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CardFace".
 */
export type CardFace = "front" | "back";
/**
 * Display facts. Bounds and joint constraints are carried by the shape.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Reason".
 */
export type Reason =
  | {
      reason: "priority";
    }
  | {
      reason: "targets";
      specs: TargetSpec[];
    }
  | {
      reason: "mana";
      source: string | null;
    }
  | {
      reason: "attackers";
    }
  | {
      reason: "blockers";
    }
  | {
      power: ExactQuantity;
      reason: "combat_damage";
      source: string;
    }
  | {
      reason: "discard";
    }
  | {
      designation: string;
      destination: Zone;
      object: string | null;
      previous: VisibleCommanderReturnChoice[];
      reason: "commander_return";
    }
  | {
      reason: "optional_effect";
    }
  | {
      previous: [number, boolean][];
      reason: "optional_resolution";
    }
  | {
      reason: "attack_destination";
    }
  | {
      reason: "order_triggers";
    }
  | {
      reason: "order_costs";
    }
  | {
      bottom_if_mulligan: number;
      mulligans_taken: number;
      reason: "opening_hand";
    }
  | {
      reason: "bottom_opening";
    }
  | {
      reason: "sacrifice";
    }
  | {
      reason: "sacrifice_cost";
    }
  | {
      action: ChosenCostAction;
      reason: "chosen_object_cost";
    }
  | {
      previous: [number, string][];
      reason: "forced_sacrifice";
    }
  | {
      reason: "announce_x";
    }
  | {
      previous: string[];
      reason: "legend_rule";
    }
  | {
      reason: "additional_costs";
    }
  | {
      reason: "choose_modes";
    }
  | {
      reason: "mana_cost_choices";
    }
  | {
      reason: "mana_ability";
      source: string;
    }
  | {
      reason: "mana_color";
      source: string | null;
    }
  | {
      reason: "spend_mana";
      source: string | null;
    }
  | {
      reason: "resolve_discard";
    }
  | {
      reason: "search_library";
    }
  | {
      destination: LibraryPartitionDestination;
      reason: "library_partition";
    }
  | {
      reason: "order_library_top";
    }
  | {
      reason: "order_library_bottom";
    }
  | {
      reason: "entry_attachment";
    }
  | {
      reason: "resolve_object_choice";
    }
  | {
      reason: "resolve_entity_choice";
    }
  | {
      kind: ValueKind;
      reason: "choose_value";
    }
  | {
      reason: "search_split_battlefield";
    }
  | {
      reason: "look_choose_hand";
    }
  | {
      reason: "resolve_card_choice";
    }
  | {
      affected?: PlayerTargetEntity | null;
      reason: "replacement";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Chooser".
 */
export type Chooser = "controller";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "TargetDomain".
 */
export type TargetDomain =
  | (
      | "creature_or_planeswalker"
      | "battlefield_permanent"
      | "controlled_battlefield_permanent"
      | "controlled_battlefield_creature"
      | "battlefield_creature"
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
  | "blocking_battlefield_creature"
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
      };
    }
  | "any_damage_target";
/**
 * CR 112.1, 113.1c, 115.1: the sorts of objects that may be targets on the
 * stack. An activated mana ability never becomes a stack object (CR 605.3b).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "StackTargetClass".
 */
export type StackTargetClass = "spell" | "activated_ability" | "triggered_ability";
/**
 * One conjunct of an object predicate. Card types, supertypes and subtypes
 * are the object's current ones (CR 205, 613.1d); colors are current colors
 * (CR 105, 613.1e); power, toughness and keywords are fully derived
 * (CR 613.4, 613.1f).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
      alternatives: Pred[];
      atom: "any_of";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Cmp".
 */
export type Cmp = "at_least" | "at_most" | "exactly";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HistoryZone".
 */
export type HistoryZone = "any" | "battlefield" | "hand" | "own_hand" | "graveyard" | "exile" | "command";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HistoryPhase".
 */
export type HistoryPhase = "beginning" | "main" | "precombat_main" | "combat" | "postcombat_main" | "ending";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HistoryPlayer".
 */
export type HistoryPlayer = "any" | "controller" | "opponents" | "event_player" | "candidate_controller";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HistoryCombatRole".
 */
export type HistoryCombatRole = "attacker" | "blocker" | "either";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "HistoryWindow".
 */
export type HistoryWindow =
  "turn" | "previous_turn" | "combat" | "event_prefix" | "cast_in_progress" | "committed_cast" | "game";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CardKind".
 */
export type CardKind = "land" | "creature" | "instant" | "sorcery" | "enchantment" | "artifact" | "planeswalker";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
      player: "each_opponent";
    }
  | {
      player: "each_player";
    };
/**
 * The closed reference vocabulary. Every operand that is not a literal is
 * built from these, and the reference binder emits exactly these.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
    };
/**
 * Whose "you" a controller reference means (CR 109.5). The role is fixed by
 * where the text is printed, so a reference states it instead of leaving the
 * reader to infer it from the surrounding ability.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "EventObjectRole".
 */
export type EventObjectRole =
  | (
      | "entered"
      | "died"
      | "dealt_damage"
      | "damaged"
      | "cast_spell"
      | "attacked"
      | "blocked"
      | "sacrificed"
      | "left_battlefield"
    )
  | "blocker"
  | "zone_change_successor";
/**
 * The player an event reference names.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "EventPlayerRole".
 */
export type EventPlayerRole =
  | ("damaged_player" | "controller_of_event_object")
  | "caster"
  | "activating_player"
  | "drawing_player"
  | "defending_player"
  | "attacking_opponent"
  | "active_player";
/**
 * What an earlier step of the same node produced.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "StepRole".
 */
export type StepRole = "objects" | "player" | "amount";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ResultZone".
 */
export type ResultZone = "battlefield" | "exile";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
      such_that?: PlayerTest | null;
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
 * A number each player has of their own.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayerMeasure".
 */
export type PlayerMeasure =
  | {
      filter: Pred;
      measure: "controls";
    }
  | {
      measure: "hand_size";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Stat".
 */
export type Stat = "power" | "toughness" | "mana_value";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * The characteristic an [`Amount::Distinct`] counts the values of.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DistinctCharacteristic".
 */
export type DistinctCharacteristic = "card_type" | "basic_land_type" | "color";
/**
 * A conjunction of atoms. The empty predicate admits every object of the
 * zone it is evaluated in.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Pred".
 */
export type Pred = Atom[];
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "EvaluationStage".
 */
export type EvaluationStage = "announcement";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Zone".
 */
export type Zone =
  | {
      zone: "battlefield";
    }
  | {
      owner: number;
      zone: "hand";
    }
  | {
      owner: number;
      zone: "graveyard";
    }
  | {
      owner: number;
      zone: "library";
    }
  | {
      owner: number;
      zone: "command";
    }
  | {
      zone: "exile";
    }
  | {
      zone: "stack";
    };
/**
 * CR 118.1, 701.9, 701.13, 701.21, 701.26. Discard takes an owned hand
 * card, exile takes an owned graveyard card, and tap and sacrifice take a
 * controlled battlefield permanent. Written tap also requires it untapped.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ChosenCostAction".
 */
export type ChosenCostAction = "discard" | "exile_from_graveyard" | "sacrifice" | "tap";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "LibraryPartitionDestination".
 */
export type LibraryPartitionDestination = "bottom" | "graveyard";
/**
 * The kind of a chosen value, without its domain.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ValueKind".
 */
export type ValueKind = ("creature_type" | "card_type") | "instruction";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayerTargetEntity".
 */
export type PlayerTargetEntity =
  | {
      entity: "player";
      player: number;
    }
  | {
      entity: "object";
      object: string;
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Shape".
 */
export type Shape =
  | {
      rules: JointRule[];
      shape: "pick";
      slots: Slot[];
    }
  | {
      items: number[];
      max: number;
      min: number;
      shape: "order";
    }
  | {
      buckets: Bucket[];
      gates: Gate[];
      shape: "distribute";
      total: ExactQuantity;
    }
  | {
      groups: CombatDistribution[];
      lethal: CombatLethal[];
      shape: "combat_distribute";
    }
  | {
      max: ExactQuantity | null;
      min: ExactQuantity;
      shape: "number";
    }
  | {
      cost: ManaCost;
      pool: ManaPool;
      shape: "pay";
      step: PayStep;
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "JointRule".
 */
export type JointRule =
  | {
      rule: "distinct";
      slots: number[];
    }
  | {
      candidates: number[];
      count: number;
      rule: "picked_at_least";
    }
  | {
      candidates: number[];
      count: number;
      rule: "picked_at_most";
    }
  | {
      max: number;
      min: number;
      rule: "total";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "SlotRole".
 */
export type SlotRole =
  | {
      role: "choice";
    }
  | {
      role: "target";
      spec: number;
    }
  | {
      role: "attack_with";
    }
  | {
      role: "block_with";
    }
  | {
      index: number;
      role: "hybrid_symbol";
    };
/**
 * CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * CR 601.2h, 602.2b, 608.2d: purchases whose cost a mana unit can pay.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PayStep".
 */
export type PayStep =
  | {
      sources: number[];
      step: "produce";
    }
  | {
      step: "spend";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DecisionSourceKind".
 */
export type DecisionSourceKind = "spell" | "activated" | "triggered" | "mana_ability" | "effect";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleEffect".
 */
export type VisibleEffect =
  | {
      duration: VisibleDuration;
      effect: "regeneration_shield";
      handle: string;
      origin: VisibleEffectSource;
      target: VisibleTarget;
    }
  | {
      affects: CombatProhibitionScope;
      duration: VisibleDuration;
      effect: "combat_prohibition";
      handle: string;
      origin: VisibleEffectSource;
      restriction: CombatRequirement;
    }
  | {
      changes: VisibleChange[];
      duration: VisibleDuration;
      effect: "continuous";
      handle: string;
      origin: VisibleEffectSource;
      targets: VisibleTarget[];
    }
  | {
      by_filter?: Pred | null;
      by_object?: VisibleTarget | null;
      duration: VisibleDuration;
      effect: "prevent_damage";
      handle: string;
      kind: DamageKindFilter;
      origin: VisibleEffectSource;
      remaining?: ExactQuantity | null;
      to_object?: VisibleTarget | null;
      to_player?: number | null;
    }
  | {
      count: ExactQuantity;
      duration: VisibleDuration;
      effect: "additional_land_plays";
      handle: string;
      origin: VisibleEffectSource;
    }
  | {
      action: PlayAction;
      duration: VisibleDuration;
      effect: "play_permission";
      filter?: Pred | null;
      handle: string;
      origin: VisibleEffectSource;
      targets: VisibleTarget[];
      zone?: PlayZone;
    };
/**
 * How long a resolved effect lasts (CR 611.2a-b, 514.2).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleDuration".
 */
export type VisibleDuration =
  | {
      duration: "end_of_turn";
      turn: number;
    }
  | {
      duration: "end_of_combat";
      turn: number;
    }
  | {
      duration: "until_turn_of";
      player: number;
    }
  | {
      duration: "through_turn_of";
      player: number;
    }
  | {
      cond: Cond;
      duration: "as_long_as";
      pending: boolean;
    }
  | {
      duration: "indefinite";
    };
/**
 * Conditions evaluated against the current invocation and its results.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
      cond: "active_player";
      player: PlayerExpr;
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
 * CR 725.1: a designation belongs to a player, independently of any card.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayerDesignation".
 */
export type PlayerDesignation = "monarch";
/**
 * A measurement read only as an activation begins (CR 602.5); its
 * filters contain only the atoms [`super::check_cond`] admits for it.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "StepDecision".
 */
export type StepDecision = "accepted" | "declined" | "unable";
/**
 * CR 611.2c: a rules restriction can name one exact object or apply to a
 * live class of creatures. It does not grant or remove an ability.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CombatProhibitionScope".
 */
export type CombatProhibitionScope =
  | {
      scope: "target";
      target: VisibleTarget;
    }
  | {
      scope: "creatures";
    }
  | {
      scope: "creatures_without_flying";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * CR 611.2c-d, 608.2h: one change of a resolved continuous effect, as the
 * KIR `Change` it came from with each amount read once at resolution and
 * each player fixed.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleChange".
 */
export type VisibleChange =
  | {
      change: "power_toughness";
      power: ExactQuantity;
      toughness: ExactQuantity;
    }
  | {
      change: "set_power_toughness";
      power?: ExactQuantity | null;
      toughness?: ExactQuantity | null;
    }
  | {
      change: "add_keywords";
      keywords: KeywordAbility[];
    }
  | {
      change: "remove_all_abilities";
      except_own_grants: boolean;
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
      change: "all_creature_types";
    }
  | {
      change: "controller";
      player: number;
    };
/**
 * The card type a subtype correlates with (CR 205.3d, 205.3i).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "SubtypeFamily".
 */
export type SubtypeFamily = "creature" | "land";
/**
 * Whether a subtype change adds to or replaces a family's subtypes.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "SubtypeOp".
 */
export type SubtypeOp = "add" | "set";
/**
 * CR 120.2, 510.2: the damage a damage rule or prevention effect watches.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DamageKindFilter".
 */
export type DamageKindFilter = "all" | "combat" | "noncombat";
/**
 * CR 305.1, 601.2, 611.2: what a permission to play an exiled card allows.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayAction".
 */
export type PlayAction = "play" | "cast";
/**
 * CR 400.7, 611.2: zone from which a resolved play permission applies.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayZone".
 */
export type PlayZone = "exile" | "own_graveyard";
/**
 * A CR 614.1c choice attached to one public battlefield incarnation.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "EntrySelection".
 */
export type EntrySelection =
  | {
      chosen: "color";
      color: Color;
    }
  | {
      chosen: "creature_type";
      kind: CreatureType;
    }
  | {
      chosen: "player";
      player: number;
    };
/**
 * How the two printed parts of one physical card relate (CR 712, 715).
 * <https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt>
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "FaceLayout".
 */
export type FaceLayout = "single" | "modal_double_faced" | "transforming" | "adventurer" | "split";
/**
 * The kind of a granted ability.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "GrantedAbilityKind".
 */
export type GrantedAbilityKind = "mana";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CreatureRestriction".
 */
export type CreatureRestriction =
  "cant_attack" | "cant_block" | "cant_be_blocked" | "cant_attack_or_block" | "can_block_only_flying";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayerStatus".
 */
export type PlayerStatus = "live" | "left";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleSetupPhase".
 */
export type VisibleSetupPhase = "declare" | "bottom";
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleEntityTarget".
 */
export type VisibleEntityTarget =
  | {
      entity: "player";
      player: number;
    }
  | {
      entity: "object";
      object: VisibleTarget;
    };
/**
 * Public origin uses only already captured public/historical handles.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleTriggerAbility".
 */
export type VisibleTriggerAbility =
  | {
      index: number;
      origin: "intrinsic";
    }
  | {
      origin: "followup";
    }
  | {
      label: string;
      origin: "rule";
    };
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "TurnStep".
 */
export type TurnStep =
  | "untap"
  | "upkeep"
  | "draw"
  | "precombat_main"
  | "beginning_combat"
  | "declare_attackers"
  | "declare_blockers"
  | "first_strike_damage"
  | "combat_damage"
  | "end_combat"
  | "postcombat_main"
  | "end"
  | "cleanup";

/**
 * One coherent committed own-stream boundary. No query is run to refresh it.
 */
export interface SeatResume {
  catalog_sha256: string;
  engine_build_id: string;
  /**
   * Last published lifecycle, not the worker's private scheduling phase.
   */
  lifecycle: ExecutionStatus | null;
  match_id: string;
  /**
   * Last included own publication cursor; poll strictly after this value.
   */
  next: DecimalU64Counter;
  outcome: RulesResult | null;
  protocol_version: number;
  server_build_id: string;
  state: ResumeState;
  viewer: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Observation".
 */
export interface Observation {
  decision: Decision | null;
  decision_context?: DecisionContext | null;
  observation_version: number;
  view: PermittedView;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Decision".
 */
export interface Decision {
  candidates: Candidate[];
  player: number;
  reason: Reason;
  shape: Shape;
  token: string;
}
/**
 * CR 113.10a, 613.1f: a granted ability named by its grant: the granting
 * object, the index of its printed static ability and that static's
 * change. It is not a position in the recipient's current list, so
 * another grant leaving never renames it; once the grantor leaves, its
 * handle no longer resolves.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "GrantedAbilityId".
 */
export interface GrantedAbilityId {
  change: number;
  grantor: string;
  static_ability: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ManaCost".
 */
export interface ManaCost {
  colored: Color[];
  generic: ExactQuantity;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * CR 608.2h: one player's own measure compared with a number read for the
 * resolving controller. A strict comparison is the inclusive one against
 * the number plus or minus one (CR 107.1: counts are integers).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PlayerTest".
 */
export interface PlayerTest {
  cmp: Cmp;
  measure: PlayerMeasure;
  value: Amount;
}
/**
 * Finite CR 115 filters; an empty type set means any permanent. Types are
 * alternatives; exclusions, controller and tapped restrictions are intersections.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleCommanderReturnChoice".
 */
export interface VisibleCommanderReturnChoice {
  designation: string;
  owner: number;
  to_command: boolean;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Slot".
 */
export interface Slot {
  allowed: number[];
  max: number;
  min: number;
  repeat: boolean;
  role: SlotRole;
  subject: number | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Bucket".
 */
export interface Bucket {
  candidate: number;
  max: ExactQuantity;
  min: ExactQuantity;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "Gate".
 */
export interface Gate {
  /**
   * Bucket ordinal whose positive allocation depends on the requirements.
   */
  bucket: number;
  requires: [number, ExactQuantity][];
}
/**
 * All buckets of a source are contiguous in the answer, in group order.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CombatDistribution".
 */
export interface CombatDistribution {
  recipients: number[];
  source: number;
  total: ExactQuantity;
}
/**
 * A positive player allocation requires lethal damage on this blocker
 * from the combined assignments of all attacking creatures.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CombatLethal".
 */
export interface CombatLethal {
  damage_buckets: number[];
  deathtouch_buckets: number[];
  player_bucket: number;
  remaining: ExactQuantity;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ManaPool".
 */
export interface ManaPool {
  /**
   * Eligible buckets in canonical rule and color order (CR 106.6).
   */
  restricted?: RestrictedMana[];
  unrestricted: {
    B?: ExactQuantity;
    C?: ExactQuantity;
    G?: ExactQuantity;
    R?: ExactQuantity;
    U?: ExactQuantity;
    W?: ExactQuantity;
  };
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ManaUnitRule".
 */
export interface ManaUnitRule {
  on_spend?: ManaSpendEffect | null;
  permit: ManaSpendPermit[];
}
/**
 * CR 603.7e: the object whose mana ability produced a unit.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "ManaOrigin".
 */
export interface ManaOrigin {
  card: number;
  face?: CardFace;
  incarnation: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DecisionContext".
 */
export interface DecisionContext {
  candidates?: CandidateLabel[];
  instruction?: DecisionInstruction | null;
  source?: DecisionSource | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CandidateLabel".
 */
export interface CandidateLabel {
  source?: DecisionSource | null;
  text: string;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DecisionSource".
 */
export interface DecisionSource {
  ability?: number | null;
  kind: DecisionSourceKind;
  object?: string | null;
  oracle_id: string;
  text: string;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "DecisionInstruction".
 */
export interface DecisionInstruction {
  source_block: number;
  text: string;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "PermittedView".
 */
export interface PermittedView {
  active: number | null;
  combat: VisibleAttacker[];
  commanders: VisibleCommander[];
  effects?: VisibleEffect[];
  known_library_positions?: KnownLibraryPosition[];
  known_searched_hand?: [number, string][];
  live_turn_order: number[];
  objects: VisibleObject[];
  players: VisiblePlayer[];
  priority: number | null;
  /**
   * CR 708.9: the face-down cards each departed owner revealed as they
   * left the game, by owner and Oracle identity.
   */
  revealed_face_down?: RevealedFaceDown[];
  /**
   * CR 701.20a: library identities revealed while a spell resolves.
   * A reveal gives neither a position nor an object handle.
   */
  revealed_library_cards?: [number, string][];
  sacrifice_choices?: [number, string][];
  setup?: VisibleSetup | null;
  stack: VisibleStackEntry[];
  turn: TurnState;
  turn_owner: number;
  viewer: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleAttacker".
 */
export interface VisibleAttacker {
  attacker: string;
  blocked: boolean;
  blockers: string[];
  defender: number;
  defender_removed?: boolean;
  planeswalker?: string | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleCommander".
 */
export interface VisibleCommander {
  designation: string;
  history: CommanderHistory;
  oracle_id: string;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "CommanderHistory".
 */
export interface CommanderHistory {
  color_identity: Color[];
  combat_damage: {
    [k: string]: ExactQuantity;
  };
  command_casts: {
    [k: string]: ExactQuantity;
  };
  owner: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleEffectSource".
 */
export interface VisibleEffectSource {
  controller: number;
  oracle_id: string;
  source: VisibleTarget;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleTarget".
 */
export interface VisibleTarget {
  announced: string;
  current: string | null;
}
/**
 * A remembered public tuck. Position is one-based; memory gives no object
 * handle or authority to inspect or target a card in a hidden library.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "KnownLibraryPosition".
 */
export interface KnownLibraryPosition {
  library_owner: number;
  oracle_id: string;
  position: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleObject".
 */
export interface VisibleObject {
  attached_player?: number | null;
  attached_to?: string | null;
  attachments?: string[];
  attack_ready: boolean;
  characteristics?: Characteristics | null;
  controller: number;
  /**
   * CR 122.1: the other counter kinds on this permanent, public like
   * +1/+1 counters, in kind order.
   */
  counters?: VisibleCounter[];
  entered_this_turn?: boolean;
  entry_selection?: EntrySelection | null;
  exiled_by?: string | null;
  face_down?: boolean;
  faces?: VisibleFaces | null;
  /**
   * CR 113.10a, 613.1f: abilities battlefield statics grant this
   * permanent now, in timestamp order; public like its keywords. Each
   * names its grant; its text is the grantor's printed static.
   */
  granted_abilities?: VisibleGrantedAbility[];
  handle: string;
  keywords?: KeywordAbility[];
  loyalty_counters?: ExactQuantity;
  loyalty_used_this_turn?: boolean;
  mana_ability_used?: boolean | null;
  marked_damage: ExactQuantity;
  oracle_id: string;
  owner: number;
  phased_out?: boolean;
  plus_one_counters?: ExactQuantity;
  restrictions?: CreatureRestriction[];
  tapped: boolean;
  token?: VisibleToken | null;
  zone: Zone;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * This interface was referenced by `SeatResume`'s JSON-Schema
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
 * CR 122.1: how many counters of one kind a permanent has.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleCounter".
 */
export interface VisibleCounter {
  count: ExactQuantity;
  kind: CounterKind;
}
/**
 * The printed parts of a double-faced, adventurer or split card. Available
 * only when the viewer can identify the card (CR 712.6-7).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleFaces".
 */
export interface VisibleFaces {
  /**
   * The selected face. A split card off the stack has both printed
   * names and no single active half (CR 709.3b–4, 712.8, 715.3b).
   */
  active_face: CardFace | null;
  /**
   * The back face, inset Adventure or right split half (CR 709.3, 715.2).
   */
  back_name: string;
  front_name: string;
  layout: FaceLayout;
  /**
   * CR 715.3d: exiled as a resolving Adventure; its controller may play it.
   */
  on_adventure?: boolean;
}
/**
 * One ability a battlefield static grants an object (CR 113.10a, 613.1f).
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleGrantedAbility".
 */
export interface VisibleGrantedAbility {
  id: GrantedAbilityId;
  kind: GrantedAbilityKind;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleToken".
 */
export interface VisibleToken {
  keywords: KeywordAbility[];
  name: string;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisiblePlayer".
 */
export interface VisiblePlayer {
  energy_counters?: ExactQuantity;
  /**
   * Public viewer handles, grouped by physical owner (CR406.1–3).
   */
  exile?: string[];
  hand_count: number;
  library_count: number;
  library_shuffles?: number;
  life: ExactQuantity;
  /**
   * Unrestricted mana only; restricted units are in `restricted_mana`.
   */
  mana: {
    B?: ExactQuantity;
    C?: ExactQuantity;
    G?: ExactQuantity;
    R?: ExactQuantity;
    U?: ExactQuantity;
    W?: ExactQuantity;
  };
  monarch?: boolean;
  player: number;
  poison_counters?: ExactQuantity;
  /**
   * CR 106.4a-b: players announce the mana left in their pools, so pools
   * are public. CR 106.6: restricted units keep their canonical
   * (restriction, color) buckets; the visible total is `mana` plus these.
   */
  restricted_mana?: RestrictedMana[];
  status: PlayerStatus;
}
/**
 * CR 708.9: a face-down card revealed as its owner left the game, named by
 * the viewer's handle for that spell or permanent just before it left.
 *
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "RevealedFaceDown".
 */
export interface RevealedFaceDown {
  handle?: string | null;
  oracle_id: string;
  owner: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleSetup".
 */
export interface VisibleSetup {
  phase: VisibleSetupPhase;
  players: VisibleSetupPlayer[];
  round: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleSetupPlayer".
 */
export interface VisibleSetupPlayer {
  kept: boolean;
  /**
   * Accepted declaration rule-steps, including the current round before redraw.
   */
  mulligans_taken: number;
  player: number;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleStackEntry".
 */
export interface VisibleStackEntry {
  ability?: VisibleAbility | null;
  cast_complete: boolean;
  /**
   * Zero-based indices in printed order, including each repeated choice.
   * Absent until modes are announced.
   */
  chosen_modes?: number[] | null;
  controller: number;
  entity_targets?: VisibleEntityTarget[];
  /**
   * CR 702.34a: this spell was cast from its owner's graveyard for its
   * flashback cost and is exiled as it leaves the stack.
   */
  flashback?: boolean;
  handle?: string | null;
  hybrid_colors?: HybridPayment[];
  mana_value?: ExactQuantity | null;
  /**
   * Union of chosen modes. Bit zero is the first printed mode.
   * Absent until modes are announced.
   */
  mode_mask?: number | null;
  player_targets?: number[];
  selected_additional_costs?: string[] | null;
  spell: string | null;
  spell_copy?: boolean;
  stack_targets?: VisibleStackTarget[];
  targets: VisibleTarget[];
  triggered?: VisibleTriggered | null;
  x?: ExactQuantity | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleAbility".
 */
export interface VisibleAbility {
  ability: number;
  handle: string;
  oracle_id: string;
  source: VisibleTarget;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleStackTarget".
 */
export interface VisibleStackTarget {
  announced: string;
  current: string | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "VisibleTriggered".
 */
export interface VisibleTriggered {
  ability: VisibleTriggerAbility;
  handle: string;
  oracle_id?: string | null;
  source?: VisibleTarget | null;
}
/**
 * This interface was referenced by `SeatResume`'s JSON-Schema
 * via the `definition` "TurnState".
 */
export interface TurnState {
  lands_played: number;
  number: number;
  step: TurnStep;
}
