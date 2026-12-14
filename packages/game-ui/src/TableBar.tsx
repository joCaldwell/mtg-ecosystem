import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentPropsWithoutRef, type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react';
import { useBarFlow } from './bar-flow.ts';
import styles from './TableBar.module.css';

/** A callback ref, such as `useTableMenu().trigger.ref`. */
type ButtonRef = ((element: HTMLButtonElement | null) => void) | undefined;

const ICONS = {
  left: <path d="M9.5 4 5.5 8l4 4" />,
  down: <path d="m4.5 6.5 3.5 3.5 3.5-3.5" />,
  undo: <path d="M5.5 4 2.5 7l3 3M2.5 7h7a3.25 3.25 0 0 1 0 6.5H7" />,
  redo: <path d="M10.5 4l3 3-3 3M13.5 7h-7a3.25 3.25 0 0 0 0 6.5H9" />,
  dice: <><rect x="2.5" y="2.5" width="11" height="11" rx="2.5" />{[[5.6, 5.6], [10.4, 5.6], [8, 8], [5.6, 10.4], [10.4, 10.4]]
    .map(([cx, cy]) => <circle key={`${cx} ${cy}`} cx={cx} cy={cy} r=".95" fill="currentColor" />)}</>,
  notes: <path d="M4.5 2.5h7v11L8 11l-3.5 2.5z" />,
  log: <><path d="M6 4.5h7.5M6 8h7.5M6 11.5h7.5" />{[4.5, 8, 11.5].map((cy) => <circle key={cy} cx="3" cy={cy} r=".8" fill="currentColor" />)}</>,
  more: <>{[3.5, 8, 12.5].map((cx) => <circle key={cx} cx={cx} cy="8" r=".9" fill="currentColor" />)}</>,
  gear: <><circle cx="8" cy="8" r="2.2" /><path d="M8 1.8v1.7M8 12.5v1.7M14.2 8h-1.7M3.5 8H1.8M12.4 3.6l-1.2 1.2M4.8 11.2l-1.2 1.2M12.4 12.4l-1.2-1.2M4.8 4.8 3.6 3.6" /><circle cx="8" cy="8" r="4.6" /></>,
  sun: <><circle cx="8" cy="8" r="2.7" /><path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1" /></>,
  moon: <path d="M12.9 9.7A5.2 5.2 0 1 1 6.3 3.1a4.1 4.1 0 0 0 6.6 6.6z" />,
  trophy: <path d="M5 2.5h6v3.5a3 3 0 0 1-6 0zM5 4H2.8a2 2 0 0 0 2.4 2.6M11 4h2.2a2 2 0 0 1-2.4 2.6M8 9v2.5M5.5 13.5h5" />,
  star: <path d="m8 2.2 1.8 3.7 4 .6-2.9 2.8.7 4L8 11.4l-3.6 1.9.7-4L2.2 6.5l4-.6z" />,
  sparkle: <path d="M7 2c.5 3 1.5 4 4.5 4.5C8.5 7 7.5 8 7 11c-.5-3-1.5-4-4.5-4.5C5.5 6 6.5 5 7 2zM12 9.5c.2 1.3.7 1.8 2 2-1.3.2-1.8.7-2 2-.2-1.3-.7-1.8-2-2 1.3-.2 1.8-.7 2-2z" />,
  exit: <path d="M6.5 2.5h-3v11h3M10.5 5l3 3-3 3M13.5 8H6.5" />,
};
export type TableBarIconName = keyof typeof ICONS;

/** One of the bar's line glyphs, sized by where it sits. */
export function TableBarIcon({ name, className }: { name: TableBarIconName; className?: string | undefined }) {
  return <svg className={`${styles.icon} ${className ?? ''}`} viewBox="0 0 16 16" aria-hidden="true">{ICONS[name]}</svg>;
}

/** The table's top bar. The host fills each slot: the start (a way back),
 * the centre (the turn) and the end (its tools). The centre stays on the
 * bar's midline while it fits: `lead` grows leftward from its left edge and
 * `trail` rightward from its right edge, so text changing length beside it
 * moves nothing else. On another seat's turn, `seat` colours the current
 * step and the primary button; the host's own marks can read the colour as
 * `--game-bar-seat`. */
