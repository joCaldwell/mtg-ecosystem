import { useCallback, useEffect, useRef, useState } from 'react';
import { seatHandle } from '../../presentation/live-printings.ts';
import { TABLE_PHRASES, type Company, type TablePhrase, type TableSignal } from './company.ts';
import { playMoveTone } from './your-move.ts';

/** How long a phrase or nudge bubble stays on a seat. */
const BUBBLE_MS = 5_000;
/** Per-seat rate limits mirrored from the site so buttons reflect readiness. */
const PHRASE_GAP_MS = 3_000;
const PHRASE_WINDOW_MS = 60_000;
const PHRASE_MAX = 10;
const NUDGE_GAP_MS = 60_000;

const SIGNAL_TEXT: Record<TableSignal, string> = {
  ...Object.fromEntries(TABLE_PHRASES) as Record<TablePhrase, string>,
  nudge: 'Nudge',
};

export interface SeatBubble { readonly id: string; readonly text: string }
export interface TableNudge {
  readonly send: () => void;
  readonly busy: boolean;
  readonly cooldownUntil: number;
}
export interface TableSignalsState {
  readonly bubbles: ReadonlyMap<string, SeatBubble>;
  readonly announcement: { readonly id: string; readonly text: string } | null;
  readonly nudge: TableNudge | undefined;
  readonly canSpeak: boolean;
  readonly phraseReady: boolean;
  readonly speak: (phrase: TablePhrase) => void;
}

/** Tracks transient seat bubbles, live-region announcements, nudge tones and
 * client-side cooldowns for shared games. */
export function useTableSignals({ company, viewer, moveSound, seatName }: {
  readonly company: Company | undefined;
  readonly viewer: number;
  readonly moveSound: boolean;
  readonly seatName: (seat: number) => string;
}): TableSignalsState {
  const [bubbles, setBubbles] = useState<ReadonlyMap<string, SeatBubble>>(() => new Map());
  const [announcement, setAnnouncement] = useState<{ readonly id: string; readonly text: string } | null>(null);
  const [nudgeBusy, setNudgeBusy] = useState(false);
  const [nudgeUntil, setNudgeUntil] = useState(0);
  const [phraseTimes, setPhraseTimes] = useState<readonly number[]>([]);
  const [now, setNow] = useState(Date.now);

  const localSeen = useRef(new Set<string>());
  const seen = company?.seen ?? localSeen.current;
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const localSeq = useRef(0);
  const mounted = useRef(true);
  const soundOn = useRef(moveSound);
  soundOn.current = moveSound;
  const nameOf = useRef(seatName);
  nameOf.current = seatName;

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      for (const timer of timers.current.values()) clearTimeout(timer);
      timers.current.clear();
    };
  }, []);

  const hideBubble = useCallback((seat: number, id: string) => {
    const key = seatHandle(seat);
    if (!mounted.current) return;
    setBubbles((prev) => {
      if (prev.get(key)?.id !== id) return prev;
      const timer = timers.current.get(key);
      if (timer) { clearTimeout(timer); timers.current.delete(key); }
      const next = new Map(prev);
      next.delete(key);
      return next;
    });
  }, []);

  const showBubble = useCallback((seat: number, id: string, say: TableSignal) => {
    const key = seatHandle(seat), text = SIGNAL_TEXT[say];
    const prior = timers.current.get(key);
    if (prior) clearTimeout(prior);
    setBubbles((prev) => {
      const next = new Map(prev);
      next.set(key, { id, text });
      return next;
    });
    setAnnouncement({ id, text: `${nameOf.current(seat)}: ${text}` });
    timers.current.set(key, setTimeout(() => {
      timers.current.delete(key);
      hideBubble(seat, id);
    }, BUBBLE_MS));
  }, [hideBubble]);

  // Consume each incoming signal ID once: play the move tone on a nudge (if sound is on)
  // and show the bubble at the sender's seat.
  useEffect(() => {
    const list = company?.signals;
    if (!list?.length) return;
    let nudged = false;
    for (const item of list) {
      if (seen.has(item.id)) continue;
      seen.add(item.id);
      if (item.say === 'nudge') nudged = true;
      showBubble(item.seat, `s:${item.id}`, item.say);
    }
    if (nudged && soundOn.current) playMoveTone();
  }, [company?.signals, seen, showBubble]);

  // Re-evaluate readiness when phrase cooldown, nudge cooldown or the post-game window expires.
  const recentPhrases = phraseTimes.filter((ts) => now - ts < PHRASE_WINDOW_MS);
  const lastPhrase = recentPhrases.at(-1);
  const phraseWaitUntil = Math.max(
    lastPhrase !== undefined ? lastPhrase + PHRASE_GAP_MS : 0,
    recentPhrases.length >= PHRASE_MAX ? recentPhrases[0]! + PHRASE_WINDOW_MS : 0,
  );
  const nextTickAt = [phraseWaitUntil, nudgeUntil, company?.sayUntil ?? 0].filter((at) => at > now).sort((a, b) => a - b)[0];
  useEffect(() => {
    if (nextTickAt === undefined) return;
    const timer = setTimeout(() => setNow(Date.now()), Math.max(0, nextTickAt - Date.now()) + 10);
    return () => clearTimeout(timer);
  }, [nextTickAt]);

  const canSpeak = !!company?.say && (company.sayUntil === undefined || now < company.sayUntil);
  const phraseReady = canSpeak && now >= phraseWaitUntil;

  const sendNudge = useCallback(() => {
    if (!company?.nudge || nudgeBusy || Date.now() < nudgeUntil) return;
    const at = Date.now();
    setNudgeBusy(true);
    setNudgeUntil(at + NUDGE_GAP_MS);
    setNow(at);
    void company.nudge().finally(() => { if (mounted.current) setNudgeBusy(false); });
  }, [company?.nudge, nudgeBusy, nudgeUntil]);

  const speak = useCallback((phrase: TablePhrase) => {
    if (!company?.say) return;
    const at = Date.now();
    if (company.sayUntil !== undefined && at >= company.sayUntil) return;
    const recent = phraseTimes.filter((ts) => at - ts < PHRASE_WINDOW_MS);
    if (recent.length >= PHRASE_MAX || (recent.length > 0 && at - recent.at(-1)! < PHRASE_GAP_MS)) return;
    const id = `l:${++localSeq.current}`;
    setPhraseTimes([...recent, at]);
    setNow(at);
    showBubble(viewer, id, phrase);
    void company.say(phrase).then((ok) => { if (!ok) hideBubble(viewer, id); }, () => hideBubble(viewer, id));
  }, [company?.say, company?.sayUntil, phraseTimes, viewer, showBubble, hideBubble]);

  const nudge: TableNudge | undefined = company?.nudge ? { send: sendNudge, busy: nudgeBusy, cooldownUntil: nudgeUntil } : undefined;
  return { bubbles, announcement, nudge, canSpeak, phraseReady, speak };
}
