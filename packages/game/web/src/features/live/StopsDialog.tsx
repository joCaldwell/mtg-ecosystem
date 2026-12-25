import { allByName } from '../../presentation/seat-names.ts';
import { useEffect, useId, useRef, type ReactNode } from 'react';
import { PlayImg, PlayManaText, spokenMana } from '@multiverse/game-ui';
import {
  COMBAT_STEPS, CONDITION_LABELS, PRESET_NAMES, STOP_PRESETS, STOP_STEPS, answers, passes, putRule, sameRule, stepName, stopConditionOf, stopPreset, toggleStop,
  type AbilityMute, type AnswerRule, type PriorityStops, type RuleWhose, type StopPreset, type StopStep, type TriggerRule, type TurnStep,
} from '../../decisions/priority-stops.ts';
import styles from './StopsDialog.module.css';

/** The trigger rules the dialog lists, every game's and this game's, and
 * this game's ability mutes, with the change to keep and a card's picture
 * by oracle id. */
export interface StopsRules {
  readonly every: readonly TriggerRule[];
  readonly game: readonly TriggerRule[];
  readonly mutes: readonly AbilityMute[];
  /** Mutes do nothing between people, where every stop holds. */
  readonly mutesOff?: boolean;
  readonly onChange: (next: { readonly every: readonly TriggerRule[]; readonly game: readonly TriggerRule[]; readonly mutes: readonly AbilityMute[] }) => void;
  readonly image: (oracle: string) => string | null;
  /** The questions triggers have asked more than once this game. */
  readonly questions: readonly Omit<AnswerRule, 'accept'>[];
}

const COLUMNS: Record<StopStep, string> = {
  upkeep: 'Upkeep', draw: 'Draw', precombat_main: 'Main 1', beginning_combat: 'Begin', declare_attackers: 'Attack',
  declare_blockers: 'Block', first_strike_damage: 'First strike', combat_damage: 'Damage', end_combat: 'End',
  postcombat_main: 'Main 2', end: 'End step',
};
const WHOSE: readonly { value: RuleWhose; label: string }[] = [
  { value: 'anyone', label: "Anyone's" }, { value: 'opponents', label: "Opponents'" }, { value: 'mine', label: 'Mine' },
];

/** Every stop, from Combat ▾ or Settings: the presets, the step grid for
 * both sides of the turn (the ring is now), the stop rules, the Always
 * pass list and the standing answers. Changes apply at once; Escape or Done closes it. */
