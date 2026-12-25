/** Finite all-White Commander development policy. Only permitted DTOs enter it. */
import type { Candidate, Observation, Answer, PublicManifest } from '../client.ts';
import type { ManaCost, VisibleObject } from '../../generated/protocol-types.js';
import { minimumPick } from './foundations-consumer.ts';

const ISAMARU_ORACLE_ID = 'cfb756dd-6fe1-430a-8f04-8b10cac62a86';

function fail(): never { throw new Error('commander_policy_unsupported'); }
function quantity(value: string): bigint {
  if (!/^(0|-?[1-9][0-9]*)$/.test(value)) return fail();
  return BigInt(value);
}
function whiteCost(cost: ManaCost): bigint {
  const generic = quantity(cost.generic);
  if (generic < 0n || cost.parts?.length || cost.colored.some(color => color !== 'W')) return fail();
  return generic + BigInt(cost.colored.length);
}
/**
 * The host/transport validates schemas; this policy supports only the admitted
 * all-Isamaru foundation pod. It casts no optional spells or activated abilities.
 * Public commander history supplies tax; quantities never pass through Number.
 */
export function commanderDevelopmentPolicy(
  observation: Observation, viewer: number, manifest: PublicManifest,
): Answer | null {
  const view = observation.view;
  if (view.viewer !== viewer || !Number.isSafeInteger(viewer) || viewer < 0 || viewer >= view.players.length) return fail();
  const request = observation.decision;
  if (request === null) return null;
  if (request.player !== viewer || manifest.profile !== 'commander-foundations-v1') return fail();
  const [commanderId, ...partners] = manifest.decks[viewer]?.commanders ?? [];
  if (commanderId !== ISAMARU_ORACLE_ID || partners.length !== 0
    || manifest.decks.some(deck => deck.commanders.join() !== commanderId)) return fail();
  const isPlains = (card: VisibleObject): boolean => card.characteristics?.kind === 'land'
    && card.characteristics.basic && card.characteristics.subtypes.includes('Plains');
  const untappedPlains = (): VisibleObject[] => view.objects.filter(card => card.zone.zone === 'battlefield'
    && card.controller === viewer && !card.tapped && isPlains(card));
  const ownPool = view.players.find(player => player.player === viewer)?.mana;
  const white = (): bigint => {
    if (ownPool === undefined) return fail();
    const amount = ownPool.reduce((n, mana) => mana.color === 'W' && !mana.rule ? n + quantity(mana.amount) : n, 0n);
    return amount < 0n ? fail() : amount;
  };
  const {shape,candidates} = request;
  function pick(test:(candidate:Candidate)=>boolean):Answer {
    if (shape.shape !== 'pick' || shape.slots.length !== 1) return fail();
    const i=shape.slots[0]?.allowed.find(i => candidates[i] !== undefined && test(candidates[i]!));
    return i === undefined ? fail() : {answer:'pick', picks:[[i]]};
  }
  const pass = () => pick(c=>c.candidate==='action' && c.action.action==='pass');
  switch(request.reason.reason){
    case 'opening_hand': return pick(c=>c.candidate==='flag' && c.flag==='keep');
    case 'commander_return': return pick(c=>c.candidate==='flag' && c.flag==='command_zone');
    case 'bottom_opening': return shape.shape==='order' ? {answer:'order',order:shape.items.slice(0,shape.min)} : fail();
    case 'priority': {
      if (view.active !== viewer || view.priority !== viewer || view.stack.length !== 0
        || !['precombat_main', 'postcombat_main'].includes(view.turn.step)) return pass();
      if (view.turn.lands_played === 0) {
        const land = view.objects.find(card => card.owner === viewer && card.zone.zone === 'hand'
          && card.zone.owner === viewer && isPlains(card));
        if (land !== undefined) return pick(c=>c.candidate==='action' && c.action.action==='play_land' && c.action.object===land.handle);
      }
      const card = view.objects.find(card => card.oracle_id === commanderId && card.owner === viewer
        && card.zone.zone === 'command' && card.zone.owner === viewer);
      if (card === undefined) return pass();
      const history = view.commanders.find(row => row.oracle_id === commanderId && row.history.owner === viewer);
      if (history === undefined || card.characteristics === undefined || card.characteristics === null) return fail();
      const tax = quantity(history.next_tax);
      if (tax < 0n) return fail();
      const required = whiteCost(card.characteristics.mana_cost) + tax;
      return white() + BigInt(untappedPlains().length) >= required
        ? pick(c=>c.candidate==='action' && c.action.action==='cast' && c.action.card===card.handle) : pass();
    }
    case 'mana': {
      if(shape.shape!=='pay' || shape.step.step!=='produce') return fail();
      const source=shape.step.sources.map(s=>s.candidate).find(i=> {
        const c=candidates[i];
        return c?.candidate==='action' && c.action.action==='activate_mana' && untappedPlains().some(land=>land.handle===('object' in c.action && c.action.object));
      });
      if(white()>=whiteCost(shape.cost) || source===undefined) return {answer:'pay',pay:{step:'finish',undo_on_failure:true}};
      return {answer:'pay',pay:{step:'activate',source}};
    }
    case 'spend_mana': {
      if(shape.shape!=='pay' || shape.step.step!=='spend') return fail();
      let required=whiteCost(shape.cost);
      const units=shape.pool.flatMap((mana,group)=>{
        const held=quantity(mana.amount), amount=mana.color!=='W' || mana.rule ? 0n : held<required ? held : required;
        required-=amount;
        return amount>0n ? [{group,amount:String(amount)}] : [];
      });
      if(required!==0n) return fail();
      return {answer:'pay',pay:{step:'spend',units}};
    }
    case 'attackers': {
      if(shape.shape!=='declare') return fail();
      // Where a rule asks for an attack, the host's own declaration stands.
      if(shape.default) return {answer:'pick',picks:shape.default};
      return {answer:'pick',picks:shape.rows.map(slot=>{
        const c=candidates[slot.subject];
        const card=c?.candidate==='object' && view.objects.find(o=>o.handle===c.object);
        if(!card || card.oracle_id!==commanderId || !card.attack_ready || card.tapped || quantity(card.characteristics?.power ?? '0')<=0n) return [];
        const players=slot.allowed.flatMap(i=>{const c=candidates[i];return c?.candidate==='player'?[{i,p:c.player}]:[];});
        const seats=view.players.length;
        players.sort((a,b)=>(a.p-viewer+seats)%seats-(b.p-viewer+seats)%seats);
        return players[0]?[players[0].i]:[];
      })};
    }
    default: return minimumPick(shape) ?? fail();
  }
}
