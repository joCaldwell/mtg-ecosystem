import { useEffect, useState } from "react";
import { signOut } from "../../api/auth.ts";
import { api, errorWords, type GameServerRecord, type PairingDetails } from "../../api/client.ts";
import { type PlaySelection, href } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useWindowScroll } from "../../app/windowScroll.ts";
import { Button, ButtonLink, ErrorLine, Field, Icon, Loading, Text, TextField } from "../../ui/index.ts";
import styles from "./ConnectServerPage.module.css";

/** A running server opens /servers/connect#CODE; the fragment never reaches
 * the site's logs. Without a browser there, its owner types the code here. */
const codeFromHash = () => {
  try { return decodeURIComponent(location.hash.slice(1)).trim().toUpperCase(); } catch { return ""; }
};

export function ConnectServerPage({ deckId, precon, format, server }: PlaySelection) {
  const play = href({ page: "play", deckId, precon, format, server });
  const back = <ButtonLink variant="ghost" href={play} icon={<Icon name="back" />}>Back to Play</ButtonLink>;
  useWindowScroll();
  const { session } = useSession();
  const [code, setCode] = useState(codeFromHash), [typed, setTyped] = useState("");
  const [pairing, setPairing] = useState<PairingDetails | null>(null), [name, setName] = useState("");
  const [connected, setConnected] = useState<GameServerRecord | null>(null);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  // A second code opened in the same tab arrives as a fragment change.
  useEffect(() => {
    const changed = () => { const next = codeFromHash(); if (next) { setPairing(null); setConnected(null); setCode(next); } };
    addEventListener("hashchange", changed);
    return () => removeEventListener("hashchange", changed);
  }, []);
  useEffect(() => {
    if (!code) return;
    let current = true;
    setBusy(true); setError(null);
    api.serverPairing(code).then(({ pairing }) => { if (current) { setPairing(pairing); setName(pairing.name); } },
      e => { if (current) { setError(`Couldn't use that code. ${errorWords(e)}`); setCode(""); } })
      .finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, [code]);
  async function connect() {
    if (!pairing) return;
    setBusy(true); setError(null);
    try {
      const { server: added } = await api.connectServer(pairing.code, name);
      // The code is spent; keep it out of history and the address bar.
      history.replaceState(history.state, "", href({ page: "server-connect", deckId, precon, format, server }));
      setConnected(added);
    } catch (e) { setError(`Couldn't connect this server. ${errorWords(e)}`); }
    finally { setBusy(false); }
  }
  async function switchAccount() {
    setBusy(true);
    try { await signOut(); } finally { location.reload(); }
  }
  const user = session.user;
  return <main className={styles.page} id="main-content" tabIndex={-1} aria-label="Connect a server"><div className={styles.content}>
    {connected ? <>
      <h1 className={styles.title}>Server connected</h1>
      <div className={styles.server}>
        <span className={styles.dot} aria-hidden="true" />
        <div className={styles.who}>
          <span className={styles.name}>{connected.name}</span>
          <span className={styles.facts}>{connected.platform}, {connected.version}</span>
        </div>
      </div>
      <div className={styles.actions}><ButtonLink href={play} variant="primary">Play</ButtonLink></div>
    </> : <>
      <h1 className={styles.title}>Connect a server</h1>
      {user && <div className={styles.account}>
        <span className={styles.avatar} aria-hidden="true">{user.display_name.trim().charAt(0).toUpperCase() || "?"}</span>
        <span className={styles.who}>
          <Text>{user.display_name}</Text>
          {pairing?.provider && <Text size="sm" tone="muted">Signed in with {pairing.provider === "google" ? "Google" : "Discord"}</Text>}
        </span>
        {session.mode === "hosted" && <Button variant="ghost" size="sm" disabled={busy} onClick={() => void switchAccount()}>Switch</Button>}
      </div>}
      {!pairing ? (busy ? <><Loading /><div className={styles.actions}>{back}</div></> : <form className={styles.grants} onSubmit={e => { e.preventDefault(); if (typed.trim()) setCode(typed.trim().toUpperCase()); }}>
        <Field label="Code">
          <TextField className={styles.code} value={typed} onChange={e => setTyped(e.target.value.toUpperCase())} autoComplete="off" autoCapitalize="characters" autoCorrect="off" spellCheck={false} maxLength={16} placeholder="KXRT-4QPM" autoFocus />
        </Field>
        {error && <ErrorLine>{error}</ErrorLine>}
        <div className={styles.actions}>
          {back}
          <Button type="submit" variant="primary" disabled={!typed.trim()}>Continue</Button>
        </div>
      </form>) : <form className={styles.content} onSubmit={e => { e.preventDefault(); if (!busy) void connect(); }}>
        <ul className={styles.grants} aria-label="This server can">
          <li className={styles.grant}><Icon name="check" size={14} aria-hidden="true" />Run games you start</li>
          <li className={styles.grant}><Icon name="check" size={14} aria-hidden="true" />Read the decks you play on it</li>
        </ul>
        <Field label="Name">
          <TextField value={name} onChange={e => setName(e.target.value)} maxLength={60} required disabled={busy} />
        </Field>
        <div className={styles.facts}>
          <span>{pairing.platform}</span>
          <span>{pairing.version}</span>
          <span>Code <span className={styles.mono}>{pairing.code}</span></span>
        </div>
        {error && <ErrorLine>{error}</ErrorLine>}
        <div className={styles.actions}>
          {!busy && back}
          <Button type="submit" variant="primary" disabled={busy || !name.trim()}>Connect</Button>
        </div>
      </form>}
    </>}
  </div></main>;
}
