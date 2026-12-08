import { useState } from "react";
import { api } from "../../api/client.ts";
import { safeNext } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Dialog, ErrorNote, Field, Stack, Text, TextField } from "../../ui/index.ts";
import styles from "./SignInDialog.module.css";

const PROVIDER_NAMES: Record<string, string> = { discord: "Discord", google: "Google" };

/** The one way in: it opens over the page that needed an account and returns to it. */
export function SignInDialog({ title, onClose }: { title: string; onClose: () => void }) {
  const { session } = useSession();
  const [code, setCode] = useState(""), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const query = new URLSearchParams(location.search);
  const providerError = query.get("error");
  // A code is asked for only while new accounts need an invite or the owner claim is open (contract §17.1).
  const askCode = session.invites_required || session.claim_open;
  async function signIn(provider: string) {
    setBusy(true); setError(null);
    try {
      if (code.trim() || !session.invites_required) await api.signup(code.trim());
      // A return path rides beside, never inside, Better Auth's signed oauth_query.
      const oauth = new URLSearchParams(location.search);
      oauth.delete("error");
      const rest = new URLSearchParams(oauth); rest.delete("next");
      const search = rest.toString();
      const next = safeNext(oauth.get("next") ?? (oauth.has("sig") ? null : `${location.pathname}${search ? `?${search}` : ""}${location.hash}`));
      oauth.delete("next");
      const result = await api.signIn(provider, oauth.toString(), next);
      location.assign(result.url);
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); setBusy(false); }
  }
  return <Dialog title={title} onClose={onClose} busy={busy} width="sm" art={session.backdrop ?? undefined}>
    <form method="post" aria-label={title} onSubmit={event => {
      event.preventDefault();
      const submitter = (event.nativeEvent as SubmitEvent).submitter;
      const provider = submitter instanceof HTMLButtonElement ? submitter.value : session.providers[0];
      if (provider && !busy) void signIn(provider);
    }}><Stack gap={5}>
      {askCode && <Field label={session.invites_required ? "Invite code" : "Owner claim code"}>
        <TextField name="invite_code" type="password" autoComplete="one-time-code" autoCapitalize="none" autoCorrect="off" spellCheck={false}
          disabled={busy} value={code} maxLength={256} onChange={e => setCode(e.target.value)} placeholder={session.invites_required ? "Not needed if you have signed in before" : "Optional"} />
      </Field>}
      <div className={styles.providers}>{session.providers.map((p, i) => <Button key={p} type="submit" name="provider" value={p}
        variant={i === 0 ? "primary" : "default"} disabled={busy} data-autofocus={i === 0 && !askCode ? true : undefined}>Continue with {PROVIDER_NAMES[p] ?? p}</Button>)}</div>
      {error && <ErrorNote>{error}</ErrorNote>}
      {providerError && <ErrorNote>{providerError === "registration_failed" ? "Registration did not complete. Check your code and try again." : "Sign-in did not complete or expired. Try again."}</ErrorNote>}
      <Text size="sm" tone="muted" className={styles.legal}>New here? Either button creates your account. By continuing, you agree to the <a href="/terms">terms</a> and the <a href="/privacy">privacy policy</a>.</Text>
    </Stack></form>
  </Dialog>;
}
