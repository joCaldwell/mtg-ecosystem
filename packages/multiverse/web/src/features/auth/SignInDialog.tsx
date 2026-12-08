import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { safeNext } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Checkbox, Dialog, ErrorLine, Field, Stack, Text, TextField } from "../../ui/index.ts";
import styles from "./SignInDialog.module.css";

const PROVIDER_NAMES: Record<string, string> = { discord: "Discord", google: "Google" };

/** The one way in: it opens over the page that needed an account and returns to it. */
export function SignInDialog({ title, onClose }: { title: string; onClose: () => void }) {
  const { session } = useSession();
  const [code, setCode] = useState(""), [adult, setAdult] = useState(false), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const query = new URLSearchParams(location.search);
  const providerError = query.get("error");
  // A code is asked for only while new accounts need an invite or the owner claim is open (contract §17.1).
  const askCode = session.invites_required || session.claim_open;
  // A new account confirms its holder is 13 or older (contract §19.5); someone
  // returning skips the box, and the server refuses an unconfirmed new account.
  const asksAge = !session.invites_required || !!code.trim();
  const PROVIDER_ERRORS: Record<string, string> = {
    registration_failed: "Your account wasn't created. Check the code and continue again.",
    age_required: "New accounts need the 13 or older box ticked. Tick it and continue again.",
    account_banned: "This account can't sign in here.",
  };
  // A code means a new account, so its buttons wait for the box.
  const needsAge = !!code.trim() && !adult;
  async function signIn(provider: string) {
    setBusy(true); setError(null);
    try {
      if (asksAge && adult) await api.signup(code.trim(), true);
      // A return path rides beside, never inside, Better Auth's signed oauth_query.
      const oauth = new URLSearchParams(location.search);
      oauth.delete("error");
      const search = oauth.toString();
      const next = oauth.has("sig") ? "/" : safeNext(`${location.pathname}${search ? `?${search}` : ""}${location.hash}`);
      const result = await api.signIn(provider, oauth.toString(), next);
      location.assign(result.url);
    } catch (e) { setError(`Couldn't start signing in. ${errorWords(e)}`); setBusy(false); }
  }
  return <Dialog title={title} onClose={onClose} busy={busy} art={session.backdrop ?? undefined}>
    <form method="post" aria-label={title} onSubmit={event => {
      event.preventDefault();
      const submitter = (event.nativeEvent as SubmitEvent).submitter;
      const provider = submitter instanceof HTMLButtonElement ? submitter.value : session.providers[0];
      if (provider && !busy && !needsAge) void signIn(provider);
    }}><Stack gap={5}>
      {askCode && <Field label={session.invites_required ? "Invite code" : "Owner claim code"}>
        <TextField name="invite_code" type="password" autoComplete="one-time-code" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          disabled={busy} value={code} maxLength={256} onChange={e => setCode(e.target.value)} placeholder={session.invites_required ? "Not needed if you have signed in before" : "Optional"} />
      </Field>}
      {asksAge && <Checkbox checked={adult} onChange={setAdult} disabled={busy}
        label={session.invites_required ? "I'm 13 or older" : "I'm 13 or older (new accounts)"} />}
      <div className={styles.providers}>{session.providers.map((p, i) => <Button key={p} type="submit" name="provider" value={p}
        variant={i === 0 ? "primary" : "default"} disabled={busy || needsAge} data-autofocus={i === 0 && !askCode ? true : undefined}>Continue with {PROVIDER_NAMES[p] ?? p}</Button>)}</div>
      {error && <ErrorLine>{error}</ErrorLine>}
      {providerError && !error && <ErrorLine>{PROVIDER_ERRORS[providerError] ?? "Signing in didn't finish. Continue again."}</ErrorLine>}
      <Text size="sm" tone="muted" className={styles.legal}>New here? Either button creates your account. By continuing, you agree to the <a href="/terms">terms</a> and the <a href="/privacy">privacy policy</a>.</Text>
    </Stack></form>
  </Dialog>;
}
