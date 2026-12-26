import { useEffect, useState } from "react";
import { lobbies, type LobbyPreview } from "../../api/lobbies.ts";
import { ApiError, errorWords } from "../../api/transport.ts";
import { href, navigate, requestSignIn } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Avatar, DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, EmptyState, ErrorLine, ErrorPanel, Icon, Loading } from "../../ui/index.ts";
import { PublicShell } from "../public/PublicShell.tsx";
import styles from "../playgroups/Playgroups.module.css";
import s from "./Friends.module.css";

export function GameInvite({ code }: { code: string }) {
  const { session } = useSession();
  const signedIn = session.mode === "local" || !!session.user;
  const [preview, setPreview] = useState<LobbyPreview | "missing" | null>(null);
  const [attempt, retry] = useState(0);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let current = true;
    setPreview(null);
    setError("");
    lobbies.preview(code).then(({ preview }) => current && setPreview(preview), e => {
      if (!current) return;
      if (e instanceof ApiError && e.status === 404) setPreview("missing");
      else setError(errorWords(e));
    });
    return () => { current = false; };
  }, [code, session.user?.id, attempt]);

  async function join() {
    if (!signedIn) { requestSignIn("Sign in to join"); return; }
    setBusy(true);
    try {
      const { lobby } = await lobbies.join(code);
      navigate({ page: "play", lobby: lobby.id }, { replace: true });
    } catch (e) { setBusy(false); setError(errorWords(e)); }
  }
  return <PublicShell>
    {!preview ? error ? <ErrorPanel heading="h1" title="Couldn't load the invitation" onRetry={() => retry(n => n + 1)}>{error}</ErrorPanel> : <Loading />
      : preview === "missing" || preview.state === "expired" ? <EmptyState heading="h1" icon="people" title="This invite link no longer works. Ask the host for a new link." action={<ButtonLink href={href({ page: "home" })}>Go home</ButtonLink>} />
      : <div className={styles.join}>
        {preview.host.art && <DeckArt variant="banner" cards={[preview.host.art]} priority="high" named />}
        <div className={styles.joinBody}>
          <h1>{preview.host.handle} invited you to play</h1>
          <p className={styles.lead}>Commander, {preview.taken === 1 ? "1 person" : `${preview.taken} people`}{!!preview.bots && `, ${preview.bots} ${preview.bots === 1 ? "bot" : "bots"}`}, {preview.players} seats</p>
          <div className={s.seats}>
            <div><Avatar art={preview.host.art} name={preview.host.handle} /><strong>{preview.host.handle}</strong><small>{preview.host.art?.name}</small></div>
            {preview.state === "open" && <div><span className={s.open}><Icon name="plus" size={24} /></span><strong>You</strong></div>}
          </div>
          {preview.state === "full" && <p>This table is full. If you already have a seat, you can return to it.</p>}
          <div className={styles.acts}>
            <Button variant="primary" disabled={busy} onClick={join} aria-haspopup={signedIn ? undefined : "dialog"}>
              {!signedIn ? "Sign in to join" : busy ? "Joining…" : preview.state === "full" ? "Return to lobby" : "Sit down"}
            </Button>
            <ButtonLink variant="ghost" href={href({ page: "home" })}>Not now</ButtonLink>
          </div>
          <p className={styles.privacy}>The game runs on {preview.host.handle}’s computer, which holds every deck and hand.</p>
          {error && <ErrorLine>{error}</ErrorLine>}
        </div>
      </div>}
  </PublicShell>;
}
