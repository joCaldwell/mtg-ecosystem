import type { Decision } from '@multiverse/game-server-sdk';

type Reason = Decision['reason'];
type CostAction = Extract<Reason, { reason: 'chosen_object_cost' }>['action'];
type Counter = Extract<Reason, { reason: 'counter_removal_cost' }>['counter'];
type Spec = Extract<Reason, { reason: 'targets' }>['specs'][number];
type Color = Extract<Decision['candidates'][number], { candidate: 'color' }>['color'];

export const COLOR_NAMES: Record<Color, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colourless' };

export function counterName(counter: Counter): string {
  switch (counter.counter) {
    case 'plus_one_plus_one': return '+1/+1';
    case 'minus_one_minus_one': return '-1/-1';
    case 'keyword': return counter.keyword.replaceAll('_', ' ');
    case 'named': return counter.name;
    default: return counter.counter;
  }
}

function costTitle(action: CostAction): string {
  if (typeof action === 'string')
    return { discard: 'Discard', return_to_hand: 'Return to hand', reveal: 'Reveal', sacrifice: 'Sacrifice', tap: 'Tap' }[action] + ' to pay a cost';
  if ('exile' in action) return `Exile from your ${action.exile.from} to pay a cost`;
  const { amount, counter } = action.place_counters;
  return `Put ${amount} ${counterName(counter)} counter${amount === '1' ? '' : 's'} to pay a cost`;
}

/** A number decision's range, as "0 to 7" or "at least 1". */
function range(shape: Decision['shape']): string | null {
  if (shape.shape !== 'number') return null;
  return shape.max === null ? `at least ${shape.min}` : shape.min === shape.max ? shape.min : `${shape.min} to ${shape.max}`;
}

/** The prompt title: what the decision asks, worded from core's reason and
 * its fields (the cost's verb, the partition's destination, the value's
 * kind), with a number's range. Exhaustive, so a new reason fails
 * typechecking instead of showing its code. */
export function decisionTitle(request: Decision): string {
  const reason = request.reason;
  const ranged = (title: string) => { const r = range(request.shape); return r ? `${title} (${r})` : title; };
  switch (reason.reason) {
    case 'priority': return 'Your priority';
    case 'targets': return 'Choose targets';
    case 'mana': return 'Pay mana';
    case 'attackers': return 'Declare attackers';
    case 'blockers': return 'Declare blockers';
    case 'combat_damage': return 'Assign combat damage';
    case 'discard':
    case 'resolve_discard': return 'Discard';
    case 'commander_return': return 'Move your commander to the command zone?';
    case 'optional_effect':
    case 'optional_resolution': return 'Optional effect';
    case 'attack_destination': return 'Choose what to attack';
    case 'order_triggers': return 'Order triggers';
    case 'order_costs': return 'Order costs';
    case 'opening_hand': return 'Opening hand';
    case 'bottom_opening': return 'Put cards on the bottom';
    case 'opening_hand_action': return 'Opening hand action';
    case 'sacrifice':
    case 'forced_sacrifice': return 'Sacrifice';
    case 'sacrifice_cost': return 'Sacrifice to pay a cost';
    case 'chosen_object_cost': return costTitle(reason.action);
    case 'announce_x': return ranged('Choose X');
    case 'divide': return 'Divide among targets';
    case 'counter_removal_cost': return ranged(`Remove ${counterName(reason.counter)} counters`);
    case 'legend_rule': return 'Legend rule: choose one to keep';
    case 'untap_step': return 'Choose what untaps';
    case 'additional_costs': return 'Additional costs';
    case 'choose_modes': return 'Choose modes';
    case 'mana_cost_choices': return 'Choose how to pay';
    case 'mana_ability': return 'Mana ability';
    case 'mana_color': return 'Choose a mana colour';
    case 'spend_mana': return 'Spend mana';
    case 'search_library': return 'Search your library';
    case 'library_partition': return reason.destination === 'bottom' ? 'Put on the bottom of your library' : 'Put into your graveyard';
    case 'order_library_top': return 'Order the top of your library';
    case 'order_library_bottom': return 'Order the bottom of your library';
    case 'entry_attachment': return 'Choose what it enters attached to';
    case 'resolve_object_choice':
    case 'resolve_card_choice': return 'Choose a card';
    case 'resolve_entity_choice': return 'Choose';
    case 'choose_value':
      return { counter_kind: 'Choose a counter kind', creature_type: 'Choose a creature type', card_type: 'Choose a card type', colors: 'Choose a colour', instruction: 'Choose one', vote: 'Vote' }[reason.kind];
    case 'search_split_battlefield': return 'Choose the card for the battlefield';
    case 'choose_inspected': return 'Choose from the cards you looked at';
    case 'replacement': return 'Choose a replacement effect';
    default: return unreachable(reason);
  }
}

/** A target slot's name from its spec: the kind of object it takes, so two
 * slots of one spell read apart ("Creature you control", "Creature an
 * opponent controls"). Null when the spec is not on the reason. */
export function targetSpecName(request: Decision, spec: number): string | null {
  if (request.reason.reason !== 'targets') return null;
  const found = request.reason.specs.find((s) => s.slot === spec);
  return found ? specWords(found) : null;
}

function specWords(spec: Spec): string {
  const { domain, filter } = spec;
  const types = filter?.types.length ? filter.types.join(' or ') : null;
  const tapped = filter?.tapped ? 'tapped ' : '';
  const nonColors = filter?.non_colors.map((c) => `non${COLOR_NAMES[c].toLowerCase()} `).join('') ?? '';
  const nonTypes = filter?.non_types.map((t) => `non${t} `).join('') ?? '';
  const power = !filter?.power ? ''
    : ` with power ${filter.power.value} or ${filter.power.comparison === 'at_least' ? 'greater' : 'less'}`;
  const noun = (fallback: string) => `${tapped}${nonColors}${nonTypes}${types ?? fallback}${power}`;
  const controller = filter?.opponent ? ' an opponent controls' : '';
  if (typeof domain === 'string') {
    switch (domain) {
      case 'battlefield_permanent': return sentence(`${noun('permanent')}${controller}`);
      case 'controlled_battlefield_permanent': return sentence(`${noun('permanent')} you control`);
      case 'own_graveyard_creature_card': return 'Creature card in your graveyard';
      case 'own_graveyard_card': return 'Card in your graveyard';
      case 'opponent_player': return 'Opponent';
      case 'player_or_planeswalker': return 'Player or planeswalker';
      case 'any_player': return 'Player';
      case 'stack_or_battlefield': return 'Spell or permanent';
      case 'any_damage_target': return 'Any target';
      default: return unreachable(domain);
    }
  }
  if ('player_graveyard_cards' in domain) return 'Cards in one graveyard';
  if ('graveyard_card' in domain) return domain.graveyard_card.opponents_only ? "Card in an opponent's graveyard" : 'Card in a graveyard';
  const classes = domain.stack.classes;
  return classes.length === 1 && classes[0] === 'spell' ? 'Spell' : classes.includes('spell') ? 'Spell or ability' : 'Ability';
}

function sentence(text: string): string {
  return text[0]!.toUpperCase() + text.slice(1);
}

function unreachable(value: never): never {
  throw new Error(`Unhandled wire variant ${JSON.stringify(value)}`);
}
