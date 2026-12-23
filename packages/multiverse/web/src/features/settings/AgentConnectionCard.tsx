import { useRef, useState } from "react";
import { api, errorWords, type Settings } from "../../api/client.ts";
import { ago, parseServerTime } from "../../domain/time.ts";
import { useSession } from "../../app/Session.tsx";
import { href } from "../../app/routes.ts";
import { Button, Chevron, Icon, ConfirmDialog, ErrorLine, Field, KeyValue, Row, Select, Stack, Text, TextField, useLocalStorage } from "../../ui/index.ts";
import styles from "./AgentConnectionCard.module.css";
import { clientConfigs, type ClientId, type Part } from "./clients.tsx";
import { AgentGuide } from "./AgentGuide.tsx";
import { CopyButton } from "./CopyButton.tsx";

/** Credentials stay in this component only until dismissed or the page is left. */
export function AgentConnectionCard({ agent, onChanged }: { agent: Settings["agent"]; onChanged: () => void }) {
  const [label, setLabel] = useState("");
  const [secret, setSecret] = useState<string | null>(null);
  const [revoking, setRevoking] = useState<number | null>(null);
  const [disconnecting,setDisconnecting] = useState<string|null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [clientId, setClientId] = useState<ClientId>("claude-code");
  const clients = clientConfigs(agent.url, secret ?? "<your agent token>", agent.stdio_command);
  const client = clients.find(c => c.id === clientId) ?? clients[0];
  const lastSeen = [...agent.tokens.filter(t => t.last_used_at && !t.revoked_at).map(t => ({ label: t.label, last_used_at: t.last_used_at! })), ...(agent.oauth_usage ?? [])]
    .sort((a, b) => parseServerTime(b.last_used_at) - parseServerTime(a.last_used_at))[0];
  const { session } = useSession();
  const [guideOpen, setGuideOpen] = useLocalStorage(
    `settings.agentGuide.${session.user?.id ?? "local"}`, raw => raw === null ? !lastSeen : raw === "true", String,
  );
  // First connection needs the commands; established accounts keep them on demand.
  const [instructionsInitiallyOpen] = useState(!lastSeen);
  const instructions = useRef<HTMLDetailsElement>(null);
  function showInstructions() {
    if (instructions.current) instructions.current.open = true;
  }

  function openSetup(id: ClientId) {
    setClientId(id);
    showInstructions();
    const summary = instructions.current?.querySelector("summary");
    summary?.focus({ preventScroll: true });
    summary?.scrollIntoView({ block: "center" });
  }

  async function create() {
    setBusy(true); setError(null);
    try { const result = await api.createToken(label); setSecret(result.token); setLabel(""); showInstructions(); onChanged(); }
    catch (e) { setError(`Couldn't create a token. ${errorWords(e)}`); }
    finally { setBusy(false); }
  }
  async function revoke() {
    if (revoking == null) return;
    setBusy(true); setError(null);
    try { await api.revokeToken(revoking); setSecret(null); setRevoking(null); onChanged(); }
    catch (e) { setError(`Couldn't revoke this token. ${errorWords(e)}`); }
    finally { setBusy(false); }
  }

  return <section id="connections" aria-labelledby="connections-title"><Stack gap={5}>
    <Row justify="between" wrap>
      <Text as="h2" size="lg" weight="bold" id="connections-title">Connections</Text>
      <Button size="sm" aria-expanded={guideOpen} aria-controls={guideOpen ? "agent-guide" : undefined}
        onClick={() => setGuideOpen(!guideOpen)}>{guideOpen ? "Hide agent guide" : "Show agent guide"}<Chevron /></Button>
    </Row>
    {guideOpen && <AgentGuide local={agent.mode === "local"} https={agent.url.startsWith("https://")} onSetup={openSetup} />}
    <KeyValue items={[
      ["Endpoint", <Row key="url" gap={4}><Text className={styles.value}>{agent.url}</Text><CopyButton text={agent.url} label="endpoint" /></Row>],
      ["Reachable from", agent.mode === "local" ? "This computer only" : "Your hosted address"],
      // The rail hides Memories and Activity until an agent is connected or they hold something; here they are always reachable.
      ["Agent work", <Row key="kept" gap={5} className={styles.links}><a href={href({ page: "memories" })}>Memories</a><a href={href({ page: "activity" })}>Activity</a></Row>],
    ]} />
    <div className={styles.columns}><Stack gap={5}>
    <Text as="h3" weight="bold">Agent tokens</Text>
    <Text tone="muted" size="sm">Tokens are shown once. Save yours before dismissing it.</Text>
    <Field label="Token label">
      <TextField value={label} maxLength={80} onChange={e => setLabel(e.target.value)} />
    </Field>
    <Row gap={4}><Button variant="primary" disabled={busy || !label.trim() || secret !== null} onClick={create}>{busy ? "Working…" : "Create token"}</Button></Row>
    {error && revoking == null && disconnecting === null && <ErrorLine>{error}</ErrorLine>}
    {secret && <Stack gap={3}>
      <Text weight="bold">Copy and save this token now</Text>
      <Text className={styles.value}>{secret}</Text>
      <Row gap={4}><CopyButton text={secret} label="new token" /><Button size="sm" onClick={() => setSecret(null)}>Dismiss token</Button></Row>
    </Stack>}
    {agent.tokens.map(token => <Row key={token.id} gap={4} justify="between">
      <Stack gap={1} className={styles.value}><Text weight="medium">{token.label}</Text><Text tone="muted" size="sm">{token.prefix}…, {token.revoked_at ? "revoked" : token.last_used_at ? `last used ${ago(token.last_used_at)}` : "never used"}</Text></Stack>
      {!token.revoked_at && <Button size="sm" tone="cut" icon={<Icon name="close" />} disabled={busy} onClick={() => { setError(null); setRevoking(token.id); }}>Revoke</Button>}
    </Row>)}
    {!agent.tokens.length && <Text tone="muted" size="sm">No agent tokens yet.</Text>}
    {agent.mode === "hosted" && <Stack gap={3}>
      <Text as="h3" weight="bold">Connected OAuth apps</Text>
      {(agent.oauth_clients ?? []).map(c=><Row key={c.client_id} gap={4} justify="between">
        <Stack gap={1} className={styles.value}><Text weight="medium">{c.label ?? "OAuth app"}</Text><Text size="sm">{c.client_id}</Text><Text tone="muted" size="sm">{c.last_used_at ? `Last used ${ago(c.last_used_at)}` : "No MCP requests yet"}</Text></Stack>
        <Button size="sm" tone="cut" icon={<Icon name="close" />} disabled={busy} onClick={() => { setError(null); setDisconnecting(c.client_id); }}>Disconnect</Button>
      </Row>)}
      {!agent.oauth_clients?.length && <Text size="sm" tone="muted">No OAuth apps connected.</Text>}
    </Stack>}
    </Stack><Stack gap={4}>
      <Text as="h3" weight="bold">Client setup</Text>
      <Text tone="muted" size="sm">{lastSeen ? `Last request: ${lastSeen.label}, ${ago(lastSeen.last_used_at)}` : "No authenticated MCP requests yet"}</Text>
      <Field label="Connection method"><Select options={clients.map(c => ({ value: c.id, label: c.label }))} value={client.id} onChange={value => { setClientId(value as ClientId); showInstructions(); }} /></Field>
      {/* The browser owns toggling; refreshes and queued toggle events must not
          overwrite an explicit close or a request to show a new method. */}
      <details ref={instructions} className={styles.instructions} open={instructionsInitiallyOpen}>
        <summary>Setup instructions</summary>
        <Stack gap={4} className={styles.links}>
          {client.parts.map(renderPart)}
          {client.id === "gemini" && <GeminiClientSetup />}
        </Stack>
      </details>
      {client.permissions && <details key={client.id} className={styles.permissions}>
        <summary>Tool permissions (optional)</summary>
        <Stack gap={4}>{client.permissions.map(renderPart)}</Stack>
      </details>}
    </Stack>
    </div>
  </Stack>
  {disconnecting !== null && <ConfirmDialog title="Disconnect this OAuth app?" tone="danger" confirmLabel="Disconnect" cancelLabel="Keep app" onClose={() => { setError(null); setDisconnecting(null); }} onConfirm={async()=>{
    setBusy(true);setError(null);
    try{await api.disconnectClient(disconnecting);setDisconnecting(null);onChanged();}catch(e){setError(`Couldn't disconnect this app. ${errorWords(e)}`);}finally{setBusy(false);}
  }}><Text>Its tokens stop working now.</Text>{error && <ErrorLine>{error}</ErrorLine>}</ConfirmDialog>}
  {revoking != null && <ConfirmDialog title="Revoke this token?" tone="danger" confirmLabel="Revoke token" cancelLabel="Keep token" onClose={() => { setError(null); setRevoking(null); }} onConfirm={revoke}>
    <Text>Its client loses access now; other tokens keep working.</Text>
    {error && <ErrorLine>{error}</ErrorLine>}
  </ConfirmDialog>}
  </section>;
}

