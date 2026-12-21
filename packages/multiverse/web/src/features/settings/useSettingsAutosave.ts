import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { errorWords } from "../../api/client.ts";
import { navigate } from "../../app/routes.ts";
import { useToast } from "../../ui/index.ts";

/** The section to reopen if the field's inline error is hidden. */
export const HiddenSettingsSection = createContext<string | null>(null);

const EDIT_DELAY = 700;
const identity = <T>(value: T) => value;

/** Keep newer input visible while saving and send at most one write per field at a time. */
export function useSettingsAutosave<T>({ saved, write, label, normalize = identity, equal = Object.is }: {
  saved: T;
  write: (value: T) => Promise<T>;
  label: string;
  normalize?: (value: T) => T | undefined;
  equal?: (left: T, right: T) => boolean;
}) {
  const { toast, dismiss } = useToast();
  const hiddenSection = useContext(HiddenSettingsSection);
  const [draft, setDraft] = useState<{ value: T } | null>(null);
  const [confirmed, setConfirmed] = useState<{ before: T; value: T } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!error || !hiddenSection) return;
    const id = toast(error, {
      tone: "error",
      action: { label: "Review", onAction: () => navigate({ page: "settings" }, { hash: hiddenSection }) },
    });
    return () => dismiss(id);
  }, [error, hiddenSection, toast, dismiss]);

  const current = confirmed && equal(confirmed.before, saved) ? confirmed.value : saved;
  const latest = useRef({ saved, current, write, label, normalize, equal });
  useLayoutEffect(() => {
    latest.current = { saved, current, write, label, normalize, equal };
    if (confirmed && !equal(confirmed.before, saved)) setConfirmed(null);
  });

  const pending = useRef<{ value: T } | null>(null);
  const running = useRef(false);
  const uncertain = useRef(false);
  const focused = useRef(false);
  const composing = useRef(false);
  const mounted = useRef(true);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const flush = useCallback(async function flush() {
    clearTimeout(timer.current);
    timer.current = undefined;
    const edit = pending.current;
    if (!edit || running.current || composing.current) return;
    const { current, write, label, normalize, equal } = latest.current;
    const value = normalize(edit.value);
    if (value === undefined) return;
    if (!uncertain.current && equal(value, current)) {
      pending.current = null;
      if (mounted.current && !focused.current) setDraft(null);
      return;
    }

    running.current = true;
    if (mounted.current) setError(null);
    try {
      const saved = await write(value);
      uncertain.current = false;
      latest.current.current = saved;
      if (mounted.current) {
        setConfirmed({ before: latest.current.saved, value: saved });
        toast(`${label} saved.`, { duration: 2000 });
      }
      if (pending.current === edit) {
        pending.current = null;
        if (mounted.current && !focused.current) setDraft(null);
      }
    } catch (e) {
      // A lost response can follow a committed write. Even a revert must be sent.
      uncertain.current = true;
      const message = errorWords(e);
      if (mounted.current && pending.current === edit) setError(`Couldn't save ${label.toLowerCase()}. ${message}`);
    } finally {
      running.current = false;
      if (pending.current && pending.current !== edit && timer.current === undefined) void flush();
    }
  }, [toast]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (timer.current !== undefined) void flush();
    };
  }, [flush]);

  function edit(value: T, immediate = false) {
    pending.current = { value };
    setDraft(pending.current);
    setError(null);
    clearTimeout(timer.current);
    if (immediate) void flush();
    else timer.current = setTimeout(flush, EDIT_DELAY);
  }

  return {
    value: draft ? draft.value : current,
    error,
    edit,
    flush,
    focus: () => { focused.current = true; },
    blur: () => {
      focused.current = false;
      if (pending.current) void flush();
      else setDraft(null);
    },
    compositionStart: () => { composing.current = true; },
    compositionEnd: () => {
      composing.current = false;
      clearTimeout(timer.current);
      timer.current = setTimeout(flush, EDIT_DELAY);
    },
  };
}
