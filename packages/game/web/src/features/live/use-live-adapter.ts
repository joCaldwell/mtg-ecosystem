import { useMemo, type Dispatch, type SetStateAction } from 'react';
import { spokenMana, type PlayAdapter, type PlayCard, type PlayMenuItem, type PlayMenuTarget, type PlayPlace } from '@multiverse/game-ui';
import type { DecisionBinding, DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { cardOffers, namedSlots, playOffers, shortCasts, targetPrices, type TableDraft, type TableOption, type TablePick } from '../../decisions/table-choice.ts';
import { bannedAbilities, stoppedCast } from '../../presentation/live-faces.ts';
import { dropped, dropTablePairs, subjectSlots, type TablePairing } from '../../decisions/table-pairing.ts';
import { takeWords } from '../../decisions/payment.ts';
import { partWords } from '../../presentation/live-mana.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import type { PrintedSource, View, VisibleObject } from '../../presentation/live-printings.ts';
import type { LiveDecisionDraft } from '../../session/live-decision.ts';
import { muteItems } from './ability-mutes.ts';
import { TABLE_PHRASES, type TablePhrase } from './company.ts';
import { moveBefore, pairCandidate, pairChoose, sourceName, type BrowseState, type DraftState, type DraftStep, type Move, type TableRules } from './live-table-model.ts';
import type { LiveAutopilot } from './use-live-autopilot.ts';
import type { LiveFormState } from './use-live-form.tsx';
import type { LivePayment } from './use-live-payment.ts';
import type { LivePiles } from './use-live-piles.ts';
import type { LiveStage } from './use-live-stage.tsx';

export interface LiveAdapterInput {
  readonly own: string;
  readonly model: LiveTableModel;
  readonly view: View;
  readonly asked: DecisionRequest | null;
  /** Core's words for `asked`. */
  readonly explanation: DecisionContext | null;
  readonly draft: LiveDecisionDraft | null;
  readonly binding: DecisionBinding | null;
  readonly current: boolean;
  readonly identity: string;
  readonly handIds: readonly string[];
  readonly setHandOrder: Dispatch<SetStateAction<readonly string[]>>;
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  readonly declaring: TablePairing | null;
  readonly attacking: TablePairing | null;
  readonly ordering: TablePick | null;
  readonly state: DraftState;
  readonly draftStep: (next: Partial<DraftStep>) => void;
  readonly take: (options: readonly TableOption[]) => void;
  readonly takes: (options: readonly TableOption[], held?: boolean) => boolean;
  readonly offered: (handle: string) => readonly TableOption[];
  readonly move: Move | null;
  readonly browse: BrowseState | null;
  readonly setBrowse: Dispatch<SetStateAction<BrowseState | null>>;
  readonly autopilot: LiveAutopilot;
  readonly payment: LivePayment;
  readonly stage: LiveStage;
  readonly form: LiveFormState;
  readonly piles: LivePiles;
  /** Shows the viewer's own board again; none while it shows. */
  readonly goHome: (() => void) | null;
  readonly stackMenu: { readonly has: (id: string) => boolean; readonly open: (id: string, anchor: HTMLElement) => void };
  readonly printed: ReadonlyMap<string, PrintedSource>;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly rules: TableRules;
  readonly onRulesChange?: ((rules: TableRules) => void) | undefined;
  readonly phrases?: { readonly ready: boolean; readonly speak: (phrase: TablePhrase) => void } | undefined;
}

const paysWords = (symbols: readonly string[]) => symbols.map((symbol) => /^\d+$/.test(symbol) ? 'generic' : spokenMana(`{${symbol}}`)).join(', ');

/** Shared-table affordance adapter for live games: legal card/seat menus,
 * drag-and-drop combat and hand plays, in-place split steppers, candidates
 * and click dispatch. */
export function useLiveAdapter({
  own, model, view, asked, explanation, draft, binding, current, identity, handIds, setHandOrder,
  pick, pairing, declaring, attacking, ordering, state, draftStep, take, takes, offered,
  move, browse, setBrowse, autopilot, payment, stage, form, piles, goHome, stackMenu, printed, cardAt, rules, onRulesChange, phrases,
}: LiveAdapterInput): PlayAdapter {
  const pileCards = model.pileCards;
  const dropOn = (place: PlayPlace): string | null | undefined =>
    place.card ?? (place.zone === 'battlefield' ? (place.seat ? undefined : null) : place.zone.startsWith('seat:') ? place.zone : undefined);
  const dropPairs = (ids: readonly string[], handle: string | null) => declaring && asked ? dropTablePairs(asked, declaring, state.picks, ids, handle) : null;
  const going = (ids: readonly string[], handle: string | null) => handle && declaring && asked ? dropped(asked, declaring, state.picks, ids, handle) : ids;
  const setPairs = (picks: TableDraft | null) => { if (picks) draftStep({ picks, armed: null }); };
  const attackersOn = (target: string) => attacking?.slots.filter((slot) => (state.picks[slot.slot] ?? []).some((i) => slot.allowed.find((end) => end.index === i)?.handle === target))
    .map((slot) => slot.subject.handle!) ?? [];
  // A hand card dropped on your board plays it when core offers exactly one
  // way to; otherwise its menu opens there with every offer. Dropped on the
  // stack it is cast, where core offers that.
  const playing = current && !!pick && asked?.reason.reason === 'priority';
  const handDrop = (ids: readonly string[], place: PlayPlace) =>
    playing && ids.length === 1 && handIds.includes(ids[0]!) && !place.seat && !place.card
    && (place.zone === 'battlefield' ? offered(ids[0]!) : place.zone === 'stack' ? playOffers(asked, offered(ids[0]!), 'cast') : []).length > 0;
  const handKey = handIds.join(' ');
  // What forbids casting this card or using its abilities, in core's words; it says only at priority.
  const stopped = (id: string, told?: VisibleObject['activation_bans']) => playing ? stoppedCast(explanation, id,
    (by) => sourceName(cardAt(by.object ?? '')?.face.name) ?? printed.get(by.oracle_id)?.name, told) : [];
  // A permanent's own facts name each rule that switches off its abilities.
  const banned = new Map(view.objects.flatMap((object) => object.activation_bans?.length ? [[object.handle, object] as const] : []));
  const prices = useMemo(() => asked ? targetPrices(asked, explanation) : new Map<number, string>(), [asked, explanation]);
  // Core's offer to unlock this door of a Room (CR 709.5e): its locked half
  // takes the click, the bar keeps the same option for the keyboard.
  const doorOption = (id: string, half: 0 | 1) => playing && !payment.sources && !payment.running && !form.splitOn
    ? pick!.options.find((option) => {
      const c = asked!.candidates[option.index];
      return c?.candidate === 'action' && c.action.action === 'unlock_door' && c.action.permanent === id && c.action.half === (half ? 'right' : 'left');
    }) : undefined;

  return useMemo((): PlayAdapter => ({
    canAct: (seat) => seat === own,
    // Live cards move only by core's answers: no manual edit.
    activate: () => true,
    menu: (target) => {
      const { id, ids, group } = target;
      // Right-click lists what core offers on the card, as its hover list
      // does: the playtester's card menu, limited to the legal choices.
      if (!declaring) {
        if (payment.running) return [];
        const { taking } = payment;
        if (taking) return payment.takes.has(id) ? [{ id: 'take', label: takeWords(taking.p.ability)[0], onSelect: () => payment.take(id) }] : [];
        if (payment.sources) return current && !payment.insufficient && !payment.dark(id) && (!payment.taken.has(id) || payment.again(id)) ? [
          ...payment.available.has(id) ? [{ id: 'mana', label: 'Choose mana', onSelect: () => payment.chooseSource(id, true) }] : [],
          ...payment.tappable(id) ? [{ id: 'tap', label: payment.tapHeld.has(id) ? `Undo ${payment.tapVerb(id)}` : payment.tapVerb(id), onSelect: () => payment.tapFor(id) }] : [],
          // A stack's face is a free copy; a reserved copy under it is taken back here.
          ...((held) => held && !payment.tapHeld.has(id) ? [{ id: 'untap', label: `Undo ${payment.tapVerb(held)}`, onSelect: () => payment.tapFor(held) }] : [])(group.find((g) => payment.tapHeld.has(g))),
        ] : [];
        if (!current || !pick || !asked) return [];
        const all = offered(id), here = [...new Map(all.map((option) => [option.index, option])).values()];
        return [...here.flatMap((option): PlayMenuItem[] => {
          // One candidate may fill several slots.
          const same = all.filter((other) => other.index === option.index);
          const picked = same.some((other) => state.picks[other.slot]?.includes(other.index));
          // Held by a place this click can't change (one taken from the start), it offers nothing.
          if (picked && !takes(same, false)) return [];
          return [{ id: `offer:${option.index}`, label: option.label, ...(picked ? { detail: 'Chosen' } : shortCasts(asked).includes(option.index) ? { detail: 'Not enough mana' } : {}),
            ...(option.detail ? { title: option.detail } : {}), disabled: !takes(same), onSelect: () => take(same) }];
        }), ...[...playing && banned.has(id) ? bannedAbilities(banned.get(id)!) : [], ...stopped(id, banned.get(id)?.activation_bans)].map((label, i): PlayMenuItem => ({ id: `stopped:${i}`, label, disabled: true })), ...autopilot.verdict && onRulesChange ? muteItems(here, autopilot.pilotStatus?.abilities ?? [], rules.mutes,
          (key) => printed.get(key.oracle)?.name ?? sourceName(cardAt(id)?.face.name) ?? 'Ability', (mutes) => onRulesChange({ ...rules, mutes })) : []];
      }
      // On a stack of attackers it moves the number standing on it, or with none the whole stack.
      const pile = attacking && ids.length === 1 ? piles.at(group) : null;
      const moving = pile ? group.slice(-((pile.shown && pile.held) || group.length)) : ids;
      const slots = moving.flatMap((cid) => subjectSlots(declaring, cid).slice(0, 1));
      if (!slots.length) return [];
      const ends = [...new Map(slots.flatMap((slot) => slot.allowed).filter((end) => end.handle).map((end) => [end.handle!, end])).values()];
      const paired = slots.some((slot) => (state.picks[slot.slot]?.length ?? 0) > 0);
      const verb = declaring.role === 'attack' ? 'Attack' : 'Block';
      return [{ id: verb.toLowerCase(), label: verb, items: [
        ...ends.map((end): PlayMenuItem => {
          const ready = going(moving, end.handle), picks = dropPairs(ready, end.handle);
          return { id: `pair:${end.index}`, label: end.label, disabled: !picks, ...(picks ? ready.length > 1 ? { detail: `×${ready.length}` } : {} : { detail: declaring.role === 'attack' ? 'Attacking' : 'Blocking' }), onSelect: () => setPairs(picks) };
        }),
        ...(paired ? [{ id: 'pair-none', label: declaring.role === 'attack' ? 'Remove from combat' : "Don't block", separated: true, onSelect: () => setPairs(dropPairs(moving, null)) }] : []),
      ] }];
    },
    ...((attacking || phrases) ? { seatMenu: (seat: string): PlayMenuItem[] => {
      if (seat === own && phrases) {
        return TABLE_PHRASES.map(([id, label]) => ({
          id: `say:${id}`, label, disabled: !phrases.ready, onSelect: () => phrases.speak(id),
        }));
      }
      if (!attacking) return [];
      const all = attacking.slots.filter((slot) => slot.subject.handle).map((slot) => slot.subject.handle!);
      const on = attackersOn(seat);
      const picks = dropPairs(all, seat);
      return [
        { id: 'attack-all', label: 'Attack with every creature that can', disabled: !picks, onSelect: () => setPairs(picks) },
        ...(on.length ? [{ id: 'attack-clear', label: 'Remove its attackers from combat', onSelect: () => setPairs(dropPairs(on, null)) }] : []),
      ];
    } } : {}),
    stackMenu,
    canDrag: (id, zone) => (zone === 'hand' && handIds.includes(id)) || (!!declaring && zone === 'battlefield' && subjectSlots(declaring, id).length > 0),
    // Attackers take blockers dropped on them; planeswalkers and battles take
    // attackers, a whole stack of them.
    ...(declaring ? { cardDrops: attacking ? 'stack' as const : true } : {}),
    canDrop: (ids, place) => {
      if (place.zone === 'hand') return ids.length > 0 && ids.every((id) => handIds.includes(id));
      if (handDrop(ids, place)) return true;
      const handle = dropOn(place);
      // A permanent already attacked keeps a drop that changes nothing, or the
      // mat under it would send the attacker at its player.
      return handle !== undefined && (dropPairs(going(ids, handle), handle) !== null || !!place.card && attackersOn(place.card).some((id) => ids.includes(id)));
    },
    move: (ids, place): PlayMenuTarget | void => {
      if (handDrop(ids, place)) {
        const id = ids[0]!;
        const plays = playOffers(asked!, offered(id), place.zone === 'stack' ? 'cast' : undefined);
        if (plays.length === 1) { take(plays); return; }
        return { id, ids: [id], group: [id], zone: 'hand' };
      }
      const handle = dropOn(place);
      if (handle !== undefined) {
        // A stack asks how many when several of it may attack there together.
        const ready = going(ids, handle);
        if (attacking && handle && place.stack && ready.length > 1) { form.setSplitting({ ids: ready, at: handle, identity }); return; }
        setPairs(dropPairs(ready, handle));
        return;
      }
      if (place.zone !== 'hand' || !ids.every((id) => handIds.includes(id))) return;
      setHandOrder(moveBefore(handIds, ids, place.before ?? null));
    },
    openPile: (id) => { if (pileCards.has(id)) setBrowse((was) => was?.pile === id && was.open ? null : { pile: id, open: true }); },
    pile: piles.key,
    amount: (id, group) => {
      const pile = piles.at(group);
      if (pile) return pile.shown ? { value: String(pile.held), up: pile.held < pile.most, down: pile.held > 0,
        label: `${pile.verb}: ${cardAt(id)?.face.name ?? 'cards'}`, pile: { said: pile.said, ...(pile.take ? { take: pile.take } : {}) } } : null;
      const at = form.splitStep(id);
      return at && { value: String(at.value), label: `${form.splitOn!.control.title}: ${at.field.label}`, up: at.up, down: at.down };
    },
    stepAmount: (id, delta, group) => { const pile = piles.at(group); if (pile) pile.set(pile.held + delta); else form.stepSplit(id, delta); },
    typeAmount: (id, group) => form.setSplitting({ ids: group, at: id, pick: true, identity }),
    candidate: (id) => {
      // The hand's Play offer must not split the preview out of its land stack.
      if (move?.to === 'lands' && move.id === id) return null;
      if (form.splitOn) return form.splitOn.at.has(id) ? { label: form.splitOn.control.title } : null;
      if (current && pairing && asked) return pairCandidate(pairing, asked, state, id);
      if (payment.sources) {
        // A used card shows the mana it makes; a creature tapped for the cost, the part it pays.
        const pays = payment.markOf(id), step = payment.symbols.step, paysFor = payment.paysFor(id), tapped = payment.tapHeld.has(id);
        const says = pays ? `, ${tapped ? 'pays' : 'adds'} ${paysWords(pays)}${paysFor ? ` for ${paysFor}` : ''}` : '';
        const { taking } = payment, given = payment.givenUp.get(id);
        if (taking && payment.takes.has(id)) return { label: `${takeWords(taking.p.ability)[0]} ${payment.nameOf(id)}${says}`, grouped: true, picked: taking.picked.includes(id), ...(pays && { pays }) };
        if (id === taking?.p.plan.source) return { label: `Undo ${payment.nameOf(id)}`, grouped: true, quiet: true, asking: 'now' };
        if (payment.awaiting.includes(id)) return { label: `Undo ${payment.nameOf(id)}`, grouped: true, quiet: true, asking: !taking && id === payment.step ? 'now' : 'later' };
        if (payment.dark(id)) return { label: taking ? `Can't be ${takeWords(taking.p.ability)[1]} for ${taking.p.name}` : `Can't pay ${step ? `for ${step.name}` : partWords(payment.symbols.next!.part)}`, grouped: true, dark: true, ...(payment.used.includes(id) && { pays }) };
        // A card a source takes goes back by a click, and with it that use of the source.
        if (given && (taking || !payment.again(id)) && !(step && payment.movable(id))) return taking ? null : { label: `Undo ${given.word}${says}`, grouped: true, quiet: true, pays };
        if (!payment.insufficient && payment.tapsOnClick(id)) return payment.tapHeld.has(id)
          ? { label: `Undo ${payment.tapVerb(id)}${says}`, grouped: true, quiet: true, pays }
          : payment.tappable(id) ? { label: payment.tapVerb(id), grouped: true, ...(payment.tapSuggest.has(id) && { suggest: payment.tapSuggest.get(id)! }) } : null;
        if (payment.insufficient || !payment.available.has(id)) return null;
        const committed = payment.staged.find(p => p.plan.source === id);
        if (committed && step && payment.movable(id)) return { label: `Move ${payment.nameOf(id)} to ${step.name}${says}`, grouped: true, pays, locked: !!committed.effect };
        // One that can be used once more, such as Phyrexian Altar, stays lit.
        if (committed && payment.again(id)) return { label: `Activate mana ability${says}`, grouped: true, pays, locked: !!committed.effect };
        if (committed) return { label: `Undo ${payment.nameOf(id)}${says}`, grouped: true, quiet: true, pays, locked: !!committed.effect };
        // Nothing is owed any more, so another source does nothing.
        if (payment.symbols.paid || payment.available.get(id)!.every(payment.lacks)) return null;
        const suggested = payment.fill.find(p => p.plan.source === id);
        // While a source asks for its own cost, all that can pay it is lit alike.
        const suggest = step ? [] : [...suggested ? pays ?? [] : [], ...payment.tapSuggest.get(id) ?? []];
        return { label: 'Activate mana ability', grouped: true, ...(suggest.length > 0 && { suggest }), ...(suggested && { locked: !!suggested.effect }) };
      }
      if (payment.follow === id) return { label: 'Choose mana', grouped: true };
      if (stage.handPick) return stage.handPick.candidate(id);
      if (!current || !pick || ordering) return null;
      const here = offered(id), forbidden = stopped(id), said = stopped(id, banned.get(id)?.activation_bans).map((label) => ({ label, quiet: true }));
      // A card core forbids casting is dark and says why; another use of it keeps it lit, saying both.
      if (!here.length) return forbidden.length ? { label: forbidden.join('. '), dark: true, ...(said.length ? { offers: said } : {}) } : null;
      const picked = here.some((option) => state.picks[option.slot]?.includes(option.index));
      // One pick from a Gallery tile's copies: the picked copy alone answers, so the tile gives it back.
      if (pick.single && !picked && (stage.tileCopies.current.get(id) ?? []).some((copy) => copy !== id && offered(copy).some((o) => state.picks[o.slot]?.includes(o.index)))) return null;
      // No slot can take it and it holds no pick: unlit until a pick is removed.
      if (!takes(here)) return null;
      const verbs = [...new Set(here.map((option) => option.verb))];
      // An ordered card shows its place in the order.
      const places = pick.ordered ? here.flatMap((option) => { const at = state.picks[0]?.indexOf(option.index) ?? -1; return at < 0 ? [] : [at + 1]; }) : [];
      // Each distinct candidate on this handle is one choice; a slot repeat is not.
      const count = new Set(here.map((option) => option.index)).size;
      // A mana-only source stays clickable but unlit; the preview lists each action.
      // An ability its own list has (PlayCard.limited) is offered there, unless it can't be paid for.
      const limited = cardAt(id)?.limited, short = shortCasts(asked!), uses = new Map(limited ? here.flatMap(({ index }) => {
        const c = asked!.candidates[index], use = c?.candidate === 'action' && c.action.action === 'activate_ability' && !short.includes(index) ? c.action.ability : null;
        const key = use?.ability === 'printed' ? `activated:${use.index}` : use?.ability === 'gained' ? `gained:${use.index}` : null;
        return key && limited.some((ability) => ability.id === key) ? [[index, key] as const] : [];
      }) : []);
      const { quiet } = cardOffers(asked!, here), { offers } = cardOffers(asked!, here.filter(({ index }) => !uses.has(index)));
      const verb = verbs.length === 1 ? verbs[0]! : `${here.length} choices`;
      // A seat's chip says core's action, not the target slot's name.
      const actions = [...new Set(here.map((option) => option.action))];
      // Offered to several of the bar's numbered targets, it says which it is chosen for.
      const mine = picked && !pick.single ? (namedSlots(asked!, draft?.explanation) ?? []).flatMap(({ slot, name }, i) => here.some((option) => option.slot === slot && state.picks[slot]?.includes(option.index)) ? [{ at: i + 1, name }] : []) : [];
      const action = actions.length === 1 && actions[0] ? [actions[0], mine.map(({ at }) => at).join(', ')].filter(Boolean).join(' ') : undefined;
      // CR 601.2c: a target too dear may still be chosen.
      const dear = asked!.reason.reason === 'targets' && here.every(({ index }) => short.includes(index)), price = prices.get(here[0]!.index);
      return { ...(dear ? { dear } : {}), ...(price ? { price } : {}), label: places.length ? `${verb} ${places.join(', ')}` : verbs.length > 1 && mine.length ? mine.map(({ at, name }) => `${at}. ${name}`).join(' ') : verb, picked, ...(action ? { short: action } : {}),
        ...(count > 1 ? { count } : {}), ...(payment.payment && pick.single ? { grouped: true } : {}), ...(quiet || !picked && piles.idle?.has(id) ? { quiet: true } : {}),
        ...(offers.length || said.length ? { offers: [...offers, ...said] } : {}), ...(uses.size ? { uses: [...uses.values()] } : {}) };
    },
    door: (id, half) => doorOption(id, half)?.label ?? null,
    openDoor: (id, half) => { const option = doorOption(id, half); if (option) take([option]); },
    choose: (id, group) => {
      if (payment.running) return;
      // A click adds one, as + does.
      if (form.splitOn) { form.stepSplit(id, 1); return; }
      const pile = piles.at(group);
      if (current && pairing && asked) {
        if (pile) { pile.click(); return; }
        const next = pairChoose(pairing, asked, state, id);
        if (!next) return;
        draftStep(next);
        // Sent at a planeswalker on another board, with attackers left to send: back to the viewer's own.
        const at = state.armed;
        if (attacking && at !== null && next.armed === null && (next.picks[at]?.length ?? 0) > (state.picks[at]?.length ?? 0)
          && attacking.slots.some((slot) => slot.allowed.length > 0 && !next.picks[slot.slot]?.length)) goHome?.();
        return;
      }
      if (payment.taking) { payment.take(id); return; }
      if (payment.sources) { if (payment.givenUp.has(id) || !payment.tapsOnClick(id)) payment.chooseSource(id); else payment.tapFor(id); return; }
      if (payment.follow === id) { payment.resetEdit(); return; }
      if (stage.handPick) { stage.handPick.choose(id); return; }
      if (!current || !pick || !asked) return;
      if (pile) { pile.click(); return; }
      const here = offered(id);
      if (!here.length) return;
      // Several candidates on one card (two costs of one spell, two
      // triggers of one object) each stay selectable by index from the bar.
      // In an open pile, any seat's, they open in the card's menu, at the
      // card, and the panel's bar stays.
      if (new Set(here.map((option) => option.index)).size > 1) {
        if (browse && pileCards.get(browse.pile)?.some((card) => card.id === id)) return 'menu';
        draftStep({ focus: id });
        return;
      }
      take(here);
    },
  }), [own, current, pick, pairing, declaring, asked, explanation, state, draft, binding, payment.sources, payment.running, payment.ready, payment.staging, payment.readNow, payment.probe, payment.probing, payment.advised, payment.payment, payment.edited, payment.follow, view, autopilot.canYield, rules, onRulesChange, phrases?.ready, phrases?.speak, autopilot.verdict, autopilot.pilotStatus, printed, handKey, pileCards, browse, piles.key, stage.handPlaces, form.formDraft, goHome]);
}