export function TableBar({ start, lead, center, trail, end, seat, className }: {
  start?: ReactNode;
  /** Beside the centre on its left, such as the turn's number. */
  lead?: ReactNode;
  center?: ReactNode;
  /** Beside the centre on its right, such as the primary command. */
  trail?: ReactNode;
  end?: ReactNode;
  /** The active seat when it is not the viewer's (see `--game-seat-N`). */
  seat?: number | undefined;
  className?: string | undefined;
}) {
  return (
    <header className={`${styles.bar} ${className ?? ''}`} data-seat={seat || undefined}
      style={seat ? { '--game-bar-seat': `var(--game-seat-${seat})` } as CSSProperties : undefined}>
      <div className={styles.side}>
        <div className={styles.start}>{start}</div>
        {lead != null && <div className={styles.lead}>{lead}</div>}
      </div>
      <div className={styles.center}>{center}</div>
      <div className={styles.side}>
        {trail != null && <div className={styles.trail}>{trail}</div>}
        <div className={styles.end}>{end}</div>
      </div>
    </header>
  );
}

/** Art beside the way back, cropped to a square; credit belongs in `title`. */
export interface TableBarArt {
  readonly key: string;
  readonly src: string;
  readonly title?: string | undefined;
}

/** The way back: a chevron, optionally with art and a name, as one link
 * (`href`) or button (`onClick`). Without a name it is a compact square.
 * Art overlaps; art that fails to load drops out, and a name with no art
 * shows its initial. */
export function TableBarBack({ label, href, onClick, name, art }: {
  /** The accessible name, such as "Back to Kinnan". */
  label: string;
  href?: string | undefined;
  onClick?: (() => void) | undefined;
  name?: string | undefined;
  /** Shown only when given; an empty list shows the name's initial. */
  art?: readonly TableBarArt[] | undefined;
}) {
  const [failed, setFailed] = useState<string[]>([]);
  const shown = art?.filter((a) => !failed.includes(a.key));
  const content = <>
    <TableBarIcon name="left" className={styles.back} />
    {shown && <span className={styles.avatars}>
      {shown.length ? shown.map((a) => (
        <span key={a.key} className={styles.avatar} title={a.title}>
          <img src={a.src} alt="" decoding="async" width="626" height="457"
            onError={() => setFailed((f) => [...f, a.key])} />
        </span>
      )) : <span className={styles.avatar} data-empty="">{[...(name ?? '').trim()][0]?.toUpperCase() ?? ''}</span>}
    </span>}
    {name && <span className={styles.title}>{name}</span>}
  </>;
  const compact = !name && !art ? '' : undefined;
  return href !== undefined
    ? <a className={styles.identity} data-compact={compact} href={href} aria-label={label}>{content}</a>
    : <button type="button" className={styles.identity} data-compact={compact} aria-label={label} title={compact === undefined ? undefined : label}
      onClick={onClick}>{content}</button>;
}

/** A hairline between groups of the bar. */
export function TableBarRule() {
  return <span className={styles.rule} />;
}

/** Quiet text in the bar, its bold parts bright, such as `Turn <b>4</b>`. */
export function TableBarLabel({ children }: { children: ReactNode }) {
  return <span className={styles.label}>{children}</span>;
}

/** Key caps beside a command. They repeat a key the command already names,
 * so assistive technology skips them. */
export function TableKeys({ keys, className }: { keys: readonly string[]; className?: string | undefined }) {
  return <span className={className ?? styles.keys} aria-hidden="true">{keys.map((k) => <kbd key={k} className={styles.kbd}>{k}</kbd>)}</span>;
}

