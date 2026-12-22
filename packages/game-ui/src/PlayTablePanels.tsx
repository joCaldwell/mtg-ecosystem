import type { CSSProperties, ReactNode, RefObject } from 'react';
import type { PlayAdapter, PlayMenuItem, PlayMenuTarget } from './play-adapter.ts';
import type { PlayTipAt } from './play-context.ts';
import type { PlayEffect } from './play-effect-model.ts';
import type { PlayCard, PlayDrawer, PlayTableModel, PlayZone } from './play-model.ts';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { PlayEffectTip } from './PlayEffects.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import { PlayPreview, type PreviewDock } from './PlayPreview.tsx';
import { PlayRevealNotice, type PlayReveal } from './PlayRevealNotice.tsx';
import { PlayRollNotice, type PlayRollOutcome } from './PlayRollNotice.tsx';
import { PlayStack, PlayStackArrows, type PlayStackDot, type PlayStackOrder } from './PlayStack.tsx';
import { TableDice } from './TableThrow.tsx';
import { withPanels, type MenuState } from './use-play-table.ts';
import styles from './PlayTable.module.css';

export function PlayTableNotices({ layout, rollNotice, revealNotice, turn, overlay, rollAnchor, rollSeat, landedDiceId, setLandedDiceId, rollAnnouncement, announceRoll, setRevealRoom }: {
  layout: RefObject<HTMLDivElement | null>;
  rollNotice: { outcome: PlayRollOutcome; early: boolean; clear?: boolean; onLand?: (id: number) => void; onDone: (id: number) => void } | null | undefined;
  revealNotice: { reveal: PlayReveal; onDone: (id: number) => void } | null | undefined;
  turn: unknown;
  overlay: ReactNode;
  rollAnchor: string | null;
  rollSeat: string | undefined;
  landedDiceId: number | null;
  setLandedDiceId: (id: number) => void;
  rollAnnouncement: { id: number | string; message: string } | null;
  announceRoll: (id: number | string, message: string) => void;
  setRevealRoom: (room: number) => void;
}) {
  return <>
    {rollNotice !== undefined && <TableDice result={rollNotice?.outcome} landedId={landedDiceId} turn={turn}
      onLand={(id) => {
        setLandedDiceId(id);
        if (rollNotice?.outcome.id === id) rollNotice.onLand?.(id);
      }}
      onClear={(id) => { if (rollNotice?.outcome.id === id) rollNotice.onDone(id); }} />}
    {rollNotice && <PlayRollNotice key={rollNotice.outcome.id} frame={layout} outcome={rollNotice.outcome}
      anchor={rollAnchor} dockSeat={rollSeat} early={rollNotice.early} clear={rollNotice.clear} announce={announceRoll}
      diceLanded={landedDiceId === rollNotice.outcome.id} onLand={rollNotice.onLand} onDone={rollNotice.onDone} />}
    {/* A reveal waits for a roll, and for an open zone chooser it would cover. */}
    {revealNotice && !rollNotice && !overlay && <PlayRevealNotice key={revealNotice.reveal.id} frame={layout} reveal={revealNotice.reveal}
      announce={announceRoll} onDone={revealNotice.onDone} onRoom={setRevealRoom} />}
    {(rollNotice !== undefined || revealNotice !== undefined) && <div className={styles.rollAnnouncement} role="status" aria-live="polite" aria-atomic="true">
      {rollAnnouncement && <span key={rollAnnouncement.id}>{rollAnnouncement.message}</span>}
    </div>}
  </>;
}

export function PlayTableDrawer({ root, asideRef, aside, opened, listed, listId, fitHand, opening, stackOrder, stackDots, stackAction, pointed, setPointed, closeList }: {
  root: RefObject<HTMLDivElement | null>;
  asideRef: RefObject<HTMLElement | null>;
  aside: boolean;
  opened: PlayDrawer | null;
  listed: PlayZone | null;
  listId: string;
  fitHand: number | null;
  opening: boolean;
  stackOrder: PlayStackOrder | null | undefined;
  stackDots: readonly PlayStackDot[] | null | undefined;
  stackAction: ReactNode;
  pointed: string | null;
  setPointed: (id: string | null) => void;
  closeList: () => void;
}) {
  return <>
    {aside && <aside ref={asideRef} id={opened?.id} className={styles.drawer} aria-label={opened ? opened.title : 'Stack'}
      data-bare={!opened || opened.bare || undefined}
      // In play it ends with the felt, over the hand's shelf (as .handRow sizes it).
      style={fitHand !== null && !opening ? { '--game-felt-end': `calc(${fitHand}px * 1.396 + 1.75rem)` } as CSSProperties : undefined}>
      {listed && <PlayStack id={listId} zone={listed} order={stackOrder} dots={stackDots} shares={!!opened} onPoint={setPointed} action={<>
        {stackAction}
        <button type="button" className={`${styles.close} ${styles.stackClose}`} aria-label="Close stack" onClick={closeList}><PlayIcon name="close" /></button>
      </>} />}
      {opened && !opened.bare && <header className={styles.drawerHead}>
        <h2>{opened.title}</h2>
        <button type="button" className={styles.close} aria-label={`Close ${opened.title}`} onClick={opened.onClose}><PlayIcon name="close" /></button>
      </header>}
      {opened && <div className={styles.drawerBody} data-fill={opened.fill || undefined}>{opened.content}</div>}
    </aside>}
    {listed && <PlayStackArrows table={root} source={asideRef} cards={listed.cards} shown={[listed.cards.at(-1)?.id, pointed]} />}
  </>;
}

