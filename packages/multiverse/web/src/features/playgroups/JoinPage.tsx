// `/join/<code>` (contract §18.8): an invite link, readable signed out. Join
// asks for sign-in first; the code waits in this tab's session storage so the
// join completes when sign-in returns here. A link never joins on its own: only
// a Join pressed in this tab does.

import { useEffect, useState } from "react";
import type { JoinPreview } from "../../api/client.ts";
import { ApiError, errorWords, request } from "../../api/transport.ts";
import { APP_TITLE, href, navigate, requestSignIn } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, EmptyState, ErrorLine, ErrorPanel, Eyebrow, Loading } from "../../ui/index.ts";
import { PublicShell } from "../public/PublicShell.tsx";
import styles from "./Playgroups.module.css";

// Here rather than in api/reader.ts, which every visit loads.
const api = {
  joinPreview: (code: string) => request<{ invite: JoinPreview }>("GET", `/api/public/playgroup-links/${encodeURIComponent(code)}`),
  joinPlaygroup: (code: string) => request<{ playgroup_id: number }>("POST", "/api/playgroups/join", { code }),
};
const PENDING = "playgroup-join";
const pending = () => { try { return sessionStorage.getItem(PENDING); } catch { return null; } };
const setPending = (code: string | null) => { try { if (code) sessionStorage.setItem(PENDING, code); else sessionStorage.removeItem(PENDING); } catch { /* the join just asks again */ } };

const ENDED: Partial<Record<JoinPreview["state"], string>> = {
  expired: "This invite link no longer works",
  used: "This invite link has been used up",
  full: "This playgroup is full",
  blocked: "You've blocked someone in this playgroup",
};

export function JoinPage({ code }: { code: string }) {
  const { session } = useSession();
  const signedIn = session.mode === "local" || !!session.user;
  const [attempt, setAttempt] = useState(0);
  const [invite, setInvite] = useState<JoinPreview | "missing" | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    setInvite(null); setLoadError(null);
    api.joinPreview(code).then(r => current && setInvite(r.invite),
      (e: unknown) => current && (e instanceof ApiError && e.status === 404 ? setInvite("missing") : setLoadError(errorWords(e))));
    return () => { current = false; };
  }, [code, attempt, signedIn]);
  useEffect(() => {
    if (invite && invite !== "missing") document.title = `Join ${invite.name} · ${APP_TITLE}`;
    return () => { document.title = APP_TITLE; };
  }, [invite]);

  async function join() {
    if (!signedIn) { setPending(code); requestSignIn("Sign in to join"); return; }
    setPending(null);
    setBusy(true); setError(null);
    try { navigate({ page: "playgroup", id: (await api.joinPlaygroup(code)).playgroup_id }, { replace: true }); }
    catch (e) { setError(`Couldn't join. ${errorWords(e)}`); setBusy(false); setAttempt(n => n + 1); }
  }
  // Back from sign-in with the Join this tab pressed: finish it.
  useEffect(() => {
    if (signedIn && invite && invite !== "missing" && pending() === code) {
      if (invite.state === "ok") void join(); else setPending(null);
    }
  }, [signedIn, invite]);

  return <PublicShell>
    {loadError ? <ErrorPanel heading="h1" title="Couldn't load this invite" onRetry={() => setAttempt(n => n + 1)}>{loadError}</ErrorPanel>
      : invite === null ? <Loading />
      : invite === "missing" ? <EmptyState heading="h1" icon="people" title="There is no invite at that link" />
      : <div className={styles.join}>
        <div className={styles.joinHero}><DeckArt cards={invite.banner ? [invite.banner] : null} variant="feature" priority="high" /></div>
        <div className={styles.joinBody}>
          {invite.state === "member" ? <>
            <h1>{invite.name}</h1>
            <Eyebrow>You're already in this playgroup</Eyebrow>
            {invite.playgroup_id && <div className={styles.acts}><ButtonLink variant="primary" href={href({ page: "playgroup", id: invite.playgroup_id })}>Open playgroup</ButtonLink></div>}
          </> : ENDED[invite.state] ? <>
            <Eyebrow>{ENDED[invite.state]}</Eyebrow>
            <h1>{invite.name}</h1>
            <p className={styles.privacy}>{invite.state === "blocked" ? "Unblock them in Settings to join." : invite.state === "full" ? "A playgroup has at most 20 members." : "Ask a member for a new link."}</p>
            <div className={styles.acts}>{invite.state === "blocked"
              ? <ButtonLink href={href({ page: "settings" })}>Open Settings</ButtonLink>
              : <ButtonLink variant="ghost" href={href({ page: "home" })}>Go home</ButtonLink>}</div>
          </> : <>
            <Eyebrow>{invite.invited_by} invited you to join</Eyebrow>
            <h1>{invite.name}</h1>
            <p className={styles.privacy}>{invite.members === 1 ? "1 member" : `${invite.members} members`} · {invite.decks === 1 ? "1 shared deck" : `${invite.decks} shared decks`}</p>
            <div className={styles.acts}>
              <Button variant="primary" disabled={busy} aria-haspopup={signedIn ? undefined : "dialog"} onClick={() => void join()}>{busy ? "Joining…" : "Join playgroup"}</Button>
              <ButtonLink variant="ghost" href={href({ page: "home" })}>Not now</ButtonLink>
            </div>
            <p className={styles.privacy}>Members see your playgroup decks and when you're online.</p>
          </>}
          {error && <ErrorLine>{error}</ErrorLine>}
        </div>
      </div>}
  </PublicShell>;
}