/** One step of the turn on the track. */
export interface TableStep {
  readonly id: string;
  readonly label: ReactNode;
  /** A key cap after the label. */
  readonly key?: string | undefined;
  readonly current?: boolean | undefined;
  /** Behind the current step this turn. */
  readonly passed?: boolean | undefined;
  /** Struck through: stepping passes over it. */
  readonly skipped?: boolean | undefined;
  readonly disabled?: boolean | undefined;
  readonly title?: string | undefined;
  /** Drawn under the label, such as a stop's dot. */
  readonly marker?: ReactNode;
  /** A step that toggles, such as a stop: its state for assistive tech;
   * `mixed` when only some of its parts are on. */
  readonly pressed?: boolean | 'mixed' | undefined;
  /** Its widest label, such as "Combat 2": the step keeps that room. */
  readonly room?: ReactNode;
  /** Its full name where the label is short, such as "End of combat". */
  readonly name?: string | undefined;
  /** The step's parts, shown over the track as one tray, such as combat's. */
  readonly parts?: readonly TableStep[] | undefined;
  /** Every part the step can show, such as combat's with first strike: the
   * track keeps the tray's room, so no step moves as it opens or grows. */
  readonly partsRoom?: readonly TableStep[] | undefined;
  /** The parts' group name; the label when it is a string. */
  readonly partsLabel?: string | undefined;
  /** A menu on the step, such as its stops: the step (or, while its parts
   * show, a ▾ after them) opens it instead of pressing. Spread
   * `useTableMenu().trigger` here with the trigger's name. */
  readonly menu?: TableStepMenu | undefined;
}

/** A step's menu trigger: `useTableMenu().trigger` and its name. */
export interface TableStepMenu {
  readonly label: string;
  readonly ref: ButtonRef;
  readonly 'aria-haspopup': 'menu';
  readonly 'aria-expanded': boolean;
  readonly onClick: (e: MouseEvent<HTMLButtonElement>) => void;
  readonly onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void;
}

/** The steps of the turn as buttons, the current one lifted. What a press
 * does is the host's (`onStep`); a step with parts shows them over the track
 * as one tray, named by `partsLabel` (or a string label), while the other
 * steps keep their places hidden under it. Each step keeps the room of its
 * widest label, bold or not, so the track never changes width. Given
 * `chip`, the collapsed track (≤80rem) shows the current step as that menu's
 * trigger, with a chevron, in place of the step itself. */
export function TableSteps({ label, steps, onStep, chip }: {
  label: string;
  steps: readonly TableStep[];
  onStep: (id: string) => void;
  chip?: TableStepMenu | undefined;
}) {
  const text = (x: TableStep) => <span className={styles.stepText}>
    <span>{x.label}</span><span className={styles.stepRoom} aria-hidden="true">{x.label}</span>
    {x.room != null && <span className={styles.stepRoom} aria-hidden="true">{x.room}</span>}
  </span>;
  const button = (x: TableStep) => {
    const { label: menuLabel, ...menu } = x.menu ?? { label: undefined };
    return (
      <button key={x.id} type="button" className={styles.step} disabled={x.disabled} title={x.title ?? menuLabel} aria-label={menuLabel ?? x.name}
        aria-current={x.current ? 'step' : undefined} aria-pressed={x.menu ? undefined : x.pressed} data-passed={x.passed || undefined}
        data-skipped={x.skipped || undefined} onClick={() => onStep(x.id)} {...menu}>
        {text(x)}{x.menu && <TableBarIcon name="down" className={styles.stepChevron} />}{x.key && <TableKeys keys={[x.key]} />}
        {x.marker != null && <span className={styles.marker} aria-hidden="true">{x.marker}</span>}
      </button>
    );
  };
  // A step's look without its controls: its place under a tray, or room.
  const shape = (x: TableStep) => <span key={x.id} className={styles.step}>
    {text(x)}{x.menu && <TableBarIcon name="down" className={styles.stepChevron} />}{x.key && <TableKeys keys={[x.key]} />}
  </span>;
  const more = (x: TableStep) => {
    if (!x.menu) return null;
    const { label: menuLabel, ...menu } = x.menu;
    return <button type="button" className={`${styles.step} ${styles.stepMore}`} aria-label={menuLabel} title={menuLabel} {...menu}>
      <TableBarIcon name="down" className={styles.stepChevron} />
    </button>;
  };
  const open = steps.find((x) => x.parts?.length);
  const trays = steps.filter((x) => (x.partsRoom ?? x.parts)?.length);
  return (
    <div className={styles.track} role="group" aria-label={label} data-open={open ? '' : undefined}>
      <div className={styles.trackRow} inert={!!open} aria-hidden={open ? true : undefined}>
        {steps.map((x) => x === open ? shape(x) : button(x))}
      </div>
      {chip && !open && (() => {
        const { label: chipLabel, ...trigger } = chip, now = steps.find((x) => x.current);
        // Named by the step it shows; the menu's name is its tooltip.
        return <button type="button" className={`${styles.step} ${styles.stepNow}`} title={chipLabel} {...trigger}>
          {now && text(now)}<TableBarIcon name="down" className={styles.stepChevron} />
        </button>;
      })()}
      {trays.map((x) => <div key={x.id} className={styles.trayBox}>
        <span className={`${styles.substeps} ${styles.trayRoom}`} aria-hidden="true">
          {(x.partsRoom ?? x.parts)!.map(shape)}{x.menu && <span className={`${styles.step} ${styles.stepMore}`}>
            <TableBarIcon name="down" className={styles.stepChevron} /></span>}
        </span>
        {x === open && <span className={styles.substeps} role="group"
          aria-label={x.partsLabel ?? (typeof x.label === 'string' ? x.label : undefined)}>{x.parts!.map(button)}{more(x)}</span>}
      </div>)}
    </div>
  );
}

