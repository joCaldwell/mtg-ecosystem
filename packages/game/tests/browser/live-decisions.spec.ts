import { type Locator, type Page } from '@playwright/test';
import { expect, freshTest, gotoJoin, test } from './shared-page.ts';
import { readFileSync } from 'node:fs';
import opening from '../current-opening.ts';
import type { Decision, SeatResume } from '@multiverse/game-server-sdk';

// Synthetic host requests over an unchanged permitted capture. Tests establish
// App/SDK/journal composition, never native rules or source-backed reachability.
test.use({ trace: 'off', screenshot: 'off', video: 'off' });
const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commanders: [catalog.definitions[0].oracle_id], cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const identity = { protocol_version: 2, match_id: opening.resume.match_id, engine_build_id: opening.resume.engine_build_id, server_build_id: opening.resume.server_build_id, catalog_sha256: opening.resume.catalog_sha256 };
/** Mana as core lists it: one entry per color. */
const mana = (amounts: Record<string, string>) => Object.entries(amounts).map(([key, amount]) => ({ key, color: key as 'G', amount }));
async function host(page: Page, mode: 'name' | 'opening' | 'discard' | 'payment' | 'produce' | 'board' | 'land' | 'number' | 'priority' | 'trigger' | 'glow' | 'attack' | 'block' | 'search' | 'scry' | 'put-back' | 'inspected' | 'type' | 'divide' | 'split' | 'keep' | 'aim' | 'target' | 'replace' | 'players' | 'triggers' | 'sacrifice' | 'stay', options: { forecast?: object[]; signets?: boolean; drafted?: Record<string, object[]>; unmet?: boolean; was?: boolean; looked?: number; step?: string; aimed?: boolean; late?: boolean; floating?: boolean; equivalent?: boolean; spends?: boolean; refuse?: boolean; unchecked?: boolean; held?: boolean; announce?: boolean; handover?: boolean; anyColor?: boolean; doubled?: boolean; watching?: boolean; umbras?: boolean; hit?: boolean; piles?: boolean; leaves?: boolean; declared?: boolean; asks?: boolean; tappers?: 'G' | 'GW'; short?: boolean | 'unplanned'; delve?: number; creatures?: boolean; full?: boolean; modes?: string[]; many?: number; nothing?: boolean; optional?: boolean; pairs?: boolean; reserve?: Record<string, string>; stop?: SeatResume['stop']; yard?: boolean; walker?: boolean; stopped?: boolean; priced?: boolean; bargained?: boolean; dear?: boolean } = {}) {
  let read = { ...structuredClone(opening.resume), ...options.stop && { lifecycle: { status: 'resource_paused' }, stop: options.stop } } as SeatResume;
  if (read.state.status !== 'available') throw Error('fixture');
  const hand = read.state.observation.view.objects.filter(object => object.zone.zone === 'hand' && object.owner === 0);
  const token = 'synthetic-current-decision';
  const base = {player:0,token};
  const pick = {shape:'pick',slots:[{role:{role:'choice'},subject:null,allowed:[0],min:1,max:1,repeat:false}],rules:[]} satisfies Decision['shape'];
  const asked = read.state.observation.decision!;
  const announce: Decision = {...base,reason:{reason:'announce_x'},candidates:[],shape:{shape:'number',min:options.optional ? '0' : '1',max:'3'}};
  // The fixture's own opening hand, after one mulligan.
  const request: Decision = mode === 'opening' ? {...asked,reason:{...asked.reason,mulligans_taken:1,bottom_if_mulligan:1} as never}
    : mode === 'discard' ? {...base,reason:{reason:'resolve_card_choice'},shape:{...pick,slots:[{...pick.slots[0]!,min:0}]},candidates:[{candidate:'object',object:hand[0]!.handle}]}
    : mode === 'payment' ? {...base,reason:{reason:'spend_mana',source:null},candidates:[],shape:{shape:'pay',cost:{generic:'9007199254740993',colored:['U']},pool:mana({U:'1',C:'9007199254740993'}),step:{step:'spend',forced:{step:'spend',units:[{group:0,amount:'1'},{group:1,amount:'9007199254740993'}]}}}}
    // A spell's mana payment on its produce step: two offered sources on hand objects.
    : mode === 'produce' ? {...base,reason:{reason:'mana',source:null},candidates:[...hand.slice(0,2).map(object=>({candidate:'action' as const,action:{action:'activate_mana' as const,object:object.handle}})), ...hand.slice(2,options.tappers ? 4 : 3).map(object=>({candidate:'object' as const,object:object.handle}))],
      shape:{shape:'pay',anchor:options.declared ? {anchor:'declaration'} : {anchor:'stack',stack:'synthetic-stack'},cost:{generic:options.tappers === 'GW' ? '1' : '2',colored:options.anyColor ? ['C'] : [...options.tappers ?? 'G'] as 'G'[]},...options.anyColor && {any_mana:{owed:{generic:'1',colored:['W','C']},spend:'any_color'}},pool:mana(options.reserve ?? {}),step:{step:'produce',tap_payers:options.tappers ? [2,3].map(candidate=>({candidate,pays:[{color:'G' as const},...candidate === 2 ? [{color:'W' as const}] : [],'generic' as const].map(symbol=>({via:'convoke' as const,symbol}))})) : [{candidate:2,...options.creatures && {creature:'other'},pays:[{via:'convoke',symbol:'generic'}]}],tapped:[],sources:[0,1].map(candidate=>({candidate,...options.creatures && {creature:candidate ? 'other' : 'own'},options:[{outputs:[[candidate ? 'G' : 'C']],reversible:true}]})),equivalent:!!options.equivalent}}}
    // Paying from a board: Plains ×5 (one tapped before), a dual and a Talisman stand-in.
    : mode === 'board' ? {...base,cancel:true,reason:{reason:'mana',source:null},candidates:hand.slice(1).map(object=>({candidate:'action' as const,action:{action:'activate_mana' as const,object:object.handle}})),
      shape:{shape:'pay',anchor:{anchor:'stack',stack:'synthetic-stack'},cost:{generic:'2',colored:['B']},pool:mana(options.reserve ?? {}),step:{step:'produce',tap_payers:[],tapped:[],sources:(options.signets ? [0,1,3,4] : [0,1,2,3,4,5]).map(candidate=>({candidate,
        options: options.signets && candidate > 2 ? [{outputs:[['W','B']],reversible:true,cost:{generic:'1',colored:[]}}] : candidate === 5 ? [{outputs:[['C']],reversible:true}, {outputs:[['W'],['B']],effects:[{effect:'damage',amount:'1'}],reversible:false}]
          : [{outputs:candidate === 4 ? [['W'],['B']] : [['W']],reversible:true,...candidate === 4 && {cost:{generic:'0',colored:[]},hybrid:[{colors:['W','B'] as ['W','B']}]}}]})),equivalent:false}}}
    : mode === 'land' ? {...base,reason:{reason:'priority'},shape:pick,candidates:[{candidate:'action',action:{action:'play_land',object:hand[0]!.handle}}]}
    // Two cards in the viewer's graveyard core offers to cast, the second short on mana, and a hand card with two ways to be played.
    : options.yard ? {...base,reason:{reason:'priority'},shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4]}]},candidates:[{candidate:'action',action:{action:'pass'}},...hand.slice(1,3).map(object=>({candidate:'action' as const,action:{action:'cast' as const,card:object.handle}})),...(['play_land','play_land_back_face'] as const).map(action=>({candidate:'action' as const,action:{action,object:hand[0]!.handle}}))],mana_hint:{kind:'short_casts',candidates:[2]}}
    : mode === 'priority' || mode === 'trigger' ? {...base,reason:{reason:'priority'},shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1]}]},candidates:[{candidate:'action',action:{action:'pass'}},{candidate:'action',action:{action:'play_land',object:hand[0]!.handle}}]}
    // Priority over three hand objects: one only taps for mana, one has a mana
    // and another ability, one can be cast.
    : mode === 'glow' ? {...base,reason:{reason:'priority'},shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4]}]},candidates:[{candidate:'action',action:{action:'pass'}},
      {candidate:'action',action:{action:'activate_mana',object:hand[0]!.handle}},{candidate:'action',action:{action:'activate_mana',object:hand[1]!.handle}},
      {candidate:'action',action:{action:'activate_ability',object:hand[1]!.handle,ability:{ability:'printed',index:0}}},{candidate:'action',action:{action:'cast',card:hand[2]!.handle}}]}
    // Phyrexian Revoker: a nonland card's name, first of a permanent another seat controls.
    : mode === 'name' ? {...base,reason:{reason:'choose_value',kind:'card_name'},candidates:[{candidate:'object',object:hand[1]!.handle}],
      shape:{shape:'name',filter:{without:['land']},suggestions:[{candidate:0,name:'Seen Card'}],fallback:'Seen Card'}}
    // Declarations over hand objects: one row per creature, as core sends them.
    : mode === 'attack' ? {...base,reason:{reason:'attackers'},candidates:[{candidate:'object',object:hand[0]!.handle},{candidate:'object',object:hand[1]!.handle},{candidate:'player',player:1},{candidate:'player',player:2}],
      shape:{shape:'declare',act:'attack',rows:[{subject:0,allowed:[2,3],most:1,wants:0,others:0},{subject:1,allowed:[3],most:1,wants:0,others:0}],pairs:[],ends:[],limits:[]}}
    : mode === 'block' ? {...base,reason:{reason:'blockers'},candidates:[{candidate:'object',object:hand[0]!.handle},{candidate:'object',object:hand[1]!.handle},{candidate:'object',object:hand[2]!.handle}],
      shape:{shape:'declare',act:'block',rows:[{subject:0,allowed:[1,2],most:2,wants:0,others:0}],pairs:[],ends:[],limits:[]}}
    // Up to two of six library cards; one creature type of twelve.
    : mode === 'search' ? {...base,reason:{reason:'search_library'},candidates:hand.slice(1).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4,5],min:0,max:2}]}}
    // Scry N: core's bottom pick over the looked-at cards, top first.
    // A counterspell's target: every candidate is a spell on the stack.
    : mode === 'sacrifice' ? {...base,cancel:true,reason:{reason:'sacrifice_cost'},candidates:hand.slice(1).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4,5],min:5,max:5}]}}
    // Up to one of two permanents for each of two opponents, as Windgrace's Judgment asks.
    : options.pairs ? {...base,reason:{reason:'targets',specs:[]},candidates:[...[1,2].map(player=>({candidate:'player' as const,player})),...hand.slice(1,5).map(object=>({candidate:'object' as const,object:object.handle}))],
      shape:{...pick,slots:[0,1].map(i=>({...pick.slots[0]!,role:{role:'target' as const,spec:i},subject:i,allowed:[2+2*i,3+2*i],min:0}))}}
    : mode === 'target' ? {...base,reason:{reason:'targets',specs:[]},candidates:hand.slice(1,options.dear ? 3 : 2).map(object=>({candidate:'object' as const,object:object.handle})),...options.dear && {mana_hint:{kind:'short_casts' as const,candidates:[1]}},
      shape:{...pick,slots:[{...pick.slots[0]!,allowed:options.dear ? [0,1] : [0],role:{role:'target',spec:0}}]}}
    : mode === 'aim' ? {...base,cancel:true,reason:{reason:'targets',specs:[]},candidates:hand.slice(1,3).map(object=>({candidate:'stack' as const,stack:object.handle})),shape:{...pick,slots:options.modes ? [0,1].map(i=>({...pick.slots[0]!,role:{role:'target' as const,spec:i},allowed:[i]})) : [{...pick.slots[0]!,role:{role:'target' as const,spec:0},...(options.was ? {min:0} : {}),allowed:options.unmet ? [] : [0,1]}]}}
    // Which of two permanents' replacement effects applies first (CR 616.1).
    : mode === 'replace' ? {...base,reason:{reason:'replacement',affected:{entity:'player',player:0}},candidates:hand.slice(1,3).map(object=>({candidate:'replacement' as const,choice:options.hit ? {kind:'damage' as const,damage:'d',effect:`e-${object.handle}`} : options.umbras ? {kind:'destroy' as const,effect:`e-${object.handle}`} : {kind:'effect' as const,effect:`e-${object.handle}`,source:object.handle}})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1]}]}}
    : mode === 'stay' ? {...base,reason:{reason:'stay_tapped'},candidates:hand.slice(1,1+options.many!).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1].slice(0,options.many),min:0,max:options.many!}]}}
    : mode === 'keep' ? {...base,reason:{reason:'choose_for_each',member:1,types:options.modes ? ['Artifact','Creature'] : ['Creature']},candidates:hand.slice(1,3).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:(options.modes ? [[0],[0,1]] : [[0,1]]).map(allowed=>({...pick.slots[0]!,allowed}))}}
    : mode === 'scry' ? {...base,reason:{reason:'library_partition',destination:'bottom'},candidates:hand.slice(1,1+(options.looked ?? 1)).map(object=>({candidate:'object' as const,object:object.handle})),
      shape:{...pick,slots:[{...pick.slots[0]!,allowed:[...Array(options.looked ?? 1).keys()],min:0,max:options.looked ?? 1}]}}
    // Brainstorm: two of three hand cards back on top, first on top.
    : mode === 'put-back' ? {...base,reason:{reason:'order_library_top'},candidates:hand.slice(1,4).map(object=>({candidate:'object' as const,object:object.handle})),shape:{shape:'order',items:[0,1,2],min:2,max:2}}
    // One trigger, then three alike (or `many` less one), to order.
    : mode === 'triggers' ? {...base,reason:{reason:'order_triggers'},...(items => ({candidates:items.map(i=>({candidate:'trigger' as const,trigger:`t${i}`})),shape:{shape:'order',items,min:items.length,max:items.length}}))([...Array(options.many ?? 4).keys()])}
    // Fact or Fiction: five revealed cards into two piles.
    : options.piles ? {...base,reason:{reason:'separate_piles'},candidates:hand.slice(1,6).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4],min:0,max:5}]}}
    // A look at three cards, none of which may be taken.
    : options.nothing ? {...base,reason:{reason:'choose_inspected'},candidates:[],shape:{...pick,slots:[{...pick.slots[0]!,allowed:[],min:0,max:0}]}}
    // Impulse: one of three looked-at cards.
    : mode === 'inspected' ? {...base,reason:{reason:'choose_inspected'},candidates:hand.slice(1,4).map(object=>({candidate:'object' as const,object:object.handle})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2]}]}}
    : mode === 'type' ? {...base,reason:{reason:'choose_value',kind:'creature_type'},candidates:['Elf','Goblin','Human','Merfolk','Zombie','Angel','Dragon','Faerie','Giant','Knight','Soldier','Wizard'].map(kind=>({candidate:'creature_type' as const,kind})),
      shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4,5,6,7,8,9,10,11],max:options.looked ?? 1}]}}
    // Proliferate: any number of the other players.
    : mode === 'players' ? {...base,reason:{reason:'choose_inspected'},candidates:[1,2,3].slice(3 - (options.many ?? 3)).map(player=>({candidate:'player' as const,player})),shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2].slice(3 - (options.many ?? 3)).map((_, i) => i),min:0,max:3}]}}
    // 4 damage divided over two creatures and a player, at least 1 each.
    : mode === 'divide' ? {...base,reason:{reason:'divide'},candidates:[{candidate:'object',object:hand[0]!.handle},{candidate:'object',object:hand[1]!.handle},{candidate:'player',player:1}],
      shape:{shape:'distribute',total:'4',default_amounts:['1','1','1'],buckets:[0,1,2].map(candidate=>({candidate,min:'1',max:'4'})),gates:[]}}
    // Axebane Guardian's three in any combination of colours, as core splits it.
    : mode === 'split' ? {...base,cancel:true,reason:{reason:'mana_color',source:hand[0]!.handle,amount:'3'},candidates:(['W','U','B','R','G'] as const).map(color=>({candidate:'color' as const,color})),
      shape:{shape:'distribute',total:'3',buckets:[0,1,2,3,4].map(candidate=>({candidate,min:'0',max:'3'})),default_amounts:['3','0','0','0','0'],gates:[]}}
    : announce;
  // A look's library shows only what it took in: three cards, or five to split.
  if (mode === 'search' || mode === 'scry' || mode === 'inspected') for (const object of hand.slice(1, mode !== 'inspected' ? undefined : options.piles ? 6 : 4)) object.zone = { zone: 'library', owner: 0 } as never;
  if (options.yard) {
    for (const object of hand.slice(1, 3)) object.zone = { zone: 'graveyard', owner: 0 } as never;
    read.state.observation.view.players[0]!.graveyard = hand.slice(1, 3).map(object => object.handle);
    read.state.observation.view.players[0]!.hand_count -= 2;
  }
  // Past the opening, so stops and yields read a turn step.
  // Priority waits in Main 1, a Standard stop on the viewer's own turn.
  if (mode === 'name' || mode === 'priority' || mode === 'land' || mode === 'trigger' || mode === 'glow' || mode === 'attack' || mode === 'block' || mode === 'board' || mode === 'scry' || mode === 'search' || mode === 'put-back' || mode === 'inspected' || mode === 'divide' || mode === 'split' || mode === 'keep' || mode === 'aim' || mode === 'target' || mode === 'replace' || mode === 'players' || mode === 'triggers' || mode === 'sacrifice' || mode === 'stay') {
    read.state.observation.view.setup = null;
    read.state.observation.view.turn.step = (options.step ?? (mode === 'attack' ? 'declare_attackers' : mode === 'block' ? 'declare_blockers' : 'precombat_main')) as never;
  }
  if (options.full) read.state.observation.view.objects.push(...Array.from({ length: 30 - hand.length }, (_, i) => ({ ...structuredClone(hand[i % hand.length]!), handle: `full-${i}` })));
  // The first attacker stands on the battlefield, where its attack requirement's mark shows.
  if (mode === 'attack' || mode === 'split') hand[0]!.zone = { zone: 'battlefield' } as never;
  if (mode === 'attack' && options.creatures) hand[1]!.zone = { zone: 'battlefield' } as never;
  // A planeswalker of Seat 2's that the first creature may attack.
  if (options.walker && request.shape.shape === 'declare') {
    read.state.observation.view.objects.push({ ...structuredClone(hand[2]!), handle: 'walker', owner: 1, controller: 1, zone: { zone: 'battlefield' } as never });
    request.candidates.push({ candidate: 'object', object: 'walker' });
    request.shape.rows[0]!.allowed.push(4);
  }
  if (mode === 'divide') for (const object of hand.slice(0, 2)) object.zone = { zone: 'battlefield' } as never;
  if (mode === 'sacrifice' || mode === 'stay') for (const object of hand.slice(1)) object.zone = { zone: 'battlefield' } as never;
  if (mode === 'name') Object.assign(hand[1]!, { zone: { zone: 'battlefield' }, controller: 1 });
  if (mode === 'keep' || mode === 'replace') for (const object of hand.slice(1, 3)) Object.assign(object, { zone: { zone: 'battlefield' }, controller: 1 });
  if (mode === 'keep') read.state.observation.view.choosing = { chooser: 0, member: 1, picks: [[1, hand[1]!.handle]], fate: 'kept', answers: [[1, true]] };
  if (mode === 'number') read.state.observation.view.choosing = { chooser: 0, member: 0, picks: [], answers: [[1, true]] };
  if (mode === 'target') {
    const { view } = read.state.observation;
    view.players.push({ ...view.players[1]!, player: 4 });
    view.live_turn_order.push(4);
    for (const object of hand.slice(1, options.dear ? 3 : 2)) Object.assign(object, { zone: { zone: 'battlefield' }, controller: options.dear ? 0 : 4 });
  }
  if (options.pairs) hand.slice(1, 5).forEach((object, i) => Object.assign(object, { zone: { zone: 'battlefield' }, controller: i < 2 ? 1 : 2 }));
  else if (mode === 'aim') read.state.observation.view.stack = hand.slice(1, 3).map(object => (object.zone = { zone: 'stack' } as never, { handle: object.handle, spell: object.handle, controller: 1, cast_complete: true, targets: [] })) as never;
  // Another seat's triggered ability on top of the stack, from a hand object's card.
  // `aimed`: it targets the viewer, so the safety valve stops for it.
  if (mode === 'trigger') read.state.observation.view.stack = [{ handle: 'synthetic-trigger', spell: null, controller: 1, cast_complete: true, targets: options.aimed ? [{ entity: 'player', player: 0 }] : [],
    triggered: { handle: 'synthetic-trigger-t', oracle_id: hand[0]!.oracle_id, source: { announced: hand[0]!.handle, current: hand[0]!.handle }, ability: { origin: 'intrinsic', index: 0 } } }] as never;
  const name = mode === 'type' ? 'Creature type' : mode === 'search' ? 'Library' : mode === 'scry' ? 'Opt' : mode === 'put-back' ? 'Brainstorm' : 'Test';
  const submit = mode === 'attack' ? 'Attack' : mode === 'block' ? 'Block' : mode === 'search' ? 'Find' : mode === 'discard' ? 'Discard' : mode === 'put-back' ? 'Set order' : mode === 'triggers' ? 'Stack' : mode === 'inspected' ? 'Confirm' : mode === 'divide' ? 'Deal damage' : mode === 'sacrifice' ? 'Sacrifice' : mode === 'stay' ? 'Keep tapped' : 'Pay';
  const prompt = mode === 'type' ? 'Choose a creature type' : mode === 'search' ? 'Find up to 2 cards' : 'Choose';
  // The opening hand keeps core's own words, as core writes them after one mulligan.
  read.state.observation.decision_context = mode === 'opening' ? { ...read.state.observation.decision_context!, candidates: [{ text: 'Keep 7' }, { text: 'Mulligan −1' }] } : { name, prompt, submit,
    ...(request.cancel ? { cancel: 'Cancel cast' } : {}), ...(options.declared ? { production: { activate: 'Activate', finish: 'Redeclare', exit: true } } : {}), ...(mode === 'triggers' ? { direction: 'resolves_last_first' as const } : {}),
    ...(mode === 'discard' ? { empty: 'Discard none' } : mode === 'search' ? { empty: 'Find nothing' } : mode === 'attack' ? { empty: 'No attacks' } : mode === 'block' ? { empty: 'No blocks' } : mode === 'stay' ? { empty: options.many === 1 ? 'Untap' : 'Untap all' } : {}),
    ...(options.was ? { empty: 'Keep target', slots: [{ name: 'Card 1', empty: 'Keep target', original: { name: 'Card 2' } }] } : mode === 'attack' ? { slots: [{ name: 'Card 1', requirement: 'Card 1 must attack' }, { name: 'Card 2' }] } : options.modes ? { slots: options.modes.map((mode, i) => ({ name: `Card ${i + 1}`, mode })) } : {}),
    candidates: request.candidates.map((c, i) => ({
      text: c.candidate === 'creature_type' ? c.kind : c.candidate === 'action' ? c.action.action : `Card ${i + 1}`,
      verb: mode === 'search' ? 'Find' : mode === 'discard' ? 'Discard' : mode === 'players' ? 'Proliferate' : mode === 'sacrifice' ? 'Sacrifice' : 'Choose',
      // As core does: the six searched cards are one oracle card and face.
      ...(mode === 'replace' ? { source: { ability: 0, kind: 'effect', object: hand[i + 1]!.handle, oracle_id: hand[i + 1]!.oracle_id!, text: 'If one or more artifact tokens would be created under your control, those tokens plus an additional 1/1 colorless Thopter artifact creature token with flying are created instead. '.repeat(2) } } : {}),
      ...(options.hit ? { text: `Card ${i + 1} · Bear · 6 → ${i} to you`, hit: { amount_before: '6', amount_after: `${i}`, damage: 'd', damage_source: { announced: 'x', current: null }, effect: `e${i}`, effect_controller: 0,
        effect_source: { announced: hand[i + 1]!.handle, current: hand[i + 1]!.handle }, kind: 'prevent_damage' as const } } : {}),
      ...(mode === 'triggers' ? { ...(i !== 1 ? { text: 'Warden', ordinal: i || 1 } : {}), source: { ability: 0, kind: 'triggered' as const, object: hand[+(i !== 1)]!.handle, oracle_id: hand[+(i !== 1)]!.oracle_id!, text: 'You gain 1 life.' } } : {}),
      ...(options.dear ? { mana: { generic: i ? '3' : '1', colored: ['B' as const] } } : {}),
      ...(options.umbras ? { text: 'Destroy Hyena Umbra instead', ordinal: i + 1 } : {}),
      ...(mode === 'search' ? { group: { first: 0, count: request.candidates.length } } : {}),
    })),
  };
  if (options.short === true) request.mana_hint = { kind: 'insufficient' };
  if (options.dear && mode === 'produce') Object.assign(request, { back: 'targets' });
  if (options.stopped) {
    read.state.observation.decision_context!.stopped = [{ cards: [hand[1]!.handle, hand[2]!.handle], text: 'Only one spell each turn.' }];
    hand[2]!.zone = { zone: 'graveyard', owner: 0 } as never;
    Object.assign(read.state.observation.view.players[0]!, { graveyard: [hand[2]!.handle], hand_count: hand.length - 1 });
  }
  if (options.priced && request.shape.shape === 'declare') Object.assign(request.shape, { pairs: [{ row: 0, candidate: 2, charge: 1, wants: 0 }], prices: [{ row: 0, charge: 1, mana: { generic: '2', colored: [] } }] });
  read.state.observation.decision = request;
  if (options.forecast) Object.assign(read.state.observation, { combat_forecast: options.forecast });
  // Seat 2 chooses for the viewer, who only watches; core names the fate.
  if (options.watching) hand[0]!.zone = { zone: 'battlefield' } as never;
  if (options.watching) Object.assign(read.state.observation, { decision: null, view: { ...read.state.observation.view, priority: null, choosing: { chooser: 1, member: 0, picks: [[0, hand[0]!.handle]], fate: 'sacrificed', answers: [[0, true], [2, false]] } } });
  if (options.floating) Object.assign(read.state.observation.view.players[0]!, { mana: [{ key: 'U', color: 'U', amount: '1', emptying: true }] });
  if (options.reserve) read.state.observation.view.players[0]!.mana = mana(options.reserve);
  if (mode === 'board') {
    const [dual, talisman] = [hand[5]!, hand[6]!];
    for (const object of hand) object.zone = { zone: 'battlefield' } as never;
    hand[0]!.tapped = true;
    dual.characteristics!.subtypes = ['Plains', 'Swamp'];
    if (options.signets) hand[4]!.characteristics!.subtypes = ['Swamp'], hand[3]!.tapped = true;
    talisman.characteristics = { ...talisman.characteristics!, kind: 'artifact', basic: false, subtypes: [] };
    read.state.observation.view.players[0]!.hand_count = 0;
  }
  if (mode === 'produce' || mode === 'board') read.state.observation.view.stack = [{handle:'synthetic-stack',spell:catalog.definitions[0].oracle_id,controller:0,cast_complete:false,targets:[]}];
  // The printed price, with a choice that costs no mana.
  if (options.bargained) {
    Object.assign(read.state.observation.view.stack[0]!, { base_cost: { generic: '2', colored: ['G'] }, declared: [{ label: 'Bargain', times: 1 }] });
    read.state.observation.decision_context!.then = 'Sacrifice an artifact';
  }
  const taps = mode === 'produce' && !options.doubled && !options.tappers ? [{ candidate: 2, pay: { via: 'convoke', symbol: 'generic' } }] : [];
  const plan = { kind: 'plan', anchor: options.declared ? { anchor: 'declaration' } : { anchor: 'stack', stack: 'synthetic-stack' }, taps, activations: [
    { source: hand[1]!.handle, option: 0, output: 0 },
    { source: hand[0]!.handle, option: 0, output: 0, color: 'C' }] };
  const advice: Record<string, object> = options.short ? {} : mode === 'produce' ? { [token]: plan } : mode === 'board' ? {
    [token]: { ...plan, activations: [5, 1, 2].map((i, index) => ({ source: hand[i]!.handle, option: 0, output: index || options.signets ? 0 : 1 })) },
  } : {};
  // Core's judgement of a staged plan as this host answers it: each mana pays
  // the part it was picked for, else the first it can; the rest of the plan fills in. Two picks for one symbol are no plan.
  type Part = 'generic' | { color: string };
  type Step = { source: string; option: number; output?: number | undefined; pays?: { part?: Part; source?: string } };
  type Reserve = { mana: { group: number }; amount: string; pays: { part: Part } }[];
  const judge = (shape: Extract<Decision['shape'], { shape: 'pay' }>, staged: Step[], activations: Step[], reserve?: Reserve) => {
    if (shape.step.step !== 'produce') throw Error('fixture');
    const { generic, colored } = shape.any_mana?.owed ?? shape.cost;
    const open: Part[] = [...colored.map(color => ({ color })), ...Array<Part>(Number(generic)).fill('generic')];
    for (const part of [...staged.map(p => p.pays?.part), ...(reserve ?? []).map(p => p.pays.part)]) {
      const at = part ? open.findIndex(p => JSON.stringify(p) === JSON.stringify(part)) : 0;
      if (at < 0) return undefined;
      if (part) open.splice(at, 1);
    }
    const sources = shape.step.sources.map(({ candidate, options }) => { const c = request.candidates[candidate]; return { source: c?.candidate === 'action' && c.action.action === 'activate_mana' ? c.action.object : '', options }; });
    const count = (steps: Step[], picks: Reserve, tapped: typeof taps) => {
      const rows: ({ color: string | null; amount: string; from: object } | null)[] = colored.map(() => null), units: typeof rows = [], left: typeof rows = [];
      const spend = (color: string | null, from: object, part?: Part) => {
        const slot = colored.findIndex((c, i) => !rows[i] && c === color), row = { color, amount: '1', from };
        if (part !== 'generic' && slot >= 0) rows[slot] = row; else (units.length < Number(generic) ? units : left).push(row);
      };
      // A source with a cost ({1}) makes nothing until a later mana, picked for no part, pays it: the newest first.
      const waiting: { step: Step; colors: string[] }[] = [], funded: object[] = [];
      const add = (color: string, source: string, part?: Part) => {
        const owed = part ? undefined : waiting.pop(), from = { from: 'step', source };
        if (!owed) return spend(color, from, part);
        funded.push({ source: owed.step.source, paid: [{ color, amount: '1', from }] });
        for (const made of owed.colors) add(made, owed.step.source, waiting.length ? undefined : owed.step.pays?.part);
      };
      const pool = shape.pool.map(({ color, amount }, group) => ({ color, amount: Number(amount), from: { from: 'pool', group } }));
      for (const { mana: { group }, pays } of picks) { const mana = pool[group]!; spend(mana.color, mana.from, pays.part); mana.amount -= 1; }
      for (const step of steps) {
        const { outputs, cost } = sources.find(s => s.source === step.source)!.options[step.option]!, colors = outputs[step.output ?? 0]!;
        if (Number(cost?.generic)) waiting.push({ step, colors }); else for (const color of colors) add(color, step.source, step.pays?.part);
      }
      for (const { candidate } of tapped) spend(null, { from: 'tap', candidate }, 'generic');
      left.push(...pool.flatMap(({ amount, ...mana }) => amount ? [{ ...mana, amount: String(amount) }] : []));
      const remaining = { generic: String(Number(generic) - units.length), colored: colored.filter((_, i) => !rows[i]) };
      return { ...waiting.length && { funding: { source: waiting.at(-1)!.step.source, cost: { generic: '1', colored: [] }, paid: [] } }, covered: !waiting.length && remaining.generic === '0' && !remaining.colored.length, colored: rows, generic: units, funded, left, idle: [], remaining };
    };
    const picks = reserve ?? [], paid = count(staged, picks, []), fill: Step[] = [];
    for (const { source, option, output } of activations) if (!staged.some(p => p.source === source) && !count([...staged, ...fill], picks, taps).covered) fill.push({ source, option, output });
    const owes: Part[] = [...paid.remaining.colored.map(color => ({ color })), ...paid.remaining.generic === '0' ? [] : ['generic' as const]];
    const pays = (color: string) => owes.filter(part => part === 'generic' || part.color === color);
    const free = sources.filter(s => !staged.some(p => p.source === s.source));
    return { paid, fill, taps, ...((fill.length || taps.length) && { projected: count([...staged, ...fill], picks, taps) }), fill_reserve: [],
      recommended: free.flatMap(({ source, options: [only, ...rest] }) => !rest.length && only?.outputs.length === 1 && !only.effects ? [{ source, option: 0, output: 0 }] : []),
      uses: [...free.flatMap(({ source, options }) => options.flatMap(({ outputs, effects }, option) => outputs.map((colors, output) => ({ mana: { from: 'step', source, option, output }, pays: pays(colors[0]!), funds: !!paid.funding,
        click: effects ? [] : pays(colors[0]!).filter(part => part !== 'generic' || options.length + outputs.length === 2) })))),
        ...paid.left.flatMap(m => m && 'from' in m.from && m.from.from === 'pool' ? [{ mana: m.from, pays: pays(m.color!), funds: false, click: pays(m.color!) }] : [])] };
  };
  const advised: unknown[] = [], consumed = new Set<string>();
  const forced = { step: 'spend' as const, units: [{ group: 0, amount: '1' }, { group: 1, amount: '2' }] };

  const commands: unknown[] = [], payments: unknown[] = [];
  // The seat's stops as this host holds them, and its answers for the seat.
  let stops: { full: boolean; own: string[]; yields?: { until: { kind: string } }[]; rules?: { key: unknown; whose: string }[] } | null = null;
  let answered = false;
  const passed: unknown[] = [];
  // Every set of stops the client sent, with the commands that came before it.
  const sentStops: { own: string[]; others: string[]; after: number }[] = [];
  // `late`: the first answer (a command, or a plan the host pays) waits for `release`; the next view is already published.
  let release = () => {}; const released = new Promise<void>(resolve => { release = resolve; });
  // The first answer commits the next view: Main 2's priority, or with
  // `announce` core asking for X, a decision of another kind; with `handover` another player acts;
  // with `leaves` the viewer has left the game.
  let wakeEvents: (() => void) | null = null;
  const notifyEvents = () => { const wake = wakeEvents; wakeEvents = null; wake?.(); };
  page.once('close', notifyEvents);
  let moved = false;
  const commit = async (command?: string) => {
    if (moved || read.state.status !== 'available') return;
    if (command) consumed.add(command);
    moved = true; read = structuredClone(read); read.next = String(BigInt(read.next) + BigInt(1));
    if (read.state.status === 'available' && options.leaves) { const { view } = read.state.observation; view.players.find(p => p.player === view.viewer)!.status = 'left'; }
    if (read.state.status === 'available') Object.assign(read.state.observation, { decision: options.handover || options.leaves ? null : { ...options.announce ? announce : request, token: 'synthetic-next' } }).view.turn.step = 'postcombat_main' as never;
    if (options.announce && read.state.status === 'available') read.state.observation.decision_context!.candidates = [];
    notifyEvents();
    await released;
  };
  // `asks`: the first source paid with asks for a creature, then core asks for the rest, its {G} now in reserve.
  let paying = request; const context = read.state.observation.decision_context!;
  // `priced`: the attack sent, core asks for its cost, and Redeclare asks for the attack again.
  const priced = options.priced && structuredClone(request), tax = { token: 'synthetic-tax', candidates: [], reason: { reason: 'mana', source: null }, shape: { shape: 'pay', anchor: { anchor: 'declaration' }, cost: { generic: '2', colored: [] }, pool: [], step: { step: 'produce', tap_payers: [], tapped: [], sources: [], equivalent: false } } };
  // `spends`: the payment is a mana ability's own, which no plan pays.
  if (options.spends) request.reason = { reason: 'mana', source: hand[0]!.handle } as never;
  const put = (decision: object, about: object) => { read = structuredClone(read); read.next = String(BigInt(read.next) + BigInt(1));
    if (read.state.status === 'available') Object.assign(read.state.observation, { decision: Object.assign(request, decision), decision_context: { ...context, ...about } }); notifyEvents(); };
  // Another trigger goes on top of the stack, and priority comes back; with `passing` the host passes it for the seat.
  let passing = false;
  const stacks = (handle: string) => {
    put({ token: `after-${handle}` }, {});
    if (read.state.status === 'available') { const { stack } = read.state.observation.view; stack.push({ ...structuredClone(stack[0]!), handle }); }
  };
  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route('**/v1/**', async route => {
    const incoming = route.request(), path = new URL(incoming.url()).pathname;
    if (path.endsWith('/manifest')) { await route.fulfill({ json: { ...identity, profile: opening.profile, decks: Array(mode === 'target' ? 5 : 4).fill(deck), starting_player: 0 } }); return; }
    if (path.endsWith('/presentation')) { await route.fulfill({ status: 404, json: {} }); return; }
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    // Real long-poll semantics: hold open until `read.next` advances instead of
    // returning empty immediately and making the client spin on 100ms timers.
    if (path.endsWith('/events')) {
      const after = new URL(incoming.url()).searchParams.get('after') ?? read.next;
      if (read.state.status === 'available' && BigInt(after) >= BigInt(read.next)) {
        await new Promise<void>(resolve => { wakeEvents = resolve; });
      }
      if (page.isClosed()) return;
      const fresh = read.state.status === 'available' && BigInt(after) < BigInt(read.next) ? read.state.observation : null;
      await route.fulfill({ json: { protocol_version: 2, entries: fresh ? [{ cursor: read.next, publication: { kind: 'view_replaced', observation: fresh } }] : [], next: fresh ? read.next : after, has_more: false } }).catch(() => {}); return;
    }
    if (path.endsWith('/autopilot')) {
      const { pay, stops: sent, answer } = incoming.postDataJSON();
      if (pay) payments.push(pay);
      if (pay && options.asks && payments.length === 1) paying = structuredClone(request), put({ token: 'synthetic-ask', reason: { reason: 'chosen_object_cost', action: 'tap' }, candidates: [{ candidate: 'object', object: hand[2]!.handle }], shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0] }] } },
        { candidates: [{ text: 'Card 3', verb: 'Tap' }], source: { ability: 0, kind: 'mana_ability', object: pay.plan[0].source, oracle_id: hand[1]!.oracle_id, text: '' } });
      // A paid plan the host runs to its end answers the payment.
      if (pay && options.late) await commit();
      stops = sent ?? stops;
      if (sent) sentStops.push({ own: sent.own, others: sent.others, after: commands.length });
      if (read.state.status !== 'available') throw Error('fixture');
      // This host's verdicts: a turn yield, an Always pass rule for the top trigger, or
      // an empty stack at a step without a stop pass; floating mana passes only when asked.
      const view = read.state.observation.view, top = view.stack.at(-1);
      const key = (e: typeof top) => e?.triggered?.oracle_id ? { origin: 'intrinsic', oracle: e.triggered.oracle_id, index: 0 } : null;
      const rule = stops?.rules?.find(r => JSON.stringify(r.key) === JSON.stringify(key(top)));
      const why = !stops || stops.full || request.reason.reason !== 'priority' || answered ? null
        : stops.yields?.some(y => y.until.kind === 'turn') ? { kind: 'yield', until: { kind: 'turn', turn: view.turn.number } }
        : rule ? { kind: 'rule', key: rule.key, whose: rule.whose }
        : passing || !top && !stops.own.includes(view.turn.step) ? { kind: 'step' } : null;
      if (why && answer === request.token) {
        answered = true;
        passed.push({ turn: view.turn.number, step: view.turn.step, own: true, object: top?.handle ?? null, ...(top ? { named: { oracle_id: top.triggered?.oracle_id ?? null } } : {}), why, times: 1 });
      }
      await route.fulfill({ json: { protocol_version: 2, paying: !!pay, status: { yields: stops?.yields ?? [], stack: view.stack.map((e) => ({ id: e.handle ?? e.spell ?? null, key: key(e) })), passed,
        ...(!answered && request.reason.reason === 'priority' && { open: { token: request.token, ...(options.floating && { floating: true }), verdict: why ? { verdict: 'pass', why } : { verdict: 'stop', why: { kind: 'stop' } } } }) } } }); return;
    }
    if (path.endsWith('/draft-check') && incoming.method() === 'POST') {
      if (options.unchecked) return;
      const { expected_revision: revision, token, draft } = incoming.postDataJSON();
      const admissible = mode !== 'attack' || JSON.stringify(draft.picks) !== '[[3],[]]';
      const reason = admissible ? {} : { reason: 'Card 1 must attack.' };
      await route.fulfill({ json: { protocol_version: 2, revision, token, admissible, gates_met: [], ...reason, forecast: options.drafted?.[JSON.stringify(draft.picks)] } }); return;
    }
    if (path.endsWith('/payment-advice') && incoming.method() === 'POST') {
      const asked = JSON.parse(incoming.postData()!); advised.push(asked);
      const planned = advice[asked.token] as typeof plan | undefined;
      await route.fulfill({ json: { protocol_version: 2, revision: asked.expected_revision, token: asked.token, advice: planned ?? { kind: 'none' },
        ...(request.shape.shape === 'pay' && request.shape.step.step === 'produce' && { staged: judge(request.shape, asked.staged ?? [], planned?.activations ?? [], asked.reserve) }) } }); return;
    }
    if (path.endsWith('/commands') && incoming.method() === 'POST') {
      const body = incoming.postData()!, command = JSON.parse(body);
      const saved = () => page.evaluate(async () => {
        const db = await new Promise<IDBDatabase>((resolve, reject) => { const open = indexedDB.open('multiverse-command-journal', 1); open.onsuccess = () => resolve(open.result); open.onerror = () => reject(Error('journal')); });
        try { return await new Promise<string[]>((resolve, reject) => { const get = db.transaction('commands').objectStore('commands').getAll(); get.onsuccess = () => resolve(get.result.map(record => record.exactBody)); get.onerror = () => reject(Error('journal')); }); }
        finally { db.close(); }
      });
      if (read.state.status !== 'available') throw Error('fixture');
      // A concession: the view moves (with `leaves` the seat is out) while the host still reports it pending.
      if (command.command.kind === 'concede' || command.command.kind === 'go_on') { commands.push(command.command); await commit(); await route.fulfill({ json: { status: 'accepted', command_id: command.command_id } }); return; }
      await expect.poll(saved).toContain(body); expect(command.expected_revision).toBe(read.next); expect(command.command.token).toBe(read.state.observation.decision?.token);
      commands.push(command.command.answer);
      // `spends`: paid, core next asks to spend the mana and has one way to.
      if (options.spends && commands.length === 1 && request.shape.shape === 'pay') { consumed.add(command.command_id); put({ token: 'synthetic-spend', reason: { reason: 'spend_mana', source: hand[0]!.handle }, candidates: [], shape: { ...request.shape, step: { step: 'spend', forced } } }, { candidates: [] }); }
      if (priced) { consumed.add(command.command_id); if (commands.length === 1) put(tax, { candidates: [], slots: [], empty: null, production: { activate: 'Activate', finish: 'Redeclare', exit: true } }); else put({ ...priced, token: 'synthetic-again' }, {}); }
      if (options.refuse) { await route.fulfill({ json: { status: 'rejected', reason: 'invalid_response', command_id: command.command_id } }); return; }
      if (request.token === 'synthetic-ask') { consumed.add(command.command_id); put({ ...paying, token: 'synthetic-rest', shape: { ...paying.shape, pool: mana({ G: '1' }) } }, {}); }
      const pay = command.command.answer.pay, shape = request.shape;
      if (pay?.step === 'tap' && shape.shape === 'pay' && shape.step.step === 'produce') {
        // Core reopens the symbols tapped for, and puts a tap that names none on the first it lists.
        const due = [...shape.cost.colored, ...Array<string>(Number(shape.cost.generic)).fill('generic'), ...shape.step.tapped.map(({ pay }) => pay && typeof pay.symbol === 'object' && 'color' in pay.symbol ? pay.symbol.color : 'generic')];
        const tapped = pay.picks.map((p: { candidate: number; pay?: object }) => ({ pay: { via: 'convoke', symbol: { color: 'G' } }, ...p }));
        for (const { pay: { symbol } } of tapped) due.splice(due.indexOf(symbol.color ?? symbol), 1);
        request.shape = { ...shape, cost: { generic: String(due.filter(c => c === 'generic').length), colored: due.filter(c => c !== 'generic') as never }, step: { ...shape.step, tapped } };
        consumed.add(command.command_id);
        read = structuredClone(read); read.next = String(BigInt(read.next) + BigInt(1));
        if (read.state.status === 'available') read.state.observation.decision = Object.assign(request, { token: `synthetic-tap-${commands.length}` });
        notifyEvents();
      }
      if (options.late && commands.length === 1) await commit(command.command_id);
      await route.fulfill({ json: { status: 'accepted', command_id: command.command_id } }); return;
    }
    if (/\/commands\/[a-f0-9]{32}$/.test(path)) { const id = path.split('/').at(-1)!; await route.fulfill({ json: { command_id: id, status: { status: consumed.has(id) ? 'consumed_by_rules' : 'pending' } } }); return; }
    await route.fulfill({ status: 404, json: {} });
  });
  // The seat stays in the page's memory: a reload joins again.
  const join = async () => {
    notifyEvents();
    await gotoJoin(page);
    await page.getByLabel('Single-seat bootstrap file').setInputFiles({ name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64) })) });
    // `held`: the command journal is held, so the seat is not yet connected.
    if (!options.held) await expect(page.getByRole('heading', { name: 'Connected, Seat 1', exact: true })).toBeVisible();
    await page.getByRole('link', { name: 'Open live table' }).click();
    await expect(page.getByRole('region', { name: 'Live table', exact: true })).toBeVisible();
  };
  await join();
  return { stacks, passes: () => { passing = true; }, commands, payments, advised, release, passed, sentStops, join, handle: hand[0]!.handle, names: hand.map(object => object.handle) };
}

