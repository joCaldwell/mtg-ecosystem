import { useEffect, useMemo, useRef, useState } from "react";
import { GameSurface, PlayTable, TablePrompt } from "@multiverse/game-ui";
import type { DeckState, PlaytestAction, PlaytestView, Zone } from "../../api/client.ts";
import { faceOf } from "../../domain/table.ts";
import { Banner, Button, Dialog, Segmented, TextField, useHotkeys, useLocalStorage, useToast } from "../../ui/index.ts";
import { HotkeySheet } from "./HotkeySheet.tsx";
import { NewGameDialog } from "./NewGameDialog.tsx";
import { playtestActions, type Destination } from "./playAdapter.ts";
import { buildModel, cardMaker, type ModelOptions } from "./playModel.ts";
import { PlaytestHeader } from "./PlaytestHeader.tsx";
import { PlaytestNotes } from "./PlaytestNotes.tsx";
import { ProliferateDialog } from "./ProliferateDialog.tsx";
import { RandomNumberDialog, type Roll } from "./RandomNumberDialog.tsx";
import { SessionControls, type TableSettings } from "./SessionControls.tsx";
import { TokenDialog } from "./TokenDialog.tsx";
import type { PlaytestController } from "./usePlaytest.ts";
import { ZoneViewer } from "./ZoneViewer.tsx";
import styles from "./PlaytestTable.module.css";

/** How long a drawn card keeps its arrival mark. */
const DRAWN_MARK_MS = 3000;
const DEFAULT_SETTINGS: TableSettings = { textCards: false, activation: "click" };
type Build = (latest: PlaytestView) => PlaytestAction | null;
type Dialogs = "restart" | "token" | "draw" | "roll" | "proliferate" | "hotkeys" | null;

