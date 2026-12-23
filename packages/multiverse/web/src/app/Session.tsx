import { setGuestMode } from "../api/guest-mode.ts";
import { createContext, useCallback, useContext, useEffect, useRef, useState, lazy, Suspense, type ReactNode } from "react";
import { api, errorWords } from "../api/reader.ts";
import type { Session } from "../api/client.ts";
import { useToast, ErrorPanel, Loading, Page } from "../ui/index.ts";
const signedOut = () => import("./SignedOut.tsx");
const SignInHost = lazy(() => signedOut().then(m => ({ default: m.SignInHost })));
const SignedOut = lazy(() => signedOut().then(m => ({ default: m.SignedOut })));
const HandlePicker = lazy(() => import("../features/auth/index.ts").then(m => ({ default: m.HandlePicker })));
const LegalPage = lazy(() => import("../features/auth/index.ts").then(m => ({ default: m.LegalPage })));

const Context = /* @__PURE__ */ createContext<{ session: Session; reload: () => void } | null>(null);
/** `open`: a shared page (contract §18.5), which renders signed in or not. */
export function SessionProvider({ children, open = false }: { children: ReactNode; open?: boolean }) {
  const [session,setSession] = useState<Session | null>(null), [error,setError] = useState<string | null>(null);
  const { toast } = useToast();
  const pending = useRef<AbortController | null>(null);
  const reload = useCallback(() => {
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setError(null);
    void api.session(controller.signal).then(value => {
      if (!controller.signal.aborted) { setGuestMode(value.mode === "hosted" && !value.user); setSession(value); }
    }, error => {
      if (!controller.signal.aborted) setError(errorWords(error));
    });
  }, []);
  useEffect(() => { reload(); return () => pending.current?.abort(); }, [reload]);
  useEffect(() => {
    const failed = (e: Event) => {
      const { status, message, shown } = (e as CustomEvent).detail;
      // A shared page never needs a session; elsewhere an expired one asks again.
      if (status === 401 && session?.mode === "hosted" && session.user && !open) reload();
      // A refusal the page already showed (ErrorLine, its own toast) is not shown twice.
      if (status === 403 && !shown) toast(message || "Your account can't do that here.", { tone: "error" });
      // Both limits (burst and hourly, §19.5) say how long to wait.
      if (status === 429 && !shown) toast(message || "Too many requests at once. Wait a moment and try again.", { tone: "error" });
    };
    window.addEventListener("api-error",failed); return () => window.removeEventListener("api-error",failed);
  },[session?.mode,session?.user,toast,open,reload]);
  if (!session) return error ? <main id="main-content" tabIndex={-1}><Page>
    <ErrorPanel heading="h1" title="Couldn't reach Multiverse" onRetry={reload}>{error}</ErrorPanel></Page></main> : <Loading />;
  const path = location.pathname;
  return <Context.Provider value={{session,reload}}>
    {session.mode === "hosted" && !session.user && <Suspense fallback={null}><SignInHost /></Suspense>}
    {session.mode === "hosted" && (path === "/privacy" || path === "/terms") ? <LegalPage page={path.slice(1) as "privacy" | "terms"} /> :
      open && !session.user?.needs_handle ? children :
      session.mode === "hosted" && !session.user ? <SignedOut /> :
      session.mode === "hosted" && session.user?.needs_handle ? <HandlePicker /> : children}
  </Context.Provider>;
}
export function useSession() {
  const value = useContext(Context);
  if (!value) throw new Error("useSession needs SessionProvider");
  return value;
}
