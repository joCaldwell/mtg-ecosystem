import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { BrandMark } from "../../app/BrandMark.tsx";
import { SignInPage } from "./SignInPage.tsx";
import { safeNext, type Route } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Checkbox, Dialog, ErrorLine, Field, Stack, Text, TextField } from "../../ui/index.ts";
import styles from "./SignInDialog.module.css";

const PROVIDER_NAMES: Record<string, string> = { discord: "Discord", google: "Google" };

const PROVIDER_ERRORS: Record<string, string> = {
  registration_failed: "We couldn't create your account. Check your details and try again.",
  age_required: "Confirm you’re 13 or older to create your account.",
  account_banned: "This account can't sign in here.",
};

const providerIcons: Record<string, React.ReactNode> = {
  google: <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24"><path fill="#4285F4" d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.76h3.57c2.09-1.92 3.27-4.75 3.27-8.09Z"/><path fill="#34A853" d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.76c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.15v2.84A11 11 0 0 0 12 23Z"/><path fill="#FBBC05" d="M5.84 14.11a6.6 6.6 0 0 1 0-4.22V7.05H2.15a11 11 0 0 0 0 9.9Z"/><path fill="#EA4335" d="M12 5.36c1.62 0 3.07.56 4.21 1.65l3.15-3.15A10.55 10.55 0 0 0 12 1a11 11 0 0 0-9.85 6.05l3.69 2.84C6.71 7.29 9.14 5.36 12 5.36Z"/></svg>,
  discord: <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24"><path fill="#8995ff" d="M5 4q2-1 4-1l.6 1.3q2.4-.4 4.8 0L15 3q2 0 4 1 4.6 6.5 4.2 13.4Q21 19.5 17 21l-1.4-2.3 1.8-1.1-.5-.4q-5 2.4-9.8 0l-.5.4 1.8 1.1L7 21Q3 19.5.8 17.4.4 10.5 5 4"/><g fill="#212123"><ellipse cx="8" cy="12.5" rx="2" ry="2.4"/><ellipse cx="16" cy="12.5" rx="2" ry="2.4"/></g></svg>,
};

type Entry = { page: Route["page"] } | { title: string; onClose: () => void };

export function SignInDialog(entry: Entry) {
  const { session } = useSession();
  const [code, setCode] = useState(""), [adult, setAdult] = useState(false), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const providers = [...session.providers].sort((a, b) => Number(b === "google") - Number(a === "google"));
  const [providerError, setProviderError] = useState(() => new URLSearchParams(location.search).get("error"));
  const direct = "page" in entry;
  const [creating, setCreating] = useState((direct && entry.page === "signup") ||
    providerError === "registration_failed" || providerError === "age_required");
  const title = creating ? "Create account" : direct ? "Welcome back" : entry.title;
  const askCode = creating && (session.invites_required || session.claim_open);
  const incomplete = creating && (!adult || (session.invites_required && !code.trim()));
  function switchMode() {
    setCreating(!creating);
    setError(null);
    setProviderError(null);
    setCode("");
    setAdult(false);
  }
  async function signIn(provider: string) {
    setBusy(true); setError(null);
    try {
      if (creating) await api.signup(code.trim(), true);
      // A return path rides beside, never inside, Better Auth's signed oauth_query.
      const oauth = new URLSearchParams(location.search);
      oauth.delete("error");
      const search = oauth.toString();
      const next = oauth.has("sig") || (direct && (entry.page === "login" || entry.page === "signup")) ? "/" : safeNext(`${location.pathname}${search ? `?${search}` : ""}${location.hash}`);
      const result = await api.signIn(provider, oauth.toString(), next);
      location.assign(result.url);
    } catch (e) { setError(`Couldn't start signing in. ${errorWords(e)}`); setBusy(false); }
  }

  const form = <form method="post" className={styles.form} aria-label={title} onSubmit={event => {
      event.preventDefault();
      const submitter = (event.nativeEvent as SubmitEvent).submitter;
      const provider = submitter instanceof HTMLButtonElement ? submitter.value : providers[0];
      if (provider && !busy && !incomplete) void signIn(provider);
    }}>
      <p className={styles.prompt}>{creating ? "Already have an account?" : "New to Multiverse?"}{" "}
        <button type="button" disabled={busy} onClick={switchMode}>{creating ? "Sign in" : "Create account"}</button>
      </p>
      {creating && <Stack gap={5}>
        {askCode && <Field label={session.invites_required ? "Invite code" : "Owner claim code (optional)"}>
          <TextField name="invite_code" type="password" autoComplete="one-time-code" autoCapitalize="none" autoCorrect="off" spellCheck={false}
            disabled={busy} value={code} required={session.invites_required} maxLength={256} onChange={e => setCode(e.target.value)} />
        </Field>}
        <Checkbox checked={adult} onChange={setAdult} disabled={busy} label="I'm 13 or older" />
      </Stack>}
      <div className={styles.providers}>{providers.map((p, i) => <Button key={p} type="submit" name="provider" value={p}
        icon={providerIcons[p]} size="touch" variant={p === "google" ? "primary" : "default"} disabled={busy || incomplete}
        data-autofocus={i === 0 && !creating ? true : undefined}>Continue with {PROVIDER_NAMES[p] ?? p}</Button>)}</div>
      {error && <ErrorLine>{error}</ErrorLine>}
      {providerError && !error && <ErrorLine>{PROVIDER_ERRORS[providerError] ?? "Signing in didn't finish. Continue again."}</ErrorLine>}
      <Text size="sm" tone="muted" className={styles.legal}>By continuing, you agree to the <a href="/terms">Terms</a> and <a href="/privacy">Privacy Policy</a>.</Text>
    </form>;

  return direct ? <SignInPage title={title}>{form}</SignInPage> :
    <Dialog width="sm" busy={busy} onClose={entry.onClose} bodyClassName={styles.modal}
      title={<span className={styles.heading}><BrandMark />{title}</span>}>{form}</Dialog>;
}