freshTest('the opening hand after the setup row shows its mulligan count and no extra Choices button', async ({ page }) => {
  // The command journal opens only when released: the setup row shows before the opening hand's draft is ready.
  await page.addInitScript(() => {
    const open = IDBFactory.prototype.open, held: (() => void)[] = [];
    Object.assign(window, { releaseJournal: () => held.splice(0).forEach((go) => go()) });
    IDBFactory.prototype.open = function (name, ...rest) {
      const request = open.call(this, name, ...rest);
      let hold = name === 'multiverse-command-journal';
      request.addEventListener('success', (event) => { if (hold) { event.stopImmediatePropagation(); held.push(() => { hold = false; request.dispatchEvent(new Event('success')); }); } });
      return request;
    };
  });
  await host(page, 'opening', { held: true });
  await expect(page.getByRole('region', { name: 'Opening hands', exact: true })).toBeVisible();
  await page.evaluate(() => (window as unknown as { releaseJournal: () => void }).releaseJournal());
  const bar = page.getByRole('region', { name: 'Opening hand', exact: true });
  for (const width of [1024, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(bar.getByRole('img', { name: '1 mulligan' })).toBeVisible();
    await expect(bar.getByRole('button', { name: 'Choices' })).toHaveCount(0);
  }
});

// Down to the table's narrowest window, no control in the bar is cut off, off its edge or under another.
test('every decision bar shows every control whole and apart', async ({ page }) => {
  for (const mode of ['opening', 'discard', 'attack', 'block', 'number', 'type', 'search'] as const) {
    await page.unrouteAll({ behavior: 'ignoreErrors' });
    await host(page, mode);
    const bar = page.locator('[data-play-prompt] [data-play-keep], [data-play-opening-prompt] [data-play-keep]');
    if (mode === 'number') await expect(bar.getByRole('status')).toContainText(/Seat 2 → yes.*3/); // earlier answers, then the host's maximum
    for (const width of [1024, 1280]) {
      await page.setViewportSize({ width, height: 800 });
      await expect.poll(() => bar.evaluate((section) => {
        const box = (e: Element) => e.getBoundingClientRect(), outer = box(section);
        const parts = [...section.querySelectorAll('button')].filter((e) => box(e).width > 0);
        const name = (e: Element) => e.textContent!.trim().slice(0, 24);
        const cut = parts.filter((e) => e.scrollWidth > e.clientWidth + 1 || e.scrollHeight > e.clientHeight + 1).map((e) => `cut ${name(e)}`);
        const out = parts.filter((e) => box(e).left < outer.left - .5 || box(e).right > outer.right + .5).map((e) => `out ${name(e)}`);
        const over = parts.flatMap((a, i) => parts.slice(i + 1).filter((b) => !a.contains(b) && !b.contains(a)).filter((b) => {
          const p = box(a), q = box(b);
          return Math.min(p.right, q.right) - Math.max(p.left, q.left) > .5 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > .5;
        }).map((b) => `${name(a)} over ${name(b)}`));
        return [...cut, ...out, ...over];
      }), { message: `${mode} at ${width}` }).toEqual([]);
    }
  }
});

// CR 201.4: the host finds any card's name as it is typed; Space types a space and Enter names the card.
test('any card can be named', async ({ page }) => {
  const { commands } = await host(page, 'name');
  const found = (text: string) => text === 'tower' ? { names: [], total: 0, misfit: 'Command Tower is a land' } : { names: [{ name: 'Oblivion Stone', image_url: null }], total: 1 };
  await page.route('**/card-names', async (route) => { const { text } = route.request().postDataJSON() as { text: string };
    await route.fulfill({ json: { protocol_version: 2, found: found(text) } }); });
  const bar = page.getByRole('region', { name: 'Test', exact: true }), field = page.getByRole('searchbox', { name: 'Type a card name' });
  await expect(page.getByRole('button', { name: 'View table' })).toHaveCount(1);
  await expect(page.getByLabel('Name Seen Card')).toBeVisible();
  await expect(bar.getByRole('button', { name: /^Pay/ })).toBeDisabled();
  await field.fill('tower');
  await expect(page.getByText('Command Tower is a land')).toBeVisible();
  await field.fill('oblivion');
  await field.press('Space');
  await page.getByLabel('Name Oblivion Stone').click();
  expect(commands).toHaveLength(0);
  await page.keyboard.press('Enter');
  await expect.poll(() => JSON.stringify(commands)).toContain('"answer":"name","name":"Oblivion Stone"');
});

// Its label changes as the amount leaves none; the stepper stays under the pointer.
test('an amount that opens at none says so and waits for its button, until it was touched', async ({ page }) => {
  const { commands } = await host(page, 'number', { optional: true });
  const bar = page.getByRole('region', { name: 'Test', exact: true }), more = bar.getByRole('button', { name: /^More/ });
  await expect(bar.getByRole('button', { name: / none\b/ })).toBeEnabled();
  await settled(page);
  await page.keyboard.press('Space');
  const before = await more.boundingBox();
  await more.click();
  await expect(bar.getByRole('button', { name: / none\b/ })).toHaveCount(0);
  expect(commands).toHaveLength(0);
  expect((await more.boundingBox())!.x).toBeCloseTo(before!.x, 0);
  await expect(bar.getByRole('button', { name: /^Pay/ })).toHaveAttribute('aria-keyshortcuts', 'Space');
});

/** Waits for the table's entrance to finish: a retargeted transition (Firefox, as the entrance fit settles) cancels
 * its predecessor, so until none runs (the decision void's ambient loops and the rules' scroll-driven fades never end
 * and move nothing). */
const settled = (page: Page) => page.evaluate(async () => { const ending = () => document.getAnimations().filter(a => a.effect?.getTiming().iterations !== Infinity && a.timeline === document.timeline); while (ending().some(a => a.playState === 'running')) await Promise.allSettled(ending().map(a => a.finished)); });

test('a paid cost gives way to the next decision', async ({ page }) => {
  const proof = await host(page, 'produce', { late: true, announce: true });
  proof.release();
  // The strip's Pay hands the plan to the host; core's X announcement replaces the strip.
  await page.getByRole('button', { name: 'Pay', exact: true }).first().click();
  const x = page.getByRole('textbox', { name: 'Choose', exact: true }), set = page.getByRole('button', { name: 'Pay', exact: true });
  await expect(x).toHaveValue('1');
  // Cleared, the box sends nothing: it stays empty, and so held, once left too.
  await x.fill('');
  await x.blur();
  await expect(x).toHaveValue('');
  await expect(set).toBeDisabled();
  await x.fill('2');
  await expect(set).toBeEnabled();
});

test('a seat that leaves mid-payment drops the payment', async ({ page }) => {
  const proof = await host(page, 'produce', { late: true, leaves: true });
  proof.release();
  await page.getByRole('button', { name: 'Pay', exact: true }).first().click();
  await expect(page.getByRole('button', { name: 'Pay', exact: true })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^Library, / }).first()).toBeVisible();
});