export function PlayTablePopups({ tip, tipEffects, tipRef, tipBox, live, covered, dock, overlayPlacement, onOverlayDismiss, dragging, menu, menuLabel, menuItems, pendingCounters, openCounters, refocus, setMenu, counters, counterCard, setCounters, adapter, model, alternate, hold, setFrameHeight }: {
  tip: { at: PlayTipAt; element: HTMLElement } | null;
  tipEffects: readonly PlayEffect[] | null;
  tipRef: RefObject<HTMLDivElement | null>;
  tipBox: CSSProperties | null;
  live: PlayCard | null;
  covered: number | undefined;
  dock: PreviewDock | null;
  overlayPlacement: 'pile' | 'dock' | 'popover' | 'card';
  onOverlayDismiss: (() => void) | undefined;
  dragging: readonly string[] | null;
  menu: MenuState | null;
  menuLabel: string;
  menuItems: readonly PlayMenuItem[];
  pendingCounters: RefObject<PlayMenuTarget | null>;
  openCounters: (id: string, element: HTMLElement, all?: readonly string[]) => void;
  refocus: RefObject<string | null>;
  setMenu: (menu: MenuState | null) => void;
  counters: { id: string; ids: readonly string[]; element: HTMLElement } | null;
  counterCard: PlayCard | undefined;
  setCounters: (counters: { id: string; ids: readonly string[]; element: HTMLElement } | null) => void;
  adapter: PlayAdapter;
  model: PlayTableModel;
  alternate: boolean;
  hold: (held: boolean) => void;
  setFrameHeight: (fn: (prev: { id: string; height: number } | null) => { id: string; height: number } | null) => void;
}) {
  return <>
    {tip && tipEffects && <div ref={tipRef} className={styles.tip} style={tipBox ?? { opacity: 0 }}><PlayEffectTip effects={tipEffects} cards={'cards' in tip.at ? tip.at.cards : []} /></div>}
    {live && dock && (overlayPlacement !== 'card' || !onOverlayDismiss) && !dragging && !menu && !counters && <PlayPreview key={live.id} card={live} covered={covered} dock={dock} alternate={alternate}
      effects={model.effects} offers={adapter.candidate?.(live.id)?.offers} onHold={hold}
      onMeasure={(height) => setFrameHeight((prev) => prev?.id === live.id && prev.height === height ? prev : { id: live.id, height })} />}
    {menu && menuItems.length > 0 && <PlayMenu key={`${menu.target.id}:${menu.x}:${menu.y}`} label={menuLabel}
      items={withPanels(menuItems, (ids) => { pendingCounters.current = { ...menu.target, ids: ids ?? menu.target.ids }; })}
      x={menu.x} y={menu.y} beside={menu.beside} returnFocus={menu.element} onClose={(inside) => {
        const target = pendingCounters.current;
        pendingCounters.current = null;
        // The panel opens once the menu has handed focus back to the card.
        if (target) openCounters(target.id, menu.element, target.ids);
        else if (inside && !menu.pile) refocus.current = menu.target.id;
        setMenu(null);
      }} />}
    {counters && counterCard && adapter.counterKinds && <PlayCounterPanel key={counters.id}
      title={counters.ids.length > 1 ? `${counters.ids.length} selected: counters` : `${counterCard.face.name}: counters`}
      anchor={counters.element} rows={adapter.counterKinds(counters.id)} suggestions={adapter.otherCounters}
      onStep={adapter.adjustCounter && ((key, delta) => adapter.adjustCounter!(counters.ids, key, delta))}
      onOther={adapter.adjustCounter && ((name) => adapter.adjustCounter!(counters.ids, name, 1))}
      onClose={() => setCounters(null)} />}
  </>;
}