export function StopsDialog({ stops, onChange, rules, current, onClose }: {
  readonly stops: PriorityStops;
  readonly onChange: (stops: PriorityStops) => void;
  readonly rules: StopsRules;
  /** The step now, on its side of the turn. */
  readonly current: { readonly side: 'own' | 'others'; readonly step: TurnStep } | null;
  readonly onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const el = dialog.current;
    if (el && !el.open) el.showModal();
  }, []);
  const preset = stopPreset(stops);
  const row = (side: 'own' | 'others', name: string) => {
    const here = current?.side === side ? current.step : null;
    return <tr>
      <th scope="row" className={styles.side}>{name}</th>
      {STOP_STEPS.map((step) => {
        const on = stops[side].includes(step);
        const condition = on ? stopConditionOf(side, step, stops) : null;
        return <td key={step} className={styles.cell} data-combat={(COMBAT_STEPS as readonly string[]).includes(step) || undefined}>
          <button type="button" className={styles.box} aria-pressed={on} aria-current={here === step ? 'step' : undefined}
            aria-label={`${name}: ${stepName(step)}`} title={stepName(step)} onClick={() => onChange(toggleStop(stops, side, step))} />
          {condition && <span className={styles.condition}>{CONDITION_LABELS[condition]}</span>}
        </td>;
      })}
    </tr>;
  };
  const list = (keep: 'game' | 'every') => rules[keep].map((rule) => ({ rule, keep }));
  const kept = [...list('every'), ...list('game')];
  const all = kept.flatMap(({ rule, keep }) => passes(rule) ? [{ rule, keep }] : []);
  const said = kept.flatMap(({ rule, keep }) => answers(rule) ? [{ rule, keep }] : []);
  const open = rules.questions.filter((q) => !said.some(({ rule }) => sameRule(rule, q)));
  const change = (rule: TriggerRule, keep: 'game' | 'every', next: TriggerRule | null, nextKeep = keep) => {
    const out = { every: rules.every.filter((r) => r !== rule), game: rules.game.filter((r) => r !== rule), mutes: rules.mutes };
    if (next) out[nextKeep] = keep === nextKeep ? rules[keep].map((r) => r === rule ? next : r) : [...out[nextKeep], next];
    rules.onChange(out);
  };
  return <dialog ref={dialog} className={styles.dialog} aria-labelledby={`${id}-title`} onClose={onClose}
    onCancel={(e) => { e.preventDefault(); onClose(); }}>
    <header className={styles.head}>
      <h2 id={`${id}-title`} className={styles.title}>Stops</h2>
      {!preset && <span className={styles.custom}>Custom</span>}
      <Segments label="Preset" value={preset ?? ''} onChange={(v) => onChange(STOP_PRESETS[v as StopPreset])}
        options={(Object.keys(PRESET_NAMES) as StopPreset[]).map((p) => ({ value: p, label: PRESET_NAMES[p] }))} />
    </header>
    <div className={styles.grid}>
      <table className={styles.table}>
        <thead>
          <tr className={styles.group}><td /><td colSpan={3} /><th scope="colgroup" colSpan={COMBAT_STEPS.length} data-combat="">Combat</th><td colSpan={2} /></tr>
          <tr>
            <td />
            {STOP_STEPS.map((step) => <th key={step} scope="col" className={styles.column}
              data-combat={(COMBAT_STEPS as readonly string[]).includes(step) || undefined}>{COLUMNS[step]}</th>)}
          </tr>
        </thead>
        <tbody>{row('own', 'Your turn')}{row('others', "Others' turns")}</tbody>
      </table>
    </div>
    <h3 className={styles.section}>Stop rules</h3>
    <div className={styles.rules}>
      <Rule label="Something goes on the stack">
        <Segments label="Something goes on the stack" value={stops.stack} onChange={(v) => onChange({ ...stops, stack: v as PriorityStops['stack'] })}
          options={[{ value: 'always', label: 'Always' }, { value: 'others', label: "Others' or targeting me" }]} />
      </Rule>
      <Rule label="Blocks and damage on others' turns">
        <Segments label="Blocks and damage on others' turns" value={stops.attacked ? 'me' : 'always'}
          onChange={(v) => onChange({ ...stops, attacked: v === 'me' })}
          options={[{ value: 'always', label: 'Always' }, { value: 'me', label: "When I'm attacked" }]} />
      </Rule>
      <Rule label="Skip stops with nothing to play">
        <Switch label="Skip stops with nothing to play" on={stops.idle} onToggle={() => onChange({ ...stops, idle: !stops.idle })} />
      </Rule>
    </div>
    {all.length > 0 && <>
      <h3 className={styles.section}>Always pass</h3>
      <ul className={styles.rules}>
        {all.map(({ rule, keep }) => {
          const image = rule.key.origin === 'rule' ? null : rules.image(rule.key.oracle);
          const name = rule.key.origin === 'rule' ? rule.name : <>{rule.name} <span className={styles.quiet}>trigger</span></>;
          return <li key={`${keep}:${JSON.stringify(rule.key)}`} className={styles.rule}>
            <span className={styles.art}><PlayImg src={image} alt="" referrerPolicy="no-referrer" decoding="async" /></span>
            <span className={styles.name}>{name}</span>
            <Segments label={`Whose ${rule.name}`} value={rule.whose} options={WHOSE}
              onChange={(v) => change(rule, keep, { ...rule, whose: v as RuleWhose })} />
            <Switch label="Stop if targeted" shown on={rule.stopIfTargeted}
              onToggle={() => change(rule, keep, { ...rule, stopIfTargeted: !rule.stopIfTargeted })} />
            <Segments label={`Keep ${rule.name} for`} value={keep} options={[{ value: 'game', label: 'This game' }, { value: 'every', label: 'Every game' }]}
              onChange={(v) => change(rule, keep, rule, v as 'game' | 'every')} />
            <button type="button" className={styles.remove} aria-label={`Remove ${rule.name}`} title="Remove" onClick={() => change(rule, keep, null)}>×</button>
          </li>;
        })}
      </ul>
    </>}
    {said.length + open.length > 0 && <>
      <h3 className={styles.section}>Always answer</h3>
      <ul className={styles.rules}>
        {[...said, ...open.map((rule) => ({ rule, keep: null }))].map(({ rule, keep }) => {
          const image = rule.key.origin === 'rule' ? null : rules.image(rule.key.oracle);
          // Only the displayed words change. A standing answer matches core's exact question.
          const { prompt, yes, no } = allByName(rule);
          return <li key={`${keep}:${JSON.stringify([rule.key, rule.prompt, rule.yes, rule.no])}`} className={styles.rule}>
            <span className={styles.art}><PlayImg src={image} alt="" referrerPolicy="no-referrer" decoding="async" /></span>
            <span className={styles.name}>{rule.name} <span className={styles.quiet}>· <PlayManaText text={prompt} /></span></span>
            <Segments label={`Always answer ${rule.name}, ${spokenMana(prompt)}`} value={'accept' in rule ? String(rule.accept) : ''} options={[{ value: 'true', label: yes }, { value: 'false', label: no }]}
              onChange={(v) => keep ? change(rule as AnswerRule, keep, { ...rule, accept: v === 'true' }) : rules.onChange({ every: rules.every, mutes: rules.mutes, game: putRule(rules.game, { ...rule, accept: v === 'true' }) })} />
            {keep && <>
              <Segments label={`Keep the answer to ${rule.name} for`} value={keep} options={[{ value: 'game', label: 'This game' }, { value: 'every', label: 'Every game' }]}
                onChange={(v) => change(rule as AnswerRule, keep, rule as AnswerRule, v as 'game' | 'every')} />
              <button type="button" className={styles.remove} aria-label={`Ask me again: ${rule.name}`} title="Ask me again" onClick={() => change(rule as AnswerRule, keep, null)}>×</button>
            </>}
          </li>;
        })}
      </ul>
    </>}
    {rules.mutes.length > 0 && <>
      <h3 className={styles.section}>Don't stop for</h3>
      {rules.mutesOff && <p className={styles.quiet}>These don't count in games with other people.</p>}
      <ul className={styles.rules}>
        {rules.mutes.map((mute) => <li key={JSON.stringify(mute.key)} className={styles.rule}>
          <span className={styles.art}><PlayImg src={rules.image(mute.key.oracle)} alt="" referrerPolicy="no-referrer" decoding="async" /></span>
          <span className={styles.name}>{mute.name} <span className={styles.quiet}>· <PlayManaText text={mute.label} /></span></span>
          <button type="button" className={styles.remove} aria-label={`Remove ${mute.name}, ${spokenMana(mute.label)}`} title="Remove"
            onClick={() => rules.onChange({ every: rules.every, game: rules.game, mutes: rules.mutes.filter((m) => m !== mute) })}>×</button>
        </li>)}
      </ul>
    </>}
    <footer className={styles.foot}>
      <span className={styles.hint}>Full control <kbd className={styles.kbd}>Hold Ctrl</kbd></span>
      <button type="button" className={styles.done} onClick={onClose}>Done</button>
    </footer>
  </dialog>;
}

function Rule({ label, children }: { label: string; children: ReactNode }) {
  return <div className={styles.rule}><span className={styles.name}>{label}</span>{children}</div>;
}

/** One of a few, as joined segments. */
function Segments({ label, value, options, onChange }: {
  label: string; value: string; options: readonly { value: string; label: string }[]; onChange: (value: string) => void;
}) {
  return <span className={styles.seg} role="radiogroup" aria-label={label}>
    {options.map((o) => <button key={o.value} type="button" role="radio" aria-checked={o.value === value} className={styles.segOption}
      onClick={() => onChange(o.value)}>{o.label}</button>)}
  </span>;
}

/** An on/off switch; `shown` puts its label beside it. */
function Switch({ label, on, shown, onToggle }: { label: string; on: boolean; shown?: boolean; onToggle: () => void }) {
  return <button type="button" role="switch" aria-checked={on} aria-label={shown ? undefined : label} className={styles.switchRow} onClick={onToggle}>
    {shown && <span>{label}</span>}<span className={styles.switch} />
  </button>;
}
