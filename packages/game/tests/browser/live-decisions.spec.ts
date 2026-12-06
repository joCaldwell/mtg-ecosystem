import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import opening from '../current-opening.ts';
import type { Decision, SeatResume } from '@multiverse/game-server-sdk';

// Synthetic host requests over an unchanged permitted capture. Tests establish
// App/SDK/journal composition, never native rules or source-backed reachability.
test.use({ trace: 'off', screenshot: 'off', video: 'off' });
const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commander: catalog.definitions[0].oracle_id, cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const identity = { protocol_version: 2, match_id: opening.resume.match_id, engine_build_id: opening.resume.engine_build_id, server_build_id: opening.resume.server_build_id, catalog_sha256: opening.resume.catalog_sha256 };
async function host(page: Page, mode: 'discard' | 'payment' | 'produce' | 'land' | 'number' | 'priority' | 'trigger' | 'glow' | 'attack' | 'block', options: { consume?: number; step?: string; aimed?: boolean } = {}) {
  let read = structuredClone(opening.resume) as SeatResume;
  if (read.state.status !== 'available') throw Error('fixture');
  const hand = read.state.observation.view.objects.filter(object => object.zone.zone === 'hand' && object.owner === 0);
  const token = 'synthetic-current-decision';
  const base = {player:0,token};
  const pick = {shape:'pick',slots:[{role:{role:'choice'},subject:null,allowed:[0],min:1,max:1,repeat:false}],rules:[]} satisfies Decision['shape'];
  const request: Decision = mode === 'discard' ? {...base,reason:{reason:'discard'},shape:pick,candidates:[{candidate:'object',object:hand[0]!.handle}]}
    : mode === 'payment' ? {...base,reason:{reason:'spend_mana',source:null},candidates:[],shape:{shape:'pay',cost:{generic:'9007199254740993',colored:['U']},pool:{unrestricted:{U:'1',C:'9007199254740993'}},step:{step:'spend'}}}
    // A spell's mana payment on its produce step: two offered sources on hand objects.
    : mode === 'produce' ? {...base,reason:{reason:'mana',source:null},candidates:hand.slice(0,2).map(object=>({candidate:'action' as const,action:{action:'activate_mana' as const,object:object.handle}})),
      shape:{shape:'pay',cost:{generic:'1',colored:['G']},pool:{unrestricted:{}},step:{step:'produce',sources:[0,1]}}}
    : mode === 'land' ? {...base,reason:{reason:'priority'},shape:pick,candidates:[{candidate:'action',action:{action:'play_land',object:hand[0]!.handle}}]}
    : mode === 'priority' || mode === 'trigger' ? {...base,reason:{reason:'priority'},shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1]}]},candidates:[{candidate:'action',action:{action:'pass'}},{candidate:'action',action:{action:'play_land',object:hand[0]!.handle}}]}
    // Priority over three hand objects: one only taps for mana, one has a mana
    // and another ability, one can be cast.
    : mode === 'glow' ? {...base,reason:{reason:'priority'},shape:{...pick,slots:[{...pick.slots[0]!,allowed:[0,1,2,3,4]}]},candidates:[{candidate:'action',action:{action:'pass'}},
      {candidate:'action',action:{action:'activate_mana',object:hand[0]!.handle}},{candidate:'action',action:{action:'activate_mana',object:hand[1]!.handle}},
      {candidate:'action',action:{action:'activate_ability',object:hand[1]!.handle,ability:{ability:'printed',index:0}}},{candidate:'action',action:{action:'cast',card:hand[2]!.handle}}]}
    // Combat-shaped picks over hand objects: one slot per subject, as core sends them.
    : mode === 'attack' ? {...base,reason:{reason:'attackers'},candidates:[{candidate:'object',object:hand[0]!.handle},{candidate:'object',object:hand[1]!.handle},{candidate:'player',player:1},{candidate:'player',player:2}],
      shape:{shape:'pick',slots:[{role:{role:'attack_with'},subject:0,allowed:[2,3],min:0,max:1,repeat:false},{role:{role:'attack_with'},subject:1,allowed:[3],min:0,max:1,repeat:false}],rules:[]}}
    : mode === 'block' ? {...base,reason:{reason:'blockers'},candidates:[{candidate:'object',object:hand[0]!.handle},{candidate:'object',object:hand[1]!.handle},{candidate:'object',object:hand[2]!.handle}],
      shape:{shape:'pick',slots:[{role:{role:'block_with'},subject:0,allowed:[1,2],min:0,max:2,repeat:false}],rules:[]}}
    : {...base,reason:{reason:'announce_x'},candidates:[],shape:{shape:'number',min:'1',max:'3'}};
  // Past the opening, so stops and yields read a turn step.
  // Priority waits in Main 1, a Standard stop on the viewer's own turn.
  if (mode === 'priority' || mode === 'trigger' || mode === 'glow' || mode === 'attack' || mode === 'block') {
    read.state.observation.view.setup = null;
    read.state.observation.view.turn.step = (options.step ?? (mode === 'attack' ? 'declare_attackers' : mode === 'block' ? 'declare_blockers' : 'precombat_main')) as never;
  }
  // Another seat's triggered ability on top of the stack, from a hand object's card.
  // `aimed`: it targets the viewer, so the safety valve stops for it.
  if (mode === 'trigger') read.state.observation.view.stack = [{ handle: 'synthetic-trigger', spell: null, controller: 1, cast_complete: true, targets: [], player_targets: options.aimed ? [0] : [],
    triggered: { handle: 'synthetic-trigger-t', oracle_id: hand[0]!.oracle_id, source: { announced: hand[0]!.handle, current: hand[0]!.handle }, ability: { origin: 'intrinsic', index: 0 } } }] as never;
  read.state.observation.decision_context = null;
  read.state.observation.decision = request;
  if (mode === 'produce') read.state.observation.view.stack = [{handle:'synthetic-stack',spell:catalog.definitions[0].oracle_id,controller:0,cast_complete:false,targets:[]}];
  const plan = { kind: 'plan', stack: 'synthetic-stack', activations: [
    { source: hand[1]!.handle, ability: { ability: 'printed', index: 0 }, pool_after: { unrestricted: { G: '1' }, restricted: [] } },
    { source: hand[0]!.handle, ability: { ability: 'intrinsic', color: 'C' }, pool_after: { unrestricted: { G: '1', C: '1' }, restricted: [] } }] };
  // A consuming host answers each command with the next payment decision, as
  // core's payment witness steps: two activations, finish, spend, cast.
  const pay = (step: string, unrestricted: Record<string, string>): Decision => ({ player: 0, token: `synthetic-${step}`, reason: { reason: step === 'spend' ? 'spend_mana' : 'mana', source: null },
    candidates: request.candidates, shape: { shape: 'pay', cost: { generic: '1', colored: ['G'] }, pool: { unrestricted }, step: step === 'spend' ? { step: 'spend' } : { step: 'produce', sources: [0, 1] } } });
  // The first source has two mana abilities; core asks which one.
  const ability: Decision = { player: 0, token: 'synthetic-ability', reason: { reason: 'mana_ability', source: hand[1]!.handle },
    candidates: [{ candidate: 'mana_ability', ability: { ability: 'printed', index: 1 } }, { candidate: 'mana_ability', ability: { ability: 'printed', index: 0 } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const script: (Decision | null)[] = [ability, pay('second', { G: '1' }), pay('finish', { G: '1', C: '1' }), pay('spend', { G: '1', C: '1' }), null];
  const advice: Record<string, object> = {
    [token]: plan, 'synthetic-second': plan,
    'synthetic-finish': { kind: 'answer', stack: 'synthetic-stack', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } },
    'synthetic-spend': { kind: 'answer', stack: 'synthetic-stack', answer: { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '1', C: '1' } } } },
  };
  const advised: unknown[] = [], consumed = new Set<string>();
  if (mode === 'payment') read.state.observation.decision_context = { source: { kind: 'spell', oracle_id: 'synthetic-source', text: '' } };
  const commands: unknown[] = [];
  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route('**/v1/**', async route => {
    const incoming = route.request(), path = new URL(incoming.url()).pathname;
    if (path.endsWith('/manifest')) { await route.fulfill({ json: { ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0, catalog } }); return; }
    if (path.endsWith('/presentation')) { await route.fulfill({ status: 404, json: {} }); return; }
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    if (path.endsWith('/events')) { await route.fulfill({ json: { protocol_version: 2, entries: [], next: new URL(incoming.url()).searchParams.get('after') ?? read.next, has_more: false } }); return; }
    if (path.endsWith('/payment-advice') && incoming.method() === 'POST') {
      const asked = JSON.parse(incoming.postData()!); advised.push(asked);
      await route.fulfill({ json: { protocol_version: 2, revision: asked.expected_revision, token: asked.token, ...(advice[asked.token] ?? { kind: 'none' }) } }); return;
    }
    if (path.endsWith('/commands') && incoming.method() === 'POST') {
      const body = incoming.postData()!, command = JSON.parse(body);
      const saved = await page.evaluate(async () => {
        const db = await new Promise<IDBDatabase>((resolve, reject) => { const open = indexedDB.open('multiverse-command-journal', 1); open.onsuccess = () => resolve(open.result); open.onerror = () => reject(Error('journal')); });
        try { return await new Promise<string[]>((resolve, reject) => { const get = db.transaction('commands').objectStore('commands').getAll(); get.onsuccess = () => resolve(get.result.map(record => record.exactBody)); get.onerror = () => reject(Error('journal')); }); }
        finally { db.close(); }
      });
      if (read.state.status !== 'available') throw Error('fixture');
      expect(saved.includes(body)).toBe(true); expect(command.expected_revision).toBe(read.next); expect(command.command.token).toBe(read.state.observation.decision?.token);
      commands.push(command.command.answer);
      if (commands.length <= (options.consume ?? 0)) {
        consumed.add(command.command_id);
        const next = structuredClone(read);
        if (next.state.status !== 'available') throw Error('fixture');
        const decision = script.shift();
        next.next = String(BigInt(read.next) + BigInt(1));
        next.state.observation.decision = decision ?? null;
        if (!decision) next.state.observation.view.stack[0]!.cast_complete = true;
        read = next;
      }
      await route.fulfill({ json: { status: 'accepted', command_id: command.command_id } }); return;
    }
    if (/\/commands\/[a-f0-9]{32}$/.test(path)) { const id = path.split('/').at(-1)!; await route.fulfill({ json: { command_id: id, status: { status: consumed.has(id) ? 'consumed_by_rules' : 'pending' } } }); return; }
    await route.fulfill({ status: 404, json: {} });
  });
  await page.goto('/join');
  await page.getByLabel('Single-seat bootstrap file').setInputFiles({ name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64) })) });
  await expect(page.getByRole('heading', { name: 'Connected · Seat 1', exact: true })).toBeVisible();
  await page.getByRole('link', { name: 'Open live table' }).click();
  await expect(page.getByRole('region', { name: 'Live table', exact: true })).toBeVisible();
  return { commands, advised, handle: hand[0]!.handle, names: hand.slice(0, 3).map(object => object.handle) };
}

