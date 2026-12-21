import { useEffect, useRef, useState } from 'react';
import { moveTitle } from '../../presentation/your-move.ts';

/** While the viewer has a move and the tab is hidden, the title says so;
 * it is restored when the tab shows again or the move is gone. Only a change
 * of either runs this, never a re-render, so the title never flickers. */
export function useMoveTitle(move: boolean): void {
  useEffect(() => {
    if (!move || typeof document === 'undefined') return;
    const doc = document;
    const apply = (on: boolean) => {
      const next = moveTitle(doc.title, on, doc.hidden);
      if (next !== doc.title) doc.title = next;
    };
    const sync = () => apply(true);
    sync();
    doc.addEventListener('visibilitychange', sync);
    return () => { doc.removeEventListener('visibilitychange', sync); apply(false); };
  }, [move]);
}

/** A short, quiet two-note tone made in code; no audio file. Silent where
 * the browser has no Web Audio or has not allowed sound yet. */
let audio: AudioContext | null = null;
export function playMoveTone(): void {
  try {
    const Context = globalThis.AudioContext ?? (globalThis as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    audio ??= new Context();
    if (audio.state === 'suspended') void audio.resume().catch(() => {});
    const now = audio.currentTime;
    const gain = audio.createGain();
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(0.05, now + 0.02);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.32);
    gain.connect(audio.destination);
    [[660, 0], [880, 0.11]].forEach(([frequency, at]) => {
      const tone = audio!.createOscillator();
      tone.type = 'sine';
      tone.frequency.setValueAtTime(frequency!, now + at!);
      tone.connect(gain);
      tone.start(now + at!);
      tone.stop(now + 0.34);
    });
  } catch { /* no sound */ }
}

/** Plays the tone as the viewer's move begins: once per move, never on a
 * re-render, and only while `on`. */
export function useMoveTone(move: boolean, on: boolean): void {
  const was = useRef(move);
  useEffect(() => {
    if (move && !was.current && on) playMoveTone();
    was.current = move;
  }, [move, on]);
}

// Not pointerover: Chromium on Linux sends one with no modifiers when the page
// changes under a still pointer, as it does after every pass.
const POINTER = ['pointerdown', 'pointermove', 'pointerup'] as const;
/** Whether Ctrl is held: full control while it is. Every key and pointer
 * event resyncs it from its own ctrlKey, so a keyup the page never saw
 * cannot leave it on, and a press elsewhere (a Ctrl shortcut, Ctrl-click)
 * still works: nothing is prevented. Leaving the window releases it. */
export function useCtrlHeld(): boolean {
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (typeof window === 'undefined') return;
    const key = (e: KeyboardEvent) => setHeld(e.key === 'Control' ? e.type === 'keydown' : e.ctrlKey);
    const pointer = (e: PointerEvent) => setHeld(e.ctrlKey);
    const release = () => setHeld(false);
    const hidden = () => { if (document.hidden) release(); };
    window.addEventListener('keydown', key, true);
    window.addEventListener('keyup', key, true);
    for (const type of POINTER) window.addEventListener(type, pointer, true);
    window.addEventListener('blur', release);
    document.addEventListener('visibilitychange', hidden);
    return () => {
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('keyup', key, true);
      for (const type of POINTER) window.removeEventListener(type, pointer, true);
      window.removeEventListener('blur', release);
      document.removeEventListener('visibilitychange', hidden);
    };
  }, []);
  return held;
}