/** The bar's one primary command, such as Next turn or Pass, with its keys.
 * `cue` pulses it once as it becomes the viewer's move (a colour change
 * under reduced motion); remount it to cue again. `tone` `warn` rings it,
 * such as while every stop holds. It hugs its words and, like the status
 * in its place, resizes from the last one's size (useBarFlow). */
export function TableBarPrimary({ keys, cue, tone, children, className, ref, ...props }: ComponentPropsWithoutRef<'button'> & {
  keys?: readonly string[] | undefined; ref?: ButtonRef; cue?: boolean | undefined; tone?: 'warn' | undefined;
}) {
  const box = useRef<HTMLButtonElement | null>(null);
  useBarFlow(box);
  const own = useCallback((element: HTMLButtonElement | null) => { box.current = element; ref?.(element); }, [ref]);
  return <button ref={own} type="button" className={`${styles.go} ${className ?? ''}`} data-cue={cue || undefined} data-tone={tone} {...props}>
    <span className={styles.goFrame} data-flow=""><span className={styles.goText}>{children}</span>{keys && <TableKeys keys={keys} />}</span>
  </button>;
}

/** The ▾ joined to the primary command's end, opening its options, such as
 * Pass's yields; menu triggers spread `useTableMenu().trigger` into it. */
export function TableBarPrimaryMore({ label, title, tone, className, ...props }: Omit<ComponentPropsWithoutRef<'button'>, 'children'> & {
  label: string; ref?: ButtonRef; tone?: 'warn' | undefined;
}) {
  return <button type="button" className={`${styles.go} ${styles.goMore} ${className ?? ''}`} data-tone={tone} data-flow-tail="" aria-label={label} title={title ?? label} {...props}>
    <TableBarIcon name="down" />
  </button>;
}

/** A small chip in the bar: a note on what the table did, with an optional
 * image, such as what was passed for the viewer. With `onClick` (or a menu
 * trigger spread in) it is a button; `warn` draws it amber. */
export function TableBarChip({ tone, media, children, className, ...props }: ComponentPropsWithoutRef<'button'> & {
  ref?: ButtonRef; tone?: 'warn' | undefined; media?: ReactNode;
}) {
  const content = <>{media != null && <span className={styles.chipMedia} aria-hidden="true">{media}</span>}{children}</>;
  return props.onClick
    ? <button type="button" className={`${styles.chip} ${className ?? ''}`} data-tone={tone} {...props}>{content}</button>
    : <span className={`${styles.chip} ${className ?? ''}`} data-tone={tone} role="status" title={props.title}
      aria-label={props['aria-label']}>{content}</span>;
}