test('live supplied discard submits its original context and journals exact bytes before sending', async ({ page }) => {
  const proof = await host(page, 'discard');
  // A plain pick lights exactly its supplied candidate; one click answers it.
  const lit = page.getByRole('button', { name: /^Choosable: Choose\b/ });
  await expect(lit).toHaveCount(1);
  await lit.click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
});

test('live source-bound mana payment preserves exact quantities beyond Number precision', async ({ page }) => {
  const proof = await host(page, 'payment');
  const form = page.getByRole('group', { name:'spend mana', exact: true });
  await form.getByRole('textbox', { name: 'U Available 1', exact: true }).fill('1');
  await form.getByRole('textbox', { name: 'C Available 9007199254740993', exact: true }).fill('9007199254740993');
  await page.getByRole('button', { name: 'Confirm choice', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pay',pay:{step:'spend',unrestricted:{U:'1',C:'9007199254740993'}}});
});

test('mana payment lights its offered sources, and auto-pay previews and starts the advised plan', async ({ page }) => {
  const proof = await host(page, 'produce');
  // The advice read is bound to this decision's token and revision.
  await expect.poll(() => proof.advised.length).toBe(1);
  expect(proof.advised[0]).toMatchObject({ protocol_version: 2, token: 'synthetic-current-decision' });
  await expect(page.getByRole('button', { name: 'Auto-pay', exact: true })).toHaveAttribute('title', /^Auto-pay: .+ pool before spending 1 G · 1 C$/);
  // Planned sources light in plan order.
  const lit = page.getByRole('button', { name: /^\w+: Auto-pay \d/ });
  await expect(lit).toHaveCount(2);
  // Clicking a source activates exactly that offered candidate.
  await page.getByRole('button', { name: /^\w+: Auto-pay 2\b/ }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pay',pay:{step:'activate',source:0}});
});

test('auto-pay sends the first planned source, then waits for the host', async ({ page }) => {
  const proof = await host(page, 'produce');
  await page.getByRole('button', { name: 'Auto-pay', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pay',pay:{step:'activate',source:1}});
  await expect(page.getByRole('button', { name: 'Stop auto-pay', exact: true })).toBeVisible();
  // The host has not answered; no second step is sent for the same decision.
  await page.waitForTimeout(300);
  expect(proof.commands.length).toBe(1);
});

test('auto-pay steps a consuming host through both activations, finishing and spending until the spell is cast', async ({ page }) => {
  const proof = await host(page, 'produce', { consume: 5 });
  await page.getByRole('button', { name: 'Auto-pay', exact: true }).click();
  await expect.poll(() => proof.commands.length, { timeout: 15_000 }).toBe(5);
  expect(proof.commands).toEqual([
    {answer:'pay',pay:{step:'activate',source:1}},
    {answer:'pick',picks:[[1]]},
    {answer:'pay',pay:{step:'activate',source:0}},
    {answer:'pay',pay:{step:'finish',undo_on_failure:true}},
    {answer:'pay',pay:{step:'spend',unrestricted:{G:'1',C:'1'}}},
  ]);
  // Advice is read for the confirmed decision, then for each decision after the plan.
  expect(proof.advised.map(read => (read as { token: string }).token)).toEqual(['synthetic-current-decision', 'synthetic-finish', 'synthetic-spend']);
  await expect(page.getByRole('button', { name: 'Stop auto-pay', exact: true })).toHaveCount(0);
  await expect(page.getByText(/Auto-pay stopped/)).toHaveCount(0);
});

test('a running auto-pay keeps Stop through a mana ability choice and offers no competing controls', async ({ page }) => {
  // The host consumes the activation, then holds the ability choice the driver answers.
  const proof = await host(page, 'produce', { consume: 1 });
  await page.getByRole('button', { name: 'Auto-pay', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(2);
  expect(proof.commands[1]).toEqual({answer:'pick',picks:[[1]]});
  const prompt = page.getByRole('region', { name: 'Auto-paying' });
  // Only Stop, beside the command journal's own status control.
  await expect(prompt.getByRole('button').filter({ hasNotText: 'Check or retry saved choice' })).toHaveText(['Stop auto-pay']);
  await expect(page.getByRole('button', { name: /^Choosable:/ })).toHaveCount(0);
  await prompt.getByRole('button', { name: 'Stop auto-pay', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop auto-pay', exact: true })).toHaveCount(0);
  expect(proof.commands.length).toBe(2);
});

test('qualified producer action label enables explicit object initiation through the journal', async ({ page }) => {
  const proof = await host(page, 'land');
  const lit = page.getByRole('button', { name: /^Choosable: Play\b/ });
  await expect(lit).toHaveCount(1);
  await lit.click();
  await expect.poll(()=>proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
});
test('number bounds prevent invalid submission without source labels',async({page})=>{
  const proof=await host(page,'number');
  await page.getByRole('textbox',{name:'Exact quantity'}).fill('4');
  await page.getByRole('button',{name:'Confirm choice',exact:true}).click();
  await expect(page.getByText('Number is outside the supplied range.')).toBeVisible();
  expect(proof.commands).toEqual([]);
});

const ownSteps = (page: Page) => page.getByRole('group', { name: 'Steps of your turn: dots are your stops' });

test('a yield answers only the offered priority pass, and cancelling it is one click', async ({ page }) => {
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: 'Main 1', exact: true });
  await expect(main).toHaveAttribute('aria-pressed', 'true');
  await expect(main).toHaveAttribute('aria-current', 'step');
  // Standard stops in Main 1: nothing is sent until the player acts.
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByRole('button', { name: 'Pass until', exact: true }).click();
  await page.getByRole('button', { name: 'End of turn', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
  await expect(page.getByText('Passing until end of turn', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Cancel: Passing until end of turn', exact: true }).click();
  await expect(page.getByText('Passing until end of turn', { exact: true })).toHaveCount(0);
});

test('Pass until takes its letter keys: Y opens it, T yields to end of turn', async ({ page }) => {
  const proof = await host(page, 'priority');
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.press('y');
  await expect(page.getByRole('button', { name: 'End of turn', exact: true })).toBeFocused();
  await page.keyboard.press('t');
  await expect.poll(() => proof.commands.length).toBe(1);
  await expect(page.getByText('Passing until end of turn', { exact: true })).toBeVisible();
});

test('a mana-only source does not glow but still activates; hover or focus lists what a card offers, as the row words it', async ({ page }) => {
  const proof = await host(page, 'glow');
  const [manaOnly, mixed, castable] = proof.names.map(id => page.locator(`[data-play-card][data-play-id="${id}"]`));
  await expect(manaOnly!).toHaveAttribute('aria-label', /^Choosable: Activate mana ability\b/);
  await expect(manaOnly!).not.toHaveAttribute('data-candidate');
  await expect(mixed!).toHaveAttribute('data-candidate', '');
  await expect(castable!).toHaveAttribute('data-candidate', '');
  const offers = page.locator('[data-play-offers] > li');
  // Pointing at the card with two abilities lists both, the mana ability last and quiet.
  await mixed!.hover();
  await expect(offers).toHaveCount(2);
  const listed = await offers.allTextContents();
  expect(listed[0]).toMatch(/^Activate ability\b/i);
  expect(listed[1]).toMatch(/^Activate mana\b/i);
  await expect(offers.nth(0)).not.toHaveAttribute('data-quiet');
  await expect(offers.nth(1)).toHaveAttribute('data-quiet');
  // The hover list is hidden from assistive tech; the card's description carries it.
  await expect(mixed!).toHaveAccessibleDescription(listed.join('; '));
  await expect(manaOnly!).toHaveAccessibleDescription(/^Activate mana\b/i);
  // Keyboard focus shows the list too.
  await page.mouse.move(2, 2);
  await castable!.focus();
  await expect(offers).toHaveCount(1);
  await expect(offers.first()).toHaveText(/^Cast\b/i);
  // A click on the two-ability card opens the row with the same labels.
  await mixed!.click();
  for (const label of listed) await expect(page.getByRole('button', { name: label, exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  // The unlit mana source still activates on click.
  await manaOnly!.click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[1]]});
});

test('Space passes priority from the table, once', async ({ page }) => {
  const proof = await host(page, 'priority');
  // Focus on the table itself, not on a control that answers Space.
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
});

test('turning off the current stop passes once, and without an account nothing is stored', async ({ page }) => {
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: 'Main 1', exact: true });
  await main.click();
  await expect(main).toHaveAttribute('aria-pressed', 'false');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
  // The standalone table has no product account: stops are per account, so this page keeps them in memory only.
  expect(await page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith('multiverse.game.')))).toEqual([]);
  await page.waitForTimeout(200);
  expect(proof.commands.length, 'one pass per decision token').toBe(1);
});

test('Standard passes an upkeep without a stop, and the passed-for-you chip lists it', async ({ page }) => {
  const proof = await host(page, 'priority', { step: 'upkeep' });
  await expect.poll(() => proof.commands.length).toBe(1);
  await page.getByRole('button', { name: /^Passed for you/ }).click();
  await expect(page.getByText('No stop', { exact: true })).toBeVisible();
  await page.getByText('Stop here', { exact: true }).click();
  await expect(ownSteps(page).getByRole('button', { name: 'Upkeep', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('Combat ▾ switches combat stops for the side showing and opens every stop', async ({ page }) => {
  await host(page, 'priority');
  await page.getByRole('button', { name: 'Combat stops: your turn', exact: true }).click();
  const attackers = page.getByRole('menuitemcheckbox', { name: /^Declare attackers/ });
  await expect(attackers).toHaveAttribute('aria-checked', 'false');
  await expect(page.getByRole('menuitemcheckbox', { name: /^Declare blockers/ })).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByText('If I attacked', { exact: true })).toBeVisible();
  await attackers.click();
  await expect(attackers).toHaveAttribute('aria-checked', 'true');
  await page.getByRole('button', { name: /^All stops…/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Stops' });
  await expect(dialog.getByRole('button', { name: 'Your turn: Declare attackers', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(dialog.getByText('Custom', { exact: true })).toBeVisible();
});

test('Settings edits every stop in one dialog: presets, cells and stop rules', async ({ page }) => {
  await host(page, 'priority');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: /^Edit all stops/ }).click();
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

test('another seat\'s trigger stops; Always pass from its menu passes it now and lists it', async ({ page }) => {
  const proof = await host(page, 'trigger');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  // The fixture's card is unidentified: the stack shows it as Trigger.
  await expect(page.getByRole('button', { name: 'Resolve Trigger', exact: true })).toBeVisible();
  await page.locator('[data-play-id="synthetic-trigger"]').click({ button: 'right' });
  await expect(page.getByText('Always pass this trigger', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Always pass', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
  await page.getByRole('button', { name: /^Passed for you/ }).click();
  await expect(page.getByText(/^Always pass · anyone's$/)).toBeVisible();
});

test('a yield taken where the safety valve stopped passes that decision now', async ({ page }) => {
  const proof = await host(page, 'trigger', { aimed: true });
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Pass until', exact: true }).click();
  await page.getByRole('button', { name: 'End of turn', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
  await page.waitForTimeout(200);
  expect(proof.commands.length).toBe(1);
  await expect(page.getByText('Passing until end of turn', { exact: true })).toBeVisible();
});

test('Space with Ctrl held passes, so Ctrl and Space step through stops', async ({ page }) => {
  const proof = await host(page, 'priority');
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.down('Control');
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[0]]});
  await page.keyboard.up('Control');
});

test('the Full control chip cancels Full control this turn', async ({ page }) => {
  await host(page, 'priority');
  await page.getByRole('button', { name: 'Pass until', exact: true }).click();
  await page.getByRole('button', { name: 'Full control this turn', exact: true }).click();
  await page.getByRole('button', { name: 'Full control this turn: cancel', exact: true }).click();
  await expect(page.getByText('Full control', { exact: true })).toHaveCount(0);
});

test('holding Ctrl is full control: nothing passes until it is let go, and leaving the window lets go', async ({ page }) => {
  const proof = await host(page, 'priority');
  await page.mouse.move(5, 400);
  await page.keyboard.down('Control');
  await expect(page.getByText('Full control', { exact: true })).toBeVisible();
  // Turning off the current stop while held does not pass: the decision keeps full control.
  await ownSteps(page).getByRole('button', { name: 'Main 1', exact: true }).click();
  await page.keyboard.up('Control');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await page.keyboard.down('Control');
  await expect(page.getByText('Full control', { exact: true })).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await expect(page.getByText('Full control', { exact: true })).toHaveCount(0);
  await page.keyboard.up('Control');
});

test('a hidden tab\'s title marks the viewer\'s move and is restored when shown', async ({ page }) => {
  await host(page, 'priority');
  const title = await page.title();
  const hide = (hidden: boolean) => page.evaluate((hidden) => {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
  await hide(true);
  await expect(page).toHaveTitle(`● Your move · ${title}`);
  await hide(false);
  await expect(page).toHaveTitle(title);
});

test('attackers pair by clicking a creature, then the player it attacks', async ({ page }) => {
  const proof = await host(page, 'attack');
  const attackers = page.getByRole('button', { name: /^Choosable: Attack\b/ });
  await expect(attackers).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'No attacks', exact: true })).toBeEnabled();
  // Two choices: the first click arms the creature, a seat click pairs it.
  await attackers.first().click();
  await page.getByRole('button', { name: /^Attack with .*: Seat 3$/ }).click();
  // One choice: the second creature pairs at once.
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await expect(page.getByRole('button', { name: /^Chosen: Attack\b/ })).toHaveCount(2);
  await expect(page.getByText('2 attackers', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[3],[3]]});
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
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({answer:'pick',picks:[[1,2]]});
});
