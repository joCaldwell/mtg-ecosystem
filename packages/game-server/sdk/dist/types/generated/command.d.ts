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
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ManaSpendRestriction".
 */
export type ManaSpendRestriction =
  | (
      | "activated_ability"
      | "artifact_spell_or_artifact_ability"
      | "artifact_ability"
      | "colorless_spell"
      | "colorless_eldrazi_spell_or_ability"
      | "legendary_spell_uncounterable"
      | "instant_or_sorcery_uncounterable"
      | "colorless_spell_or_activated_ability"
      | "creature_spell_or_battlefield_creature_ability"
    )
  | {
      spell_type: {
        kind: CardKind;
      };
    }
  | {
      spell_subtypes: {
        /**
         * @minItems 3
         * @maxItems 3
         */
        any_of: [ManaSpellSubtype, ManaSpellSubtype, ManaSpellSubtype];
      };
    }
  | {
      creature_type: {
        ability_sources: boolean;
        on_spend?: ManaSpendRider | null;
        selection: CreatureTypeSpend;
      };
    };
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CardKind".
 */
export type CardKind = "land" | "creature" | "instant" | "sorcery" | "enchantment" | "artifact" | "planeswalker";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ManaSpellSubtype".
 */
export type ManaSpellSubtype = "dwarf" | "equipment" | "saga";
/**
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "ManaSpendRider".
 */
export type ManaSpendRider = "uncounterable_spell";
/**
 * The checked link in printed abilities and the bound value in produced mana.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CreatureTypeSpend".
 */
export type CreatureTypeSpend =
  | ("source_choice" | "unchosen")
  | {
      chosen: CreatureType;
    };
/**
 * A validated choice from CR 205.3m, serialized by its printed name.
 *
 * This interface was referenced by `CommandEnvelope`'s JSON-Schema
 * via the `definition` "CreatureType".
 */
export type CreatureType = string;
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
  restriction: ManaSpendRestriction;
}