function decodeSettings(raw: string | null): TableSettings {
  try {
    const value = raw ? JSON.parse(raw) as Partial<TableSettings> : {};
    return { textCards: value.textCards === true, activation: value.activation === "double" ? "double" : "click" };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export function PlaytestTable({ controller: c, deck, onDeckReload }: {
  controller: PlaytestController;
  deck: DeckState;
  onDeckReload: () => void;
}) {
  const v = c.view!, s = v.session, f = s.frame, playing = f.opening.stage === "playing";
  const busy = c.pending > 0;
  const [dialog, setDialog] = useState<Dialogs>(null),
    [rolls, setRolls] = useState<Roll[]>([]),
    [drawCount, setDrawCount] = useState("3"),
    [notes, setNotes] = useState(false),
    [alternate, setAlternate] = useState(false),
    [drawn, setDrawn] = useState<string[]>([]);
  const [settings, setSettings] = useLocalStorage("playtest.table", decodeSettings, (x) => JSON.stringify(x));
  const hovered = useRef<string | null>(null);
  const { toast, dismiss } = useToast();
  const latest = useRef(v);
  latest.current = v;

  // The frame a draw produced while its toast still offers Undo.
  const drawToast = useRef<string | null>(null);
  // Edits queue behind any save in flight (such as a selection) and apply to
  // the latest table, so a control never looks enabled and drops the edit.
  const act = (action: PlaytestAction | Build) => {
    void perform(action);
  };
  async function perform(action: PlaytestAction | Build) {
    const before = latest.current.session.frame;
    if (typeof action === "function") { await c.act(action); return; }
    if (action.type === "undo") drawToast.current = null;
    const next = await c.act(action);
    if (!next) return;
    const after = next.session.frame;
    if (action.type === "draw") {
      const ids = after.zones.hand.filter((id) => !before.zones.hand.includes(id));
      if (!ids.length) return;
      setDrawn(ids);
      const only = after.objects[ids[0]];
      drawToast.current = JSON.stringify(after);
      toast(ids.length === 1
        ? `Drew ${faceOf(next.session.cards[only.oracle_id], only.face).name}.`
        : `Drew ${ids.length} cards.`, {
        action: { label: "Undo", kbd: "Z", onAction: () => {
          // Only while the table is still exactly what the draw left.
          if (drawToast.current === JSON.stringify(latest.current.session.frame)) act({ type: "undo" });
        } },
      });
    } else if (action.type === "undo") {
      const returned = before.zones.hand.filter((id) => !after.zones.hand.includes(id));
      const draw = returned.length > 0 &&
        returned.every((id) => after.zones.library.includes(id)) &&
        after.zones.library.length - before.zones.library.length === returned.length &&
        after.zones.hand.length === before.zones.hand.length - returned.length;
      toast(draw ? "Undid draw." : "Undone.");
    }
  }
  // Any other change to the table retires the draw's Undo offer.
  const frameKey = JSON.stringify(f);
  useEffect(() => {
    if (drawToast.current && drawToast.current !== frameKey) {
      drawToast.current = null;
      dismiss();
    }
  }, [frameKey, dismiss]);
  useEffect(() => {
    if (!drawn.length) return;
    const timer = setTimeout(() => setDrawn([]), DRAWN_MARK_MS);
    return () => clearTimeout(timer);
  }, [drawn]);

  // Shift shows the other face in the preview.
  useEffect(() => {
    const track = (e: KeyboardEvent) => setAlternate(e.shiftKey);
    const reset = () => setAlternate(false);
    addEventListener("keydown", track);
    addEventListener("keyup", track);
    addEventListener("blur", reset);
    return () => {
      removeEventListener("keydown", track);
      removeEventListener("keyup", track);
      removeEventListener("blur", reset);
    };
  }, []);

  const selectedIds = c.ui.selected.filter((id) => !!f.objects[id]);
  const selected = useMemo(() => new Set(selectedIds), [selectedIds.join(" ")]); // eslint-disable-line react-hooks/exhaustive-deps
  const pinned = c.ui.pinned && f.objects[c.ui.pinned] ? c.ui.pinned : null;
  const options: ModelOptions = { playing, drawn, bottomRequired: v.computed.bottom_required };
  const model = useMemo(() => buildModel(v, options), [v, playing, drawn]); // eslint-disable-line react-hooks/exhaustive-deps
  const card = useMemo(() => cardMaker(v, options), [v, playing, drawn]); // eslint-disable-line react-hooks/exhaustive-deps
  const openViewer = (zone: Zone) => c.editUi({ viewer: c.ui.viewer === zone ? null : zone });
  const play = playtestActions(v, act, openViewer);

  const setSelection = (ids: Iterable<string>) => {
    const list = [...ids];
    c.editUi({ selected: list, pinned: list.length === 1 ? list[0] : list.includes(pinned ?? "") ? pinned : null });
  };
  /** Card hotkeys act on the card under the pointer, otherwise the selection. */
  const targets = () => {
    const hover = hovered.current;
    return hover && f.objects[hover] ? [hover] : selectedIds;
  };
  const onTargets = (run: (ids: string[]) => void) => () => {
    const ids = targets();
    if (ids.length) run(ids);
  };
  const moveKey = (to: Destination) => onTargets((ids) => play.moveTo(ids, to));
  const undo = () => v.computed.can_undo && act({ type: "undo" });
  const redo = () => v.computed.can_redo && act({ type: "redo" });
  useHotkeys({
    t: onTargets(play.toggleTap),
    f: onTargets(play.flip),
    h: moveKey("hand"),
    b: moveKey("battlefield"),
    g: moveKey("graveyard"),
    e: moveKey("exile"),
    c: moveKey("command"),
    l: moveKey("library"),
    "shift+l": moveKey("library-bottom"),
    x: onTargets(play.tokenCopy),
    "+": onTargets((ids) => play.stepCounter(ids, 1)),
    "=": onTargets((ids) => play.stepCounter(ids, 1)),
    "-": onTargets((ids) => play.stepCounter(ids, -1)),
    d: () => playing && act({ type: "draw", count: 1 }),
    "shift+d": () => playing && setDialog("draw"),
    n: () => playing && act({ type: "next-turn" }),
    u: () => playing && act({ type: "untap-all" }),
    "mod+s": (e) => {
      e.preventDefault();
      if (playing) act({ type: "shuffle" });
    },
    "shift+n": () => setDialog("restart"),
    r: () => setDialog("roll"),
    "?": () => setDialog("hotkeys"),
    z: undo,
    "shift+z": redo,
    "mod+z": (e) => { e.preventDefault(); undo(); },
    "mod+shift+z": (e) => { e.preventDefault(); redo(); },
    escape: () => (c.ui.viewer ? c.editUi({ viewer: null }) : setSelection([])),
  });

  const required = v.computed.bottom_required;
  const prompt = !playing && (
    <TablePrompt className={styles.prompt} aria-label="Opening hand">
      <div className={styles.openingStatus}>
        <h2>{f.opening.mode === "practice" ? "Practice hand" : f.opening.mulligans === 0 ? "Opening hand" : `Mulligan ${f.opening.mulligans}`}</h2>
        <span>
          {f.opening.mode === "practice" ? "Unlimited redraws"
            : f.opening.mulligans === 0 ? "First mulligan is free"
              : required ? `Click cards to bottom: ${f.opening.bottom.length} of ${required}` : "Free mulligan"}
        </span>
      </div>
      <div className={styles.openingActions}>
        <Segmented label="Mulligan mode" value={f.opening.mode} onChange={(mode) => act({ type: "mode", mode })}
          options={[{ value: "commander", label: "Commander" }, { value: "practice", label: "Practice" }]} />
        <Button disabled={busy || !v.computed.can_mulligan} onClick={() => act({ type: "mulligan" })}>
          {f.opening.mode === "practice" ? "Redraw seven" : "Mulligan"}
        </Button>
        <Button variant="primary" disabled={busy || !v.computed.can_keep}
          title={v.computed.can_keep ? undefined : `Choose ${required - f.opening.bottom.length} more to bottom`}
          onClick={() => act({ type: "keep" })}>Keep hand</Button>
      </div>
    </TablePrompt>
  );

  const viewer = c.ui.viewer;
  return (
    <GameSurface className={styles.page}>
      <PlaytestHeader deckId={s.deck_id} title={s.deck_name}
        status={<span className={styles.turn}>{playing ? `Turn ${f.turn}` : "Opening hand"}</span>}
        actions={
          <SessionControls view={v} busy={busy} status={c.status} settings={settings} notesOpen={notes}
            onAction={act} onSettings={setSettings}
            onDrawSeveral={() => setDialog("draw")} onCreateToken={() => setDialog("token")}
            onProliferate={() => setDialog("proliferate")} onRandomNumber={() => setDialog("roll")}
            onRestart={() => setDialog("restart")} onNotes={() => setNotes(!notes)} onHotkeys={() => setDialog("hotkeys")} />
        } />
      {deck.deck.revision !== s.deck_revision && (
        <Banner tone="warn">
          Your saved deck changed after this test began. Continue this test or start a new one with the saved deck.
        </Banner>
      )}
      {c.error && (
        <Banner tone="error">
          {c.error}
          <Button size="sm" onClick={() => void c.retrySave()} disabled={busy}>Retry session save</Button>
          <Button size="sm" onClick={() => void c.reload()} disabled={busy}>Reload saved table</Button>
        </Banner>
      )}
      <div className={styles.area}>
        <PlayTable
          label="Playtest table"
          model={model}
          adapter={play.adapter}
          settings={settings}
          selected={selected}
          onSelectionChange={setSelection}
          onHoverChange={(id) => { hovered.current = id; }}
          alternate={alternate}
          prompt={prompt}
          controls={playing && (
            <div className={styles.turnControls} role="group" aria-label="Turn">
              <Button variant="primary" kbd="D" disabled={busy || !v.computed.counts.library}
                onClick={() => act({ type: "draw", count: 1 })}>Draw</Button>
              <Button kbd="N" disabled={busy} title="Untap and advance the turn; draw separately"
                onClick={() => act({ type: "next-turn" })}>Next turn</Button>
              <Button kbd="U" disabled={busy} onClick={() => act({ type: "untap-all" })}>Untap all</Button>
            </div>
          )}
          overlayAnchor={viewer}
          overlay={viewer && (
            <ZoneViewer key={viewer} zone={viewer} order={f.zones[viewer]} card={card} selected={selectedIds} playing={playing}
              onSelect={setSelection} onMove={(ids, to, index) => play.moveTo(ids, to, undefined, index)}
              onClose={() => c.editUi({ viewer: null })} />
          )}
          drawer={{
            open: notes,
            title: "Notes",
            onClose: () => setNotes(false),
            content: <PlaytestNotes controller={c} deck={deck} objectId={pinned} onDeckReload={onDeckReload} />,
          }}
        />
      </div>
      {dialog === "draw" && (
        <Dialog title="Draw cards" onClose={() => setDialog(null)} footer={
          <Button variant="primary"
            disabled={busy || !playing || !Number.isInteger(Number(drawCount)) || Number(drawCount) < 1 || Number(drawCount) > 1000}
            onClick={() => { act({ type: "draw", count: Number(drawCount) }); setDialog(null); }}>Draw cards</Button>
        }>
          <label className={styles.drawField}>
            Number of cards
            <TextField data-autofocus type="number" min={1} max={1000} aria-label="Number of cards to draw"
              value={drawCount} onChange={(e) => setDrawCount(e.target.value)} />
          </label>
        </Dialog>
      )}
      {dialog === "restart" && (
        <NewGameDialog deckName={s.deck_name} commanders={deck.cards.filter((x) => x.role === "commander" && !x.maybe)}
          initialMode={f.opening.mode} replaces="table" keepsDraft={!!c.ui.draft.text} busy={busy}
          onStart={(mode) => { setDialog(null); void c.start(mode, true); }} onClose={() => setDialog(null)} />
      )}
      {dialog === "roll" && (
        <RandomNumberDialog rolls={rolls} onRoll={(roll) => setRolls((previous) => [roll, ...previous].slice(0, 6))}
          onClose={() => setDialog(null)} />
      )}
      {dialog === "token" && (
        <TokenDialog onClose={() => setDialog(null)} onCreate={(oracle_id) => { setDialog(null); act({ type: "token", oracle_id }); }} />
      )}
      {dialog === "proliferate" && (
        <ProliferateDialog view={v} onClose={() => setDialog(null)} onApply={(action) => { setDialog(null); act(action); }} />
      )}
      {dialog === "hotkeys" && <HotkeySheet onClose={() => setDialog(null)} />}
    </GameSurface>
  );
}