test('the concede dialog closes once the seat is out, though the host has not yet reported the concession', async ({ page }) => {
  const proof = await host(page, 'priority', { leaves: true });
  proof.release();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await menuItem(page, 'Concede…').click();
  await page.getByRole('dialog', { name: 'Concede this game?' }).getByRole('button', { name: 'Concede', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Concede this game?' })).toHaveCount(0);
  expect(proof.commands).toEqual([{ kind: 'concede' }]);
});

test('live supplied discard submits its original context and journals exact bytes before sending', async ({ page }) => {
  const proof = await host(page, 'discard');
  // A 0..1 pick offers the empty answer and sends a card click without a separate confirm.
  const lit = page.getByRole('button', { name: /^Choosable: Discard\b/ });
  await expect(lit).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Discard none', exact: true })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Discard', exact: true })).toHaveCount(0);
  await lit.click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
});

test('live source-bound mana payment preserves exact quantities beyond Number precision', async ({ page }) => {
  const proof = await host(page, 'payment');
  await page.getByRole('button', { name: 'Pay', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pay',pay:{step:'spend',units:[{group:0,amount:'1'},{group:1,amount:'9007199254740993'}]}});
});

test('after Pay, a spend with one way to make it is answered without a second press', async ({ page }) => {
  const proof = await host(page, 'produce', { reserve: { G: '1', C: '2' }, spends: true });
  await page.getByRole('button', { name: 'Pay', exact: true }).click();
  await expect.poll(() => proof.commands.at(-1)).toMatchObject({ answer: 'pay', pay: { step: 'spend', units: [{ group: 0, amount: '1' }, { group: 1, amount: '2' }] } });
});

test('mana payment lights its offered sources, and auto-pay previews and starts the advised plan', async ({ page }) => {
  const proof = await host(page, 'produce');
  // The advice read is bound to this decision's token and revision.
  await expect.poll(() => proof.advised.length).toBe(1);
  expect(proof.advised[0]).toMatchObject({ protocol_version: 2, token: 'synthetic-current-decision' });
  // Planned sources and the proposed tap are suggested, not chosen.
  const lit = page.getByRole('button', { name: /^Choosable: .*auto-pay would use it for/ });
  await expect(lit).toHaveCount(3);
  await expect(page.getByRole('group', { name: /^2 generic, green, covered by advice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
  await page.getByRole("region", { name: "Live table", exact: true }).focus();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ token: 'synthetic-current-decision', taps: [{ candidate: 2, pay: { via: 'convoke', symbol: 'generic' } }], plan: [1,0].map(i => ({ source: proof.names[i], option: 0, output: 0 })) }]);
  expect(proof.commands).toEqual([]);
});
test('a stack with a tapped card leaves the board nothing to scroll', async ({ page }) => {
  await host(page, 'board');
  await expect(page.getByRole('button', { name: /, tapped$/ })).toBeVisible();
  const room = () => page.getByRole('region', { name: 'Live table', exact: true }).evaluate((table) => [...table.querySelectorAll('*')]
    .filter((e) => /auto|scroll/.test(getComputedStyle(e).overflowY)).map((e) => e.scrollHeight - e.clientHeight).filter((n) => n > 0));
  await expect.poll(room).toEqual([]);
});
test('mana of any color pays all but {C}: the payment keeps the printed symbols and says so', async ({ page }) => {
  await host(page, 'produce', { anyColor: true });
  await expect(page.getByRole('group', { name: /^1 generic, white, colorless, Any color can pay all but colorless/ })).toBeVisible();
});
test('an attack cost waits for Pay on Space, though equivalent, which pays core\'s plan for the declaration', async ({ page }) => {
  const proof = await host(page, 'produce', { declared: true, equivalent: true });
  await expect(page.getByTitle('Pay', { exact: true })).toBeEnabled();
  expect(proof.payments).toEqual([]);
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ token: 'synthetic-current-decision', plan: [1,0].map(i => ({ source: proof.names[i], option: 0, output: 0 })) }]);
});
test('when core counts less mana than its own plan makes, the player can continue by hand', async ({ page }) => {
  await host(page, 'produce', { doubled: true });
  const pay = page.getByRole('button', { name: 'Pay', exact: true });
  await page.getByRole('button', { name: /^Choosable: Activate/ }).first().click();
  await expect(page.getByRole('button', { name: 'Continue', exact: true })).toBeEnabled();
  // Continue stands in Pay's place: no keyword of the spell (convoke) has a button of its own.
  await expect(pay).toHaveCount(0);
});
test('Pay names the creatures it taps, all but those with mana of their own, and Auto keeps them when its mana is taken back', async ({ page }) => {
  const proof = await host(page, 'produce', { creatures: true });
  const pay = page.getByRole('button', { name: 'Pay · taps 2 creatures' });
  await expect(pay).toBeEnabled();
  await page.getByRole('button', { name: 'Auto', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  await expect(pay).toBeEnabled();
  expect(proof.payments).toEqual([]);
  // A source taken back leaves the creature Auto taps.
  await page.locator(`[data-play-id="${proof.names[1]}"]`).click();
  await expect.poll(() => proof.commands).toMatchObject([{ answer: 'pay', pay: { step: 'tap', picks: [{ candidate: 2 }] } }]);
});
test('an attack cost paid with a land and reserve mana sends both with Space', async ({ page }) => {
  const proof = await host(page, 'produce', { declared: true, doubled: true, reserve: { R: '1' } });
  await page.getByRole('button', { name: 'Red mana, 1 in reserve, pays generic' }).click();
  await page.locator(`[data-play-id="${proof.names[1]}"]`).click();
  await expect(page.getByRole('status').filter({ hasText: '1 generic left to pay' })).toBeAttached();
  await page.getByRole('button', { name: 'Auto', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pay', exact: true })).toBeEnabled();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [1, 0].map(i => ({ source: proof.names[i] })), reserve: [{ mana: { from: 'pool', group: 0 }, amount: '1', pays: { use: 'part', part: 'generic' } }] }]);
  expect(proof.commands).toEqual([]);
});
const convoke = (...taps: [number, 'generic' | { color: string }][]) => ({ answer: 'pay', pay: { step: 'tap', picks: taps.map(([candidate, symbol]) => ({ candidate, pay: { via: 'convoke', symbol } })) } });
test('a creature tapped for the cost pays a symbol the mana picks leave and keeps it, and with none left does nothing', async ({ page }) => {
  const options = { tappers: 'G' as const, refuse: true }, proof = await host(page, 'produce', options);
  const card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ }), owes = page.getByRole('status').filter({ hasText: '1 generic left to pay' });
  const tap = (...candidates: number[]) => convoke(...candidates.map((c): [number, 'generic'] => [c, 'generic']));
  let answer = () => {}, held = Promise.resolve();
  const hold = () => { held = new Promise<void>(resolve => { answer = resolve; }); };
  await page.route('**/payment-advice', async route => { await held; await route.fallback(); });
  // A tap waits for core to count the source clicked just before it, and Undo takes back only the tap.
  hold();
  await card(1).click();
  await card(2).click();
  await page.keyboard.press('Control+z');
  answer();
  await expect(card(1)).toHaveAccessibleName(/Undo .*adds green/);
  expect(proof.commands).toEqual([]);
  // Core refuses a tap: Undo then takes back the pick before it, and a tap right after waits to hear green is owed again.
  await card(2).click();
  await expect.poll(() => proof.commands).toEqual([tap(2)]);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  hold();
  await page.keyboard.press('Control+z');
  await card(2).click();
  answer();
  await expect.poll(() => proof.commands).toEqual([tap(2), convoke([2, { color: 'G' }])]);
  proof.commands.length = 0;
  options.refuse = false;
  await card(1).click();
  await card(2).click();
  await expect.poll(() => proof.commands).toEqual([tap(2)]);
  await expect(owes).toBeAttached();
  await card(0).click();
  await expect(paid).toBeAttached();
  await expect(card(3)).not.toHaveAccessibleName(/Choosable/);
  await page.keyboard.press('Control+z');
  await expect(owes).toBeAttached();
  await card(3).click();
  await expect.poll(() => proof.commands).toEqual([tap(2), tap(2, 3)]);
  await expect(paid).toBeAttached();
  // Undo takes back the last pick, here a tap, and the other stays where it was.
  await page.keyboard.press('Control+z');
  await expect.poll(() => proof.commands).toEqual([tap(2), tap(2, 3), tap(2)]);
  await expect(owes).toBeAttached();
  await card(0).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ source: proof.names[1], pays: { use: 'part', part: { color: 'G' } } }, { source: proof.names[0], pays: { use: 'part', part: 'generic' } }], reserve: [] }]);
});
test('a creature already tapped moves to another symbol it can pay for one that can only pay its own', async ({ page }) => {
  const proof = await host(page, 'produce', { tappers: 'GW' }), card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`);
  await card(0).click();
  await card(2).click();
  await expect.poll(() => proof.commands).toEqual([convoke([2, { color: 'G' }])]);
  await card(3).click();
  await expect.poll(() => proof.commands.slice(1)).toEqual([convoke([2, { color: 'W' }], [3, { color: 'G' }])]);
  await expect(page.getByRole('status').filter({ hasText: /^Paid$/ })).toBeAttached();
});
test('a source that asks for a creature mid-payment gives its mana to the symbol picked for it, and the other picks stay', async ({ page }) => {
  const proof = await host(page, 'produce', { asks: true, tappers: 'G' }), card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ });
  await card(1).click();
  await card(3).click();
  await expect(card(3)).toHaveAccessibleName(/Undo .*pays generic/);
  await card(0).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await page.getByRole('button', { name: /^Choosable: Tap, / }).click();
  // Core still offers the source that asked: it is not used twice.
  await expect(paid).toBeAttached();
  // The question stopped nothing that went wrong: neither with the cost covered nor with a pick taken back is it "paused".
  await expect(page.getByText('Payment paused')).toBeHidden();
  await card(3).click();
  await expect(page.getByText('Payment paused')).toBeHidden();
  await card(3).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments.slice(1)).toMatchObject([{ plan: [{ source: proof.names[0], pays: { use: 'part', part: 'generic' } }], reserve: [{ mana: { from: 'pool', group: 0 }, amount: '1', pays: { use: 'part', part: { color: 'G' } } }] }]);
});
test('an attack cost core proves unpayable says so', async ({ page }) => {
  await host(page, 'produce', { declared: true, short: true });
  await expect(page.getByRole('status').filter({ hasText: 'Insufficient mana' })).toBeVisible();
});
test('a payment core has no plan for says to tap mana by hand, until the first pick', async ({ page }) => {
  await host(page, 'produce', { short: 'unplanned' });
  const note = page.getByRole('status').filter({ hasText: 'Tap your mana yourself' });
  await expect(note).toBeVisible();
  await page.getByRole('button', { name: /^Choosable: Activate/ }).first().click();
  await expect(note).toBeHidden();
});
test('equivalent payments start once without asking for a plan', async ({ page }) => {
  const proof = await host(page, 'produce', { equivalent: true });
  await expect.poll(() => proof.payments.length).toBe(1);
  expect(proof.advised).toEqual([]);
});
test('paying from stacked lands, a dual and a Talisman counts off the stack and supports Undo', async ({ page }) => {
  const proof = await host(page, 'board');
  const plains = page.getByRole('button', { name: /^Choosable: Activate mana ability, 4 × / });
  await expect(plains).toBeVisible();
  await plains.click();
  // The tapped Plains stays in its stack, counted off.
  await expect(page.getByRole('button', { name: /4 × .*, 3 of 4 untapped/ })).toBeVisible();
  const talisman = page.locator('[data-play-id="' + proof.names[6] + '"]');
  await talisman.click();
  await expect(page.getByRole('button', { name: 'black 1 damage' })).toBeVisible();
  await page.keyboard.press('Escape');
  await talisman.click();
  await page.keyboard.press('b');
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeDisabled();
  await page.getByRole('button', { name: /4 × .*, 3 of 4 untapped/ }).click();
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeEnabled();
  await page.keyboard.press('Control+z');
  expect(proof.commands).toEqual([]);
  expect(proof.payments).toEqual([]);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeHidden();
  // With the last pick taken back, the plan the payment opened with is Pay's again.
  await page.keyboard.press('Escape');
  await expect(page.getByTitle('Pay', { exact: true })).toHaveAttribute('aria-keyshortcuts', 'Space');
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Cancel cast', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'cancel' }]);
});
test('a filter land staged by hand asks its hybrid half after its output and stages both', async ({ page }) => {
  const proof = await host(page, 'board');
  await page.locator('[data-play-id="' + proof.names[5] + '"]').click();
  await page.getByRole('group', { name: 'Pays white or black' }).getByRole('button', { name: 'W', exact: true }).click();
  await expect.poll(() => proof.advised.at(-1)).toMatchObject({ staged: [{ source: proof.names[5], option: 0, output: 1, hybrid: ['W'], pays: { use: 'part', part: { color: 'B' } } }] });
});
test('by hand, each click pays the symbol chosen or next, reserve mana only when clicked, and Auto fills the rest', async ({ page }) => {
  const proof = await host(page, 'board', { reserve: { B: '1', R: '1' } });
  const black = page.getByRole('button', { name: 'Pay black next' }), generic = (n: number) => page.getByRole('button', { name: `Pay ${n} generic next` });
  await expect(black).toHaveAttribute('aria-current', 'step');
  await black.press('Enter');
  await expect(page.getByRole('button', { name: /^Can't pay black, 4 × / })).toBeDisabled();
  await expect(page.getByRole('button', { name: /^Red mana, 1 in reserve/ })).toBeDisabled();
  await page.getByRole('button', { name: 'Black mana, 1 in reserve, pays black' }).press('Space');
  // Only what is owed stays, and the mana used is off the count.
  await expect(black).toHaveCount(0);
  await expect(generic(2)).toHaveAttribute('aria-current', 'step');
  await expect(page.getByRole('button', { name: 'Black mana, 0 in reserve' })).toBeDisabled();
  await expect(page.getByRole('group', { name: /mana pool$/ }).getByRole('img', { name: '0 Black mana' })).toBeAttached();
  await expect(page.getByRole('status').filter({ hasText: '2 generic left to pay' })).toBeAttached();
  await page.getByRole('button', { name: /^Choosable: Activate mana ability, 4 × / }).click();
  await expect(generic(1)).toBeVisible();
  expect(proof.payments).toEqual([]);
  await page.getByRole('button', { name: 'Auto', exact: true }).click();
  await expect(page.getByText('Paid', { exact: true }).first()).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect(generic(1)).toBeVisible();
  await page.getByRole('button', { name: 'Red mana, 1 in reserve, pays generic' }).click();
  // A mouse click on the reserve leaves Space to Pay.
  await expect(page.getByRole('status').filter({ hasText: /^Paid$/ })).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ pays: { use: 'part', part: 'generic' } }], taps: [], reserve: [
    { mana: { from: 'pool', group: 0 }, amount: '1', pays: { use: 'part', part: { color: 'B' } } }, { mana: { from: 'pool', group: 1 }, amount: '1', pays: { use: 'part', part: 'generic' } }] }]);
});
test('a source with a mana cost is not used before it is paid for, and mana already used can move to it', async ({ page }) => {
  const proof = await host(page, 'board', { signets: true }), card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ });
  const asks = page.getByRole('status').filter({ hasText: /1 generic left to pay for / }), plains = page.getByRole('button', { name: /^Choosable: .*2 × / });
  await plains.click();
  await plains.click();
  await card(5).click();
  await expect(asks).toBeAttached();
  await expect(card(5)).not.toHaveAccessibleName(/adds/);
  await page.keyboard.press('Space');
  expect(proof.payments).toEqual([]);
  await page.getByRole('button', { name: /^Choosable: Move / }).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect(asks).toBeAttached();
  await page.getByRole('button', { name: /^Choosable: Move / }).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ pays: { use: 'part', part: 'generic' } }, { source: proof.names[5] }, { option: 0 }] }]);
});
test('a source with a cost used for another asks first, and taking it back leaves the other still asking', async ({ page }) => {
  const proof = await host(page, 'board', { signets: true }), card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ });
  await card(5).click();
  await card(4).click();
  await expect(card(4)).toHaveAccessibleName(/Undo/);
  await card(4).click();
  await expect(card(4)).not.toHaveAccessibleName(/Undo/);
  await expect(page.getByRole('status').filter({ hasText: /1 generic left to pay for / })).toBeAttached();
  await card(4).click();
  await page.getByRole('button', { name: /^Choosable: .*2 × / }).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ source: proof.names[5] }, { source: proof.names[4] }, { option: 0 }] }]);
});
test('an unchanged price shows once, with what the cost takes after the mana', async ({ page }) => {
  await host(page, 'produce', { bargained: true });
  await expect(page.getByText('then sacrifice an artifact')).toBeVisible();
  await expect(page.getByRole('group', { name: /^2 generic, green, then sacrifice an artifact/ })).toBeVisible();
});
test('passing asks about usable floating mana: Escape keeps priority, Space passes', async ({ page }) => {
  const proof = await host(page, 'priority', { floating: true });
  const dialog = page.getByRole('dialog');
  await page.getByRole('button', { name: 'Pass', exact: true }).click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Pass', exact: true }).click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});
// A table menu's item: a menuitem, or a plain button where the browser has native focusgroup.
const menuItem = (page: Page, name: string | RegExp) => page.getByRole('menuitem', { name, exact: true }).or(page.getByRole('button', { name, exact: true }));
const ownSteps = (page: Page) => page.getByRole('group', { name: 'Steps of your turn: dots are your stops' });

test('at priority a graveyard cast puts up no bar, payable or not, and is cast from its pile', async ({ page }) => {
  const proof = await host(page, 'priority', { yard: true });
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toBeVisible();
  await expect(page.getByText('Act or pass priority')).toHaveCount(0);
  const pass = page.getByRole('button', { name: 'Pass', exact: true });
  await expect(pass).toHaveAttribute('aria-keyshortcuts', 'Space');
  // A card's choices put the bar up, and Space leaves that step alone.
  await page.locator('[data-play-hand] [data-play-card][data-candidate]').click();
  const choice = page.getByRole('button', { name: 'play_land', exact: true });
  await expect(choice).toBeVisible();
  await expect(pass).not.toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.locator('[data-play-table]').focus();
  await page.keyboard.press('Space');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(choice).toHaveCount(0);
  const pile = page.getByRole('button', { name: /^Graveyard, 2 cards.*1 to choose\. Open$/ });
  await pile.press('Enter');
  // The open pile's Close holds Space, so Pass shows no key.
  await expect(pass).not.toHaveAttribute('aria-keyshortcuts', 'Space');
  // The pile's top is the card short on mana.
  await page.getByLabel('Graveyard', { exact: true }).locator('[data-play-card][data-candidate]').press('Enter');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('a card a rule stops says why and takes no click', async ({ page }) => {
  const proof = await host(page, 'priority', { stopped: true });
  const card = page.getByRole('button', { name: /^Can't cast: Only one spell each turn\./ });
  await expect(card).toHaveAttribute('aria-disabled', 'true');
  // Nor does its pile count a card there.
  await expect(page.getByRole('button', { name: /^Graveyard, 1 card/ })).not.toHaveAccessibleName(/to choose/);
  await card.click({ force: true });
  await page.waitForTimeout(200);
  await expect(page.getByRole('button', { name: 'Back', exact: true })).toHaveCount(0);
  expect(proof.commands).toEqual([]);
});

test('an attack that costs says so on the attacker and in all, and Redeclare comes back to its picks', async ({ page }) => {
  const proof = await host(page, 'attack', { priced: true });
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await page.getByRole('button', { name: /^Attack with .*: Seat 2$/ }).click();
  const price = page.getByTitle(/^Costs .* to attack Seat 2$/), attack = page.getByRole('button', { name: 'Attack', exact: true });
  await expect(price).toBeVisible();
  await expect(page.getByRole('img', { name: '1 attacker · 2 generic' })).toBeVisible();
  expect(proof.commands).toEqual([]);
  await attack.click();
  await page.getByRole('button', { name: 'Redeclare', exact: true }).click();
  await expect(price).toBeVisible();
  await attack.click();
  await expect.poll(() => proof.commands.length).toBe(3);
  expect(proof.commands[2]).toEqual(proof.commands[0]);
});

test('a yield answers only the offered priority pass, and cancelling it is one click', async ({ page }) => {
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: /^Main 1: stops on your turn\./ });
  await expect(main).toHaveAttribute('aria-current', 'step');
  // Standard stops in Main 1: nothing is sent until the player acts.
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByRole('button', { name: 'Pass until', exact: true }).click();
  // The clicked button lets its focus go; the menu's key still chooses.
  await expect(page.getByRole('button', { name: 'Pass until', exact: true })).not.toBeFocused();
  await page.keyboard.press('t');
  await expect.poll(() => proof.passed.length).toBe(1);
  expect(proof.commands).toEqual([]);
  await expect(page.getByText('Passing until end of turn', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Cancel: Passing until end of turn', exact: true }).click();
  await expect(page.getByText('Passing until end of turn', { exact: true })).toHaveCount(0);
});
test('a played land shows on the battlefield before core answers', async ({ page }) => {
  const proof = await host(page, 'land');
  await page.getByRole('group', { name: /^Hand, / }).locator(`[data-play-id="${proof.handle}"]`).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  // The host never consumes, so only the optimistic overlay can move it.
  await expect(page.getByRole('group', { name: 'Lands', exact: true }).locator(`[data-play-id="${proof.handle}"]`)).toBeVisible();
  await expect(page.getByRole('group', { name: /^Hand, / }).locator(`[data-play-id="${proof.handle}"]`)).toHaveCount(0);
});

test('in a full hand the card under the pointer is the one whose strip it is on', async ({ page }) => {
  await host(page, 'priority', { full: true });
  const cards = page.getByRole('group', { name: /^Hand, 30 cards/ }).locator('[data-play-card]');
  await settled(page);
  for (const i of [3, 4, 5]) {
    const id = await cards.nth(i).getAttribute('data-play-id'), box = (await cards.nth(i).boundingBox())!, at = [box.x + 4, box.y + box.height / 2] as const;
    await page.mouse.move(...at);
    expect(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest('[data-play-card]')?.getAttribute('data-play-id'), at)).toBe(id);
  }
});
test('A hand card drags by pointer: Esc cancels, a drop reorders the hand, the land drops onto the field before the host answers', async ({ page }) => {
  const proof = await host(page, 'land');
  const hand = page.getByRole('group', { name: /^Hand, / });
  const order = () => hand.locator('[data-play-slot]').evaluateAll((all) => all.map((e) => e.getAttribute('data-play-first')!));
  const drag = async (id: string, to: Locator, end: () => Promise<void>) => {
    const [from, at] = [(await hand.locator(`[data-play-id="${id}"][data-drag]`).boundingBox())!, (await to.boundingBox())!];
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(at.x + at.width - 4, at.y + at.height / 2, { steps: 10 });
    await end();
  };
  // Boxes are read once the hand has stopped moving in.
  await expect(hand.locator(`[data-play-id="${proof.handle}"][data-drag]`)).toBeVisible();
  await settled(page);
  const before = await order(), [moved] = before.filter((id) => id !== proof.handle);
  // Held over its own place or off the hand, a drag gap appears and disappears cleanly.
  const held = (await hand.locator(`[data-play-id="${moved}"]`).boundingBox())!;
  await page.mouse.move(held.x + held.width / 2, held.y + held.height / 2);
  await page.mouse.down();
  for (const [up, gap] of [[12, 1], [300, 0], [12, 1]] as const) {
    await page.mouse.move(held.x + held.width / 2, held.y + held.height / 2 - up);
    await expect(hand.locator('[data-play-gap]')).toHaveCount(gap);
  }
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await settled(page);
  await drag(moved!, hand.locator(`[data-play-id="${before.at(-1)}"]`), () => page.mouse.up());
  await expect.poll(order).toEqual([...before.filter((id) => id !== moved), moved]);
  // A reload keeps the order.
  await page.reload();
  await proof.join();
  await expect.poll(order).toEqual([...before.filter((id) => id !== moved), moved]);
  await settled(page);
  // Esc cancels: the release is no click that plays it.
  const field = page.locator('[data-play-field]').last();
  await drag(proof.handle, field, async () => { await page.keyboard.press('Escape'); await page.mouse.up(); });
  await settled(page);
  expect(proof.commands).toHaveLength(0);
  await drag(proof.handle, field, () => page.mouse.up());
  // Switch the board under the pending land without sending another command.
  await page.keyboard.press('v');
  await expect(page.getByRole('button', { name: 'Switch to focused view (V)' })).toBeVisible();
  await expect.poll(() => proof.commands.length).toBe(1);
  await expect(page.getByRole('group', { name: 'Lands', exact: true }).locator(`[data-play-id="${proof.handle}"]`)).toBeVisible();
});

test('Space as the first input after opening the table passes priority, once', async ({ page }) => {
  const proof = await host(page, 'priority');
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
});
test('Escape from a clicked menu leaves Space to Pass; from a menu opened by key it returns to its button', async ({ page }) => {
  const proof = await host(page, 'priority'), menu = page.getByRole('menu');
  const buttons = [page.getByRole('button', { name: 'Settings', exact: true }), page.getByRole('button', { name: /^Seat 2: actions/ })];
  for (const pointer of [false, true]) for (const button of buttons) {
    if (pointer) await button.click();
    else { await button.focus(); for (const key of ['Shift+Tab', 'Tab', 'Enter']) await page.keyboard.press(key); }
    // Pointing at an item puts focus in the menu.
    if (pointer) await menu.locator('button:enabled').first().hover(); else await expect(menu).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(menu).toHaveCount(0);
    if (pointer) await expect(button).not.toBeFocused(); else await expect(button).toBeFocused();
  }
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
});
test('Space on the next priority while the last pass is unanswered is sent when the answer comes', async ({ page }) => {
  const proof = await host(page, 'priority', { late: true });
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.press('Space');
  await expect(ownSteps(page).getByRole('button', { name: /^Main 2:/ })).toHaveAttribute('aria-current', 'step');
  await page.keyboard.press('Space');
  proof.release();
  // The host checks the second command answers the new token.
  await expect.poll(() => proof.commands.length).toBe(2);
});

test('editing both sides keeps the picker open and holds removals until the pause or next command', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: /^Main 1:/ });
  await expect.poll(() => proof.sentStops.length).toBe(1);
  await main.click();
  const picker = page.getByRole('menu', { name: 'Main 1' });
  const others = picker.getByRole('menuitemcheckbox', { name: 'Other players’ turns' });
  await others.click();
  await picker.getByRole('menuitemcheckbox', { name: 'Your turns' }).click();
  await expect(main).toHaveAccessibleName(/stops on others' turns/);
  await expect.poll(() => proof.sentStops.at(-1)!.own).not.toContain('precombat_main');
  expect(proof.sentStops.at(-1)!.others).toContain('precombat_main');
  // Until then the host kept the stop held, and had the added one from the first press.
  for (const sent of proof.sentStops.slice(0, -1)) expect(sent.own).toContain('precombat_main');
  expect(proof.sentStops[1]).toMatchObject({ own: expect.arrayContaining(['precombat_main']), others: expect.arrayContaining(['precombat_main']) });
  // The standalone table has no product account: stops are per account, so this page keeps them in memory only.
  expect(await page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith('multiverse.game.')))).toEqual([]);
  await page.waitForTimeout(300);
  expect(proof.passed.length + proof.commands.length, 'stops govern later steps only').toBe(0);
  // The remaining stop is removed before Pass.
  await others.click();
  await page.keyboard.press('Escape');
  await expect(main).not.toBeFocused();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.sentStops.at(-1)!.others).not.toContain('precombat_main');
  expect(proof.sentStops.at(-1)!.after).toBe(0);
});
test('at a limit an added stop goes to the host at once, and one taken away before Go on', async ({ page }) => {
  const proof = await host(page, 'priority', { stop: { limit: 'tokens', number: 512, go_on: { to: 1024, next: 1024, player: 0 } } });
  await ownSteps(page).getByRole('button', { name: /^Main 1: stops on your turn\./ }).click();
  const grid = page.getByRole('menu', { name: 'All stops' });
  await grid.getByRole('menuitemcheckbox', { name: "Others' turns: Main 1" }).click();
  await grid.getByRole('menuitemcheckbox', { name: 'Your turn: Main 1' }).click();
  await page.keyboard.press('Escape');
  await expect.poll(() => proof.sentStops.at(-1)?.others).toContain('precombat_main');
  await page.getByRole('button', { name: 'Go on', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ kind: 'go_on', to: 1024 }]);
  expect(proof.sentStops.at(-1)).toMatchObject({ own: expect.not.arrayContaining(['precombat_main']), after: 0 });
});
test('Combat exposes individual stops before combat and keeps both sides in sync with the full picker', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page, 'priority');
  await ownSteps(page).getByRole('button', { name: /^Draw:/ }).click();
  await ownSteps(page).getByRole('button', { name: /^Combat:/ }).press('Enter');
  const combat = page.getByRole('menu', { name: 'Combat stops' });
  await combat.getByRole('menuitemcheckbox', { name: 'Your turn: Beginning of combat' }).click();
  await combat.getByRole('menuitemcheckbox', { name: "Others' turns: Beginning of combat" }).click();
  await combat.getByRole('menuitem', { name: 'All stops' }).click();
  const grid = page.getByRole('menu', { name: 'All stops' });
  await expect(grid.getByRole('menuitemcheckbox', { name: /Beginning of combat/, checked: true })).toHaveCount(2);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(grid).toHaveCount(0);
});

test('Settings edits every stop in one dialog: presets, cells and stop rules', async ({ page }) => {
  await host(page, 'priority');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await menuItem(page, /^Edit all stops/).click();
  const dialog = page.getByRole('dialog', { name: 'Stops' });
  const presets = dialog.getByRole('radiogroup', { name: 'Preset' });
  await expect(presets.getByRole('radio', { name: 'Standard' })).toHaveAttribute('aria-checked', 'true');
  const others = dialog.getByRole('button', { name: "Others' turns: End step", exact: true });
  await expect(others).toHaveAttribute('aria-pressed', 'true');
  await presets.getByRole('radio', { name: 'Minimal' }).click();
  await expect(others).toHaveAttribute('aria-pressed', 'false');
  await presets.getByRole('radio', { name: 'Full control' }).click();
  await expect(dialog.getByRole('radiogroup', { name: 'Something goes on the stack' }).getByRole('radio', { name: 'Always' })).toHaveAttribute('aria-checked', 'true');
  await dialog.getByRole('button', { name: 'Your turn: Upkeep', exact: true }).click();
  await expect(dialog.getByText('Custom', { exact: true })).toBeVisible();
  await dialog.getByRole('button', { name: 'Done', exact: true }).click();
  await expect(dialog).toHaveCount(0);
});

test('the object the player may answer opens by itself, stays shut once closed, and gives way to a new one and to a pass', async ({ page }) => {
  const proof = await host(page, 'trigger'), open = page.locator('[data-play-answer]');
  await expect(open).toBeVisible();
  await expect(open.locator(':focus')).toHaveCount(0);
  await open.getByRole('button', { name: /^Close/ }).click();
  await expect(open).toHaveCount(0);
  proof.stacks('synthetic-second');
  await expect(open.getByRole('button', { name: '1 more under it' })).toBeVisible();
  await page.keyboard.press('Space');
  await expect(open).toHaveCount(0);
  await expect.poll(() => proof.commands.length).toBe(1);
  // An object the host passes for the player never opens.
  proof.passes();
  const seen = page.evaluate(() => new Promise((done) => { new MutationObserver(() => { if (document.querySelector('[data-play-answer]')) done(true); }).observe(document.body, { childList: true, subtree: true }); setTimeout(() => done(false), 1200); }));
  proof.stacks('synthetic-third');
  expect(await seen).toBe(false);
});

test('pointing at a stack row previews its card, though the row is wider than the preview', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page, 'aim');
  await page.getByRole('button', { name: 'View table', exact: true }).click();
  await page.getByRole('button', { name: /^Stack, 2 objects/ }).click();
  await page.locator('[data-stack-rows] [data-play-card]').first().hover();
  await expect(page.locator('[data-play-popup][aria-hidden="true"]')).toBeVisible();
});

test('another seat\'s trigger stops; Always pass from its menu passes it now and lists it', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  const proof = await host(page, 'trigger');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toHaveAccessibleDescription('Unidentified card trigger');
  await page.getByRole('button', { name: /^Stack, 1 object/ }).click();
  await page.locator('[data-play-id="synthetic-trigger"]').click({ button: 'right' });
  await expect(page.getByText('Always pass this trigger', { exact: true })).toBeVisible();
  await menuItem(page, 'Always pass').click();
  await expect.poll(() => proof.passed.length).toBe(1);
  expect(proof.commands).toEqual([]);
  const feedback = page.getByText(/Let .* resolve/);
  await expect(feedback).toBeVisible();
  await proof.join();
  const history = page.getByRole('button', { name: /^Passed for you/ });
  await expect(history).toBeVisible();
  expect(await feedback.count()).toBe(0);
  await history.click();
  await expect(page.getByText(/^Always pass, anyone's$/)).toBeVisible();
});
test('attackers pair by clicking a creature, then the player it attacks', async ({ page }) => {
  const proof = await host(page, 'attack');
  const attackers = page.getByRole('button', { name: /^Choosable: Attack\b/ });
  await expect(attackers).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'No attacks', exact: true })).toBeEnabled();
  // Two choices: the first click arms the creature, a seat click pairs it.
  await attackers.first().click();
  await page.keyboard.press('v');
  await page.getByRole('button', { name: /Choose opponent for left mat/ }).click();
  await page.getByRole('menuitemradio', { name: /Seat 3/ }).click();
  await page.getByRole('button', { name: /^Attack with .*: Seat 3$/ }).click();
  await page.getByRole('button', { name: 'Switch to focused view (V)' }).click();
  await page.keyboard.press('v');
  await expect(page.getByRole('button', { name: /Choose opponent for left mat, currently Seat 3/ })).toBeVisible();
  expect(proof.commands).toEqual([]);
  await page.keyboard.press('v');
  // A draft core finds short stays editable: its reason is the prompt, not an
  // error, Attack waits, and both go with the next pick.
  const reason = page.getByText('Card 1 must attack.', { exact: true });
  await expect(page.getByTitle('Card 1 must attack', { exact: true })).toBeVisible();
  await expect(reason).toBeVisible();
  await expect(page.getByRole('button', { name: 'Attack', exact: true })).toBeDisabled();
  await expect(page.getByRole('alert')).toHaveCount(0);
  // The second creature pairs at once even if the shared read slots are busy.
  await page.route('**/draft-check', route => route.fulfill({ status: 429 }), { times: 1 });
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await expect(page.getByRole('button', { name: /^Chosen: Attack\b/ })).toHaveCount(2);
  await expect(page.getByText('2 attackers', { exact: true })).toBeVisible();
  await expect(reason).toHaveCount(0);
  await page.getByRole('button', { name: 'Attack', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[3],[3]]});
});

test('in Panorama a creature dropped on a player\'s mat attacks them; a mat it cannot attack stays dark', async ({ page }) => {
  const proof = await host(page, 'attack', { creatures: true, walker: true });
  await page.keyboard.press('v');
  const mat = (seat: string) => page.locator(`div:has(> [data-opponent-mat] > [aria-label="${seat}: battlefield"])`);
  // `across` of the target's width; a mat is taken by its felt, clear of its cards.
  const lift = async (id: string, onto: Locator, across = .1) => {
    await settled(page);
    const [from, to] = [(await page.locator(`[data-play-card][data-play-id="${id}"]`).boundingBox())!, (await onto.boundingBox())!];
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x + to.width * across, to.y + to.height / 2, { steps: 10 });
  };
  // The second creature may attack only Seat 3.
  await lift(proof.names[1]!, mat('Seat 2'));
  await expect(mat('Seat 3')).toHaveAttribute('data-eligible', 'true');
  await expect(mat('Seat 2')).not.toHaveAttribute('data-eligible');
  await page.mouse.up();
  await lift(proof.names[0]!, mat('Seat 2'));
  await expect(mat('Seat 2')).toHaveAttribute('data-target', 'true');
  await page.mouse.up();
  // A planeswalker takes the drop for itself, and keeps it when dropped there again.
  for (let drop = 0; drop < 2; drop++) {
    await lift(proof.names[0]!, page.locator('[data-play-card][data-play-id="walker"]'), .5);
    await page.mouse.up();
  }
  await page.getByRole('button', { name: 'Attack', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[4], []] }]);
});

test('No attacks needs no draft verdict and takes a click: Space declares nothing while the draft is empty', async ({ page }) => {
  const proof = await host(page, 'attack', { unchecked: true });
  await expect(page.getByRole('button', { name: 'No attacks', exact: true })).toBeEnabled();
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await page.keyboard.press('Space');
  await page.keyboard.press('Escape');
  // Nor while a creature is held in a drag.
  const held = (await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().boundingBox())!;
  await page.mouse.move(held.x + 20, held.y + 20);
  await page.mouse.down();
  await page.mouse.move(held.x + 60, held.y + 40, { steps: 5 });
  await page.keyboard.press('Space');
  await page.mouse.up();
  await page.keyboard.press('Space');
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'No attacks', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[], []] }]);
});

test('after a menu choice made with the mouse, Space sends the attack the bar offers', async ({ page }) => {
  const proof = await host(page, 'attack');
  await page.getByRole('button', { name: /^Seat 3: actions/ }).click();
  await page.getByRole('menuitem', { name: 'Attack with every creature that can', exact: true }).click();
  await expect(page.getByText('2 attackers', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Attack', exact: true })).toBeEnabled();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[3], [3]] }]);
});
test('a creature picked after another was placed holds Space until it is placed too; the button still sends', async ({ page }) => {
  const proof = await host(page, 'attack'), attack = page.getByRole('button', { name: 'Attack', exact: true });
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).nth(1).click();
  await expect(attack).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await expect(page.getByText('Choose whom to attack')).toBeVisible();
  await expect(attack).not.toHaveAttribute('aria-keyshortcuts');
  await page.keyboard.press('Space');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await attack.click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[], [3]] }]);
});
test('a blocker with room for more blocks several attackers before confirming', async ({ page }) => {
  const proof = await host(page, 'block');
  await page.getByRole('button', { name: /^Choosable: Block\b/ }).click();
  const attackers = page.getByRole('button', { name: /^Choosable: Block with / });
  await expect(attackers).toHaveCount(2);
  await attackers.first().click();
  await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  // Full at its maximum, the blocker disarms and shows as chosen.
  await expect(page.getByRole('button', { name: /^Chosen: Block\b/ })).toHaveCount(1);
  await expect(page.getByRole('button', { name: /^Choosable: Block with / })).toHaveCount(0);
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Block', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[1,2]]});
});

test("a drafted block's damage replaces the view's on the seat, and goes when a reply has none", async ({ page }) => {
  const row = (blocks: boolean, damage: string, life: string) => [{ player: 0, blocks, result: { damage, life, poison_added: '0', poison: '0' } }];
  await host(page, 'block', { forecast: row(false, '7', '33'), drafted: { '[[1]]': row(true, '3', '37') } });
  const said = page.getByText(/combat damage/);
  await expect(said).toHaveText('7 combat damage if unblocked: life 33');
  await page.getByRole('button', { name: /^Choosable: Block\b/ }).click();
  const attacker = page.getByRole('button', { name: /^Choosable: Block with / }).first();
  await attacker.click();
  await expect(said).toHaveText('3 combat damage: life 37');
  await attacker.click();
  await expect(said).toHaveCount(0);
});

test('a divided amount steps on its cards by arrow keys, Esc keeps it, and the bar holds the player and sends the split', async ({ page }) => {
  const proof = await host(page, 'divide');
  await expect(page.getByRole('spinbutton')).toHaveCount(2);
  await expect(page.getByText('1 left', { exact: true })).toBeVisible();
  // The room left caps a step; the player's share in the bar holds at core's least.
  const card = page.getByRole('spinbutton', { name: 'Choose: Card 1' });
  await card.focus();
  await page.keyboard.press('ArrowUp'); await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Escape');
  await expect(card).toHaveAttribute('aria-valuenow', '2');
  await expect(page.getByRole('button', { name: /^Less: / })).toBeDisabled();
  await expect(page.getByText('0 left', { exact: true })).toBeVisible();
  // Emptied, that share can't be sent as the number it held.
  const share = page.getByRole('textbox'), deal = page.getByRole('button', { name: 'Deal damage', exact: true });
  await share.fill('');
  await expect(deal).toBeDisabled();
  await share.fill('1');
  await deal.click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'distribute', amounts: ['2', '1', '1'] }]);
});

test('Esc takes back one pick without sending, and a refused answer keeps the picks', async ({ page }) => {
  const proof = await host(page, 'block', { refuse: true });
  await page.getByRole('button', { name: /^Choosable: Block\b/ }).click();
  for (const _ of [0, 1]) await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByText('1 block', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  await page.getByRole('button', { name: 'Block', exact: true }).click();
  await expect(page.getByText('Refused: not a legal answer')).toBeVisible();
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  expect(proof.commands).toEqual([{ answer: 'pick', picks: [[1, 2]] }]);
});

test('one click on a stack takes the number asked, the number on it takes some back, and only the bar sends them', async ({ page }) => {
  const proof = await host(page, 'sacrifice');
  const done = page.getByRole('button', { name: 'Sacrifice', exact: true });
  const stack = page.getByRole('button', { name: /^(Choosable|Chosen): Sacrifice, 6 × / }), number = page.getByRole('spinbutton', { name: /^Sacrifice: / });
  await expect(number).toHaveText('Choose 5');
  await stack.click();
  await expect(done).toBeEnabled();
  await number.focus();
  await page.keyboard.press('ArrowDown');
  await expect(number).toHaveAttribute('aria-valuetext', '4 chosen, 1 more needed');
  await expect(done).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(done).toBeEnabled();
  await number.click();
  await page.getByRole('dialog').getByRole('spinbutton').fill('3');
  await page.keyboard.press('Space');
  await expect(number).toHaveText('3');
  await stack.click();
  expect(proof.commands).toEqual([]);
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[5, 4, 3, 2, 1]] }]);
});

test('a library search submits cards chosen in the library panel, identical ones as one tile', async ({ page }) => {
  const proof = await host(page, 'search');
  await expect(page.getByRole('searchbox', { name: 'Search cards' })).toBeFocused();
  const bar = page.getByRole('region', { name: 'Library', exact: true });
  await expect(bar.getByText('Find up to 2 cards', { exact: true })).toBeVisible();
  const copies = page.getByRole('group', { name: 'Library, 6 shown', exact: true }).getByRole('button', { name: /^Choosable: Find, 6 × / });
  await expect(bar.getByRole('button', { name: 'Find nothing', exact: true })).toBeEnabled();
  await copies.click();
  await copies.click();
  await bar.getByRole('button', { name: 'Find', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0, 5]] }]);
});

test('a set kept for another seat opens its board, the earlier keep marked', async ({ page }) => {
  await host(page, 'keep');
  await expect(page.getByRole('button', { name: "Show Seat 2's board" })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('button', { name: /Kept for Seat 2/ })).toHaveCount(1);
  await expect(page.getByRole('region', { name: 'Test' })).toContainText('Seat 2 → yes');
});

for (const many of [1, 2]) test(`what may stay tapped: ${many === 1 ? 'one permanent is a yes or no' : 'several say how many stay'}`, async ({ page }) => {
  const proof = await host(page, 'stay', { many }), bar = page.getByRole('region', { name: 'Test' });
  await expect(bar.getByRole('button', { name: many === 1 ? 'Keep tapped' : 'Untap all', exact: true })).toBeEnabled();
  await page.keyboard.press('Space'); // answers neither
  if (many > 1) for (const _ of [0, 1]) await page.getByRole('button', { name: /^Choosable: Choose/ }).first().click();
  await bar.getByRole('button', { name: many === 1 ? 'Untap' : /^Keep 2 tapped/, exact: true }).click();
  await expect.poll(() => proof.commands.map((sent) => (sent as { picks: number[][] }).picks[0]!.length)).toEqual([many === 1 ? 0 : 2]);
});

test('keeping one of each type: a type with one candidate is taken, the other is chosen on the table', async ({ page }) => {
  const proof = await host(page, 'keep', { modes: ['Artifact', 'Creature'] }), bar = page.getByRole('region', { name: 'Test' });
  await expect(bar.getByRole('button', { name: /^Card 1/ })).toBeDisabled();
  await page.getByRole('button', { name: /^Choosable: Card 2/ }).click();
  await bar.getByRole('button', { name: 'Pay', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0], [1]] }]);
});

test('a seat that watches another choice sees its announced pick and fate, and the answers given before it', async ({ page }) => {
  await host(page, 'keep', { watching: true });
  await expect(page.getByText('You → yes · Seat 3 → no', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: /Sacrificed for you/ })).toHaveCount(1);
});

test('Space takes the only legal target, named on its button', async ({ page }) => {
  const proof = await host(page, 'target');
  await expect(page.getByRole('button', { name: /^Target / })).toBeEnabled();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('each target says its price, and one too dear can still be chosen', async ({ page }) => {
  const proof = await host(page, 'target', { dear: true });
  await expect(page.getByRole('button', { name: /^Choosable: .*, costs 1 generic, black, / })).toBeVisible();
  await page.getByRole('button', { name: /^Choosable: .*, costs 3 generic, black, not enough mana, / }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});
test('targets that cost too much go back to their question on Space', async ({ page }) => {
  const proof = await host(page, 'produce', { dear: true, short: true });
  await expect(page.getByText("You can't pay this")).toBeVisible();
  await expect(page.getByRole('button', { name: 'Choose another target' })).toBeEnabled();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'back' }]);
});

test('Panorama borrows a mat for a hidden fifth seat until its target is answered', async ({ page }) => {
  const proof = await host(page, 'target', { late: true, handover: true });
  await page.keyboard.press('v');
  const mat = (n: number) => page.getByRole('button', { name: new RegExp(`Choose opponent .*currently Seat ${n}$`) });
  await expect(mat(5)).toBeVisible();
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: /^Choosable: Choose/ }).click();
  proof.release();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
  for (const seat of [2, 3, 4]) await expect(mat(seat)).toBeVisible();
  await expect(mat(5)).toHaveCount(0);
});

test('a target only on the stack is chosen on the stage, never opening the stack list', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const proof = await host(page, 'aim');
  const stack = page.getByRole('button', { name: /^Stack, 2 objects/ });
  await page.locator('[data-stage-card]').first().getByRole('button', { name: /^Choose / }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
  await expect(stack).toHaveAttribute('aria-expanded', 'false');
});

test('Space keeps the target a copy has, though another is on the stage', async ({ page }) => {
  const proof = await host(page, 'aim', { was: true });
  await expect(page.locator('[data-stage-card]').first()).toBeVisible();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[]] }]);
});

test('a target that nothing can be says so', async ({ page }) => {
  await host(page, 'aim', { unmet: true });
  await expect(page.getByText('No legal target')).toBeVisible();
});

test('a new target is asked under its mode line, and the last one chosen keeps it', async ({ page }) => {
  // The modes old targets belong to, as core sends them when a spell gets new targets.
  const modes = ["Return target noncreature permanent to its owner's library.", 'Target player gains 7 life.'];
  await host(page, 'aim', { modes });
  const line = (i: number) => page.locator('[data-play-prompt]').getByText(modes[i]!, { exact: true });
  const choose = (i: number) => page.locator('[data-stage-card]').nth(i).getByRole('button', { name: /^Choose / }).click();
  await expect(line(0)).toBeVisible();
  // The stage lists the stack top first: its second card answers the first slot.
  await choose(1);
  await expect(line(1)).toBeVisible();
  await choose(0);
  await expect(page.getByRole('button', { name: 'Pay' })).toBeEnabled();
  await expect(line(1)).toBeVisible();
});

test('which replacement applies first is chosen on the stage, its words whole, which Esc sets aside at once', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const proof = await host(page, 'replace');
  await expect(page.locator('[data-stage-card]')).toHaveCount(2);
  // Each card's text and the long note under it show whole, above the bar.
  const cut = () => page.locator('[data-stage-card], [data-stage-card] *').evaluateAll((all) => all.filter((e) => e.getBoundingClientRect().bottom > e.closest('[data-open]')!.getBoundingClientRect().bottom + 1
    || getComputedStyle(e).overflow !== 'visible' && e.scrollHeight > e.clientHeight).length);
  await expect.poll(cut).toBe(0);
  // Pointing at a card previews it.
  const face = page.locator('[data-play-popup][aria-hidden="true"]'), card = page.locator('[data-stage-card] [data-face]').first();
  await card.hover();
  await expect(face).toContainText((await card.getAttribute('aria-label'))!);
  // The sources sit on another seat's board, yet the first Esc from a card sets the stage aside.
  await page.locator('[data-stage-card] [data-face]').first().focus();
  await page.keyboard.press('Escape');
  await expect(page.locator('[data-play-prompt]').getByText('Choose', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Show cards', exact: true }).click();
  await page.locator('[data-stage-card]').nth(1).getByRole('button', { name: /^Choose / }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('two effects on one hit are chosen on the stage, each card saying what its effect does to the hit', async ({ page }) => {
  await host(page, 'replace', { hit: true });
  await expect(page.getByRole('button', { name: /^Choose / })).toHaveCount(2);
  for (const left of [0, 1]) await expect(page.getByText(`Bear · 6 → ${left} to you`).first()).toBeVisible();
});

test('two effects that replace a destroy say what each does instead, told apart', async ({ page }) => {
  await host(page, 'replace', { umbras: true });
  for (const n of [1, 2]) await expect(page.getByRole('button', { name: /^Choose / }).nth(n - 1)).toHaveAccessibleDescription(`Destroy Hyena Umbra instead · ${n}`);
});

test('a combination of colours splits on its source from nothing: letters add, Shift+letter takes back, Enter confirms once none is left', async ({ page }) => {
  const proof = await host(page, 'split');
  const split = page.locator('[data-play-overlay]');
  await expect(split.getByRole('status')).toHaveText('3 left');
  for (const key of ['g', 'g', 'g', 'Shift+G', 'u', 'Enter']) await page.keyboard.press(key);
  await expect.poll(() => proof.commands).toEqual([{ answer: 'distribute', amounts: ['0', '1', '0', '0', '2'] }]);
});

test('Scry 1 puts its card on the bottom at once, with no confirm', async ({ page }) => {
  const proof = await host(page, 'scry');
  await page.getByRole('button', { name: 'Put on bottom', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('Scry 3: keys and a drag reorder and move cards, View table and back keep the draft, Confirm sends it', async ({ page }) => {
  const proof = await host(page, 'scry', { looked: 3 });
  const order = () => page.locator('[data-stage-card]').evaluateAll((all) => all.map((e) => `${e.hasAttribute('data-lower') ? 'B' : 'T'}:${e.getAttribute('data-stage-card')}`));
  const [a, b, c] = (await order()).map((x) => x.slice(2));
  // On the first card, → swaps it with the next and B puts it on the bottom.
  await page.locator('[data-stage-card] [data-face]').first().focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(order).toEqual([`T:${b}`, `T:${a}`, `T:${c}`]);
  await page.keyboard.press('b');
  // It stays where it stands: only its place changes.
  await expect.poll(order).toEqual([`T:${b}`, `B:${a}`, `T:${c}`]);
  // A card let go on the next one takes its place.
  const face = (id?: string) => page.locator(`[data-stage-card="${id}"] [data-face]`);
  await settled(page);
  const [from, to] = [(await face(b).boundingBox())!, (await face(c).boundingBox())!];
  await page.mouse.move(from.x + 20, from.y + 20);
  await page.mouse.down();
  await page.mouse.move(to.x + 20, to.y + 20, { steps: 8 });
  await page.mouse.up();
  await expect(page.locator('[data-ghost]')).toHaveCount(0);
  await expect.poll(order).toEqual([`T:${c}`, `B:${a}`, `T:${b}`]);
  await page.getByRole('button', { name: 'View table', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect.poll(order).toEqual([`T:${c}`, `B:${a}`, `T:${b}`]);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('Scry 2: Bottom under each card in turn puts both there, as neither moves', async ({ page }) => {
  const proof = await host(page, 'scry', { looked: 2 }), bottoms = page.getByRole('button', { name: 'Bottom', exact: true });
  await settled(page);
  const at = await Promise.all([0, 1].map(async (i) => (await bottoms.nth(i).boundingBox())!));
  for (const box of at) await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0, 1]] }]);
});

test('Brainstorm: row keys put two hand cards on top, in the order they stand whichever goes first, and Set order sends them', async ({ page }) => {
  const proof = await host(page, 'put-back');
  const card = (i: number) => page.locator('[data-stage-card] [data-face]').nth(i);
  const order = () => page.locator('[data-stage-card]').evaluateAll((all) => all.map((e) => `${e.hasAttribute('data-lower') ? 'H' : 'T'}:${e.getAttribute('data-stage-card')}`));
  const [a, b] = (await order()).map((x) => x.slice(2));
  await card(1).focus();
  await page.keyboard.press('t');
  await card(0).focus();
  await page.keyboard.press('t');
  await expect.poll(async () => (await order()).slice(0, 2)).toEqual([`T:${a}`, `T:${b}`]);
  await page.getByRole('button', { name: 'Set order', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'order', order: [0, 1] }]);
});

test('alike triggers order as one pile until it is split', async ({ page }) => {
  const proof = await host(page, 'triggers'), cards = page.locator('[data-stage-card] [data-face]');
  // Core lists another trigger between them.
  await expect(cards.first()).toHaveAccessibleName(/^Warden ×3/);
  await cards.nth(1).focus();
  await page.keyboard.press('ArrowLeft');
  await expect(cards.nth(1)).toHaveAccessibleName(/^Warden ×3/);
  await page.getByRole('button', { name: 'Split Warden ×3' }).click();
  await expect(cards).toHaveCount(4);
  // Space is Stack's key on a card too, where the focus starts.
  await cards.first().press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'order', order: [3, 2, 0, 1] }]);
});

test('more triggers than read as cards are a list that the arrow keys reorder', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const proof = await host(page, 'triggers', { many: 10 }), rows = page.locator('[data-stage-card] [data-face]');
  await page.getByRole('button', { name: 'Split Warden ×9' }).click();
  await rows.first().focus();
  await page.keyboard.press('ArrowDown');
  await page.getByRole('button', { name: 'Stack', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'order', order: [1, 9, 8, 7, 6, 5, 4, 3, 0, 2] }]);
});

for (const [what, mode, options] of [['six cards to scry', 'scry', { looked: 6 }], ['five cards to split', 'inspected', { piles: true }]] as const)
  test(`every pick for ${what} is whole and clear of the bar beside an open drawer`, async ({ page }) => {
    await page.setViewportSize({ width: 1024, height: 768 });
    await host(page, mode, options);
    await page.getByRole('button', { name: /^Effects/ }).first().click();
    // Wait for the drawer layout to settle before checking for covered or cut-off buttons.
    await settled(page);
    const faults = await page.getByRole('group', { name: /: put on$/ }).getByRole('button').evaluateAll((picks) => picks.map((pick) => {
      const box = pick.getBoundingClientRect(), words = document.createRange();
      words.selectNodeContents(pick);
      const covered = [box.top + 2, box.bottom - 2].some((y) => !pick.contains(document.elementFromPoint((box.left + box.right) / 2, y)));
      return [covered && 'covered', words.getBoundingClientRect().right > box.right && 'cut'].filter(Boolean).join();
    }));
    expect(faults.length).toBeGreaterThan(0);
    expect(faults.filter(Boolean)).toEqual([]);
  });

freshTest('a click on the list Gallery’s large card previews it until another row is pointed at', async ({ page }) => {
  await page.clock.install();
  await host(page, 'search');
  await page.getByRole('button', { name: 'List', exact: true }).click();
  await page.getByRole('complementary', { name: 'Preview' }).getByRole('button').click();
  const preview = page.locator('[data-play-popup][aria-hidden="true"]');
  await page.clock.fastForward(600);
  await expect(preview).toBeVisible();
  await page.getByRole('group', { name: / shown$/ }).getByRole('button').first().hover();
  await expect(preview).toHaveCount(0);
});

test('a looked-at card is chosen on the stage by its face, and the stage closes once another player acts', async ({ page }) => {
  const proof = await host(page, 'inspected', { late: true, handover: true });
  await page.locator('[data-stage-card] [data-face]').nth(2).click();
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[2]] }]);
  proof.release();
  await expect(page.locator('[data-stage-card]')).toHaveCount(0);
});

test('a look with nothing to take shows its cards and waits for the player', async ({ page }) => {
  const proof = await host(page, 'inspected', { nothing: true });
  await expect(page.locator('[data-stage-card]')).toHaveCount(3);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Confirm' }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[]] }]);
});

test('a long list of values finds by name', async ({ page }) => {
  const types = await host(page, 'type');
  // It opens in its find box, where a space only types.
  await expect(page.getByRole('searchbox', { name: 'Find: Choose a creature type', exact: true })).toBeFocused();
  await page.keyboard.press('Space');
  expect(types.commands).toEqual([]);
  await page.keyboard.type('gob');
  await page.getByRole('button', { name: 'Goblin', exact: true }).click();
  await expect.poll(() => types.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('Esc takes back a pick made since another board opened, then closes that board, then takes back the pick before it', async ({ page }) => {
  await host(page, 'players', { many: 2 });
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  const on = ['Proliferate: Seat 3', "Show Seat 2's board", 'Proliferate: Seat 4'];
  for (const name of on) await button(name).click();
  while (on.length) {
    await page.keyboard.press('Escape');
    await expect(button(on.pop()!)).toHaveAttribute('aria-pressed', 'false');
    for (const name of on) await expect(button(name)).toHaveAttribute('aria-pressed', 'true');
  }
});
test('choosing an opponent with targets shows their board until the choice is taken back', async ({ page }) => {
  await host(page, 'aim', { pairs: true });
  const shown = (seat: number) => expect(page.getByRole('group', { name: `Seat ${seat}: battlefield`, exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Choose: Seat 2', exact: true }).click();
  await shown(2);
  await page.getByRole('button', { name: 'Choose: Seat 3', exact: true }).click();
  await shown(3);
  await page.keyboard.press('Escape');
  await shown(2);
  await page.getByRole('button', { name: 'Done: Seat 2', exact: true }).click();
  await expect(page.getByRole('group', { name: /^Seat .: battlefield$/ })).toHaveCount(0);
});
test('at its max a pick dims its other choices until one is deselected', async ({ page }) => {
  await host(page, 'type', { looked: 2 });
  const choice = (name: string) => page.getByRole('button', { name, exact: true });
  for (const name of ['Elf', 'Goblin']) await choice(name).click();
  await expect(choice('Human')).toBeDisabled();
  await choice('Elf').click();
  await expect(choice('Human')).toBeEnabled();
});
