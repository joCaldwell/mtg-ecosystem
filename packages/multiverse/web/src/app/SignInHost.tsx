import { lazy, Suspense, useSyncExternalStore } from "react";
import { SIGN_IN, signInRequest } from "./routes.ts";

export const SignInDialog = lazy(() => import("../features/auth/SignInDialog.tsx").then(m => ({ default: m.SignInDialog })));

function subscribe(changed: () => void) {
  window.addEventListener(SIGN_IN, changed);
  return () => window.removeEventListener(SIGN_IN, changed);
}

function close() {
  signInRequest.title = null;
  window.dispatchEvent(new Event(SIGN_IN));
}

/** Listen on shared pages without loading the home page or the sign-in form. */
export function SignInHost() {
  const title = useSyncExternalStore(subscribe, () => signInRequest.title);
  return title === null ? null : <Suspense fallback={null}><SignInDialog title={title} onClose={close} /></Suspense>;
}
