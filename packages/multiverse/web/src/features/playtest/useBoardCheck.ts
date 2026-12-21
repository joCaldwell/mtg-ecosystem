import { useEffect, useMemo, useRef, useState } from "react";
import { ApiError, api, errorWords, type BoardAdmission, type BoardStart, type KnownToken, type PlaytestView, type TokenPrinting } from "../../api/client.ts";
import { usePlayable } from "../../api/usePlayable.ts";
import { fixRow, type FixRow } from "./boardFixes.ts";
import { tokenIds, type BoardChoices } from "./boardStart.ts";

/** Edits in a row, such as a held counter button, ask the server once. */
const SETTLE_MS = 150;
const NO_TOKENS: Readonly<Record<string, KnownToken>> = {};

/** The board's tokens as the catalog knows them, their makers in the order
 * worth sending: on this board, then playable now, then the rest. Null until read. */
export function useBoardTokens(view: PlaytestView, printings: ReadonlyMap<string, readonly TokenPrinting[]>) {
  const playable = usePlayable();
  const key = tokenIds(view.session.frame).join(",");
  const [read, setRead] = useState<{ key: string; tokens: Readonly<Record<string, KnownToken>> }>({ key: "", tokens: NO_TOKENS });
  const [failed, setFailed] = useState<string | null>(null), [tries, setTries] = useState(0);
  useEffect(() => {
    setFailed(null);
    if (!key) return setRead({ key, tokens: NO_TOKENS });
    const controller = new AbortController();
    api.knownTokens(key.split(","), controller.signal).then(({ tokens }) => setRead({ key, tokens }),
      (error) => { if (!controller.signal.aborted) { errorWords(error); setFailed("Couldn't read this table's tokens."); } });
    return () => controller.abort();
  }, [key, tries]);
  const tokens = useMemo(() => {
    if (read.key !== key) return null;
    const here = (id: string) => [...printings].filter(([, made]) => made.some((token) => token.oracle_id === id)).map(([maker]) => maker).sort();
    return Object.fromEntries(Object.entries(read.tokens).map(([id, token]) => [id, { ...token, makers: [...new Set([...here(id), ...token.makers.filter((maker) => playable?.has(maker)), ...token.makers])] }]));
  }, [read, key, printings, playable]);
  return { tokens, failed, retry: () => setTries((n) => n + 1) };
}

export interface BoardCheck {
  /** The board and server asked about, null while there is no question. */
  key: string | null;
  /** The last answer's rows: they stay while the next check runs. */
  rows: readonly FixRow[];
  /** The last answer, null before the first or after a failed check. */
  admission: BoardAdmission | null;
  failed: string | null;
  /** The answer is not about the board as it is now. */
  checking: boolean;
  retry: () => void;
  /** What a launch of the board `key` answered, shown as a check's answer is
   * unless the board changed since. */
  answer: (key: string | null, admission: BoardAdmission) => void;
}
/** Asks the engine about the board, again whenever it changes: a newer board
 * drops the older question. No board or server, no question. */
export function useBoardCheck(board: BoardStart | null, server: string | undefined | null, view: PlaytestView, choices: BoardChoices): BoardCheck {
  const [tries, setTries] = useState(0);
  const key = useMemo(() => board && server !== null ? JSON.stringify([tries, server ?? null, board]) : null, [board, server, tries]);
  const [last, setLast] = useState<{ key: string | null; admission: BoardAdmission | null; failed: string | null }>({ key: null, admission: null, failed: null });
  const latest = useRef({ key, board, server });
  latest.current = { key, board, server };
  const asked = useRef(false);
  const settle = (key: string, admission: BoardAdmission) => setLast({ key, admission, failed: null });
  // Read from the table as it is while the answer holds: an edit the board
  // doesn't show, such as one keyword of two cleared, still changes the fix.
  const held = useRef<readonly FixRow[]>([]), current = key !== null && last.key === key;
  const rows = useMemo(() => {
    if (current) held.current = last.admission?.state === "refused" ? [...new Map(last.admission.refusals.map((refusal) => fixRow(view, choices, refusal)).map((row) => [row.key, row])).values()] : [];
    return held.current;
  }, [current, last.admission, view, choices]);
  useEffect(() => {
    if (key === null) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      asked.current = true;
      api.checkBoard(latest.current.board!, latest.current.server ?? undefined, controller.signal).then(
        ({ admission }) => { if (!controller.signal.aborted) settle(key, admission); },
        (error) => {
          if (controller.signal.aborted) return;
          const words = errorWords(error), refused = error instanceof ApiError && error.status >= 400 && error.status < 500;
          setLast({ key, admission: null, failed: refused ? words : "Couldn't check this table. Check your connection and try again." });
        });
    }, asked.current ? SETTLE_MS : 0);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [key]);
  return { key, rows, admission: last.admission, failed: last.failed, checking: key !== null && last.key !== key,
    retry: () => setTries((n) => n + 1), answer: (asked, admission) => { if (asked !== null && asked === latest.current.key) settle(asked, admission); } };
}