/** In the primary command's place when there is nothing to press: what the
 * table waits on (`seat`: another seat, in its colour), or a state that
 * holds (`good`, such as passing until end of turn) with its own `action`.
 * `busy` adds a quiet ellipsis while it lasts. `shorter` holds the same
 * words shortened, tried in turn when they would overflow (never an
 * ellipsis); `title` keeps them whole and keys the choice. */
export function TableBarStatus({ tone, seat, busy, cue, title, action, shorter, children }: {
  tone?: 'good' | undefined;
  seat?: boolean | undefined;
  busy?: boolean | undefined;
  /** The viewer's move just began here: one pulse, as on the primary command. */
  cue?: boolean | undefined;
  title?: string | undefined;
  action?: ReactNode;
  shorter?: readonly ReactNode[] | undefined;
  children: ReactNode;
}) {
  const box = useRef<HTMLSpanElement | null>(null);
  useBarFlow(box);
  // A measuring pass (never painted) shows the words whole: overflowing, the
  // text's width is all the room it may have, and the first form within it wins.
  const [fit, setFit] = useState<{ key: string; form: number } | null>(null);
  const shortens = !!shorter?.length, key = title ?? '', probing = shortens && fit?.key !== key;
  const forms = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const text = box.current?.querySelector<HTMLElement>(`.${styles.statusText}`), widths = forms.current?.children;
    if (!probing || !text || !widths) return;
    const room = text.clientWidth + .5;
    // 0 the words whole, else 1 + the first shorter form that fits, else the shortest.
    const form = text.scrollWidth <= room ? 0 : [...widths].findIndex((form) => form.getBoundingClientRect().width <= room) + 1 || widths.length;
    setFit({ key, form });
  });
  // A new window or font measures again, as does the bar narrowing until the words overflow.
  useEffect(() => {
    const element = box.current, again = () => setFit(null);
    // Words without shorter forms leave no choice behind for the next that have them.
    if (!shortens || !element) return again();
    const watch = new ResizeObserver(() => {
      const text = element.querySelector<HTMLElement>(`.${styles.statusText}`);
      if (text && element.dataset['flowing'] === undefined && text.scrollWidth > text.clientWidth + .5) again();
    });
    watch.observe(element);
    void document.fonts?.ready.then(again);
    window.addEventListener('resize', again);
    return () => { watch.disconnect(); window.removeEventListener('resize', again); };
  }, [shortens]);
  const shown = !shortens || probing || !fit?.form ? children : shorter![Math.min(fit.form, shorter!.length) - 1];
  return <span ref={box} className={styles.status} role="status" title={title} data-tone={tone} data-seat={seat || undefined} data-busy={busy || undefined}
    data-cue={cue || undefined} data-probe={probing || undefined}>
    <span className={styles.statusFrame} data-flow=""><span className={styles.statusText}>{shown}</span>{action}</span>
    {probing && <span ref={forms} className={styles.statusForms} aria-hidden="true">{shorter!.map((form, i) => <span key={i}>{form}</span>)}</span>}
  </span>;
}

/** A square tool button with a glyph: a bar icon's name, or the host's own
 * 16×16 glyph. `label` names it; `title` defaults to it. Menu triggers
 * spread `useTableMenu().trigger` into it. */
export function TableBarButton({ icon, label, title, badge, className, ...props }: Omit<ComponentPropsWithoutRef<'button'>, 'children'> & {
  ref?: ButtonRef;
  icon: TableBarIconName | ReactNode;
  label: string;
  /** A small count over the glyph; the label should say it too. */
  badge?: ReactNode;
}) {
  return <button type="button" className={`${styles.icon32} ${className ?? ''}`} aria-label={label} title={title ?? label} {...props}>
    {typeof icon === 'string' && icon in ICONS ? <TableBarIcon name={icon as TableBarIconName} /> : icon}
    {badge != null && <span className={styles.badge} aria-hidden="true">{badge}</span>}
  </button>;
}