function GeminiClientSetup() {
  const [redirectUri, setRedirectUri] = useState("");
  const [credentials, setCredentials] = useState<Awaited<ReturnType<typeof api.createGeminiClient>> | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  return credentials ? <Stack gap={4}>
    <Text tone="muted" size="sm">Paste both credentials into Gemini before dismissing them. Choose Next, then sign in and approve access.</Text>
    {[
      { label: "Client ID", code: credentials.client_id },
      { label: "Client secret", code: credentials.client_secret },
    ].map((part, index) => <Stack gap={2} key={part.label}>
      <Text size="sm" weight="medium">{part.label}</Text>
      {renderPart(part, index)}
    </Stack>)}
    <Row><Button size="sm" onClick={() => setCredentials(null)}>Dismiss credentials</Button></Row>
  </Stack> : <form method="post" onSubmit={async event => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    try { setCredentials(await api.createGeminiClient(redirectUri)); }
    catch (e) { setError(errorWords(e)); }
    finally { setBusy(false); }
  }}>
    <Stack gap={3}>
      <Field label="Gemini redirect URI">
        <TextField type="url" name="redirect_uri" required spellCheck={false} autoCapitalize="none" autoCorrect="off" value={redirectUri} onChange={e => setRedirectUri(e.target.value)} />
      </Field>
      {error && <ErrorLine>{error}</ErrorLine>}
      <Row><Button size="sm" type="submit" disabled={busy}>{busy ? "Creating…" : "Create Gemini credentials"}</Button></Row>
    </Stack>
  </form>;
}

function renderPart(part: Part, i: number) {
  return "prose" in part ? <Text key={i} tone="muted" size="sm" as="p">{part.prose}</Text> :
    <div key={i} className={styles.snippet}><pre className={styles.code} aria-label={part.label}>{part.code}</pre><div className={styles.copy}><CopyButton text={part.code} label={part.label} /></div></div>;
}
