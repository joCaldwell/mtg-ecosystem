// Settings › Blocked people (contract §19.2): the only place a block is listed.

import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { Button, ErrorPanel, Row, Stack, Text, useToast } from "../../ui/index.ts";

export function BlockedCard() {
  const query = useQuery(() => api.blocked(), []), { toast } = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  async function unblock(handle: string) {
    setBusy(handle);
    try { await api.unblock(handle); query.reload(); toast(`Unblocked @${handle}.`); }
    catch (e) { toast(`Couldn't unblock @${handle}. ${errorWords(e)}`, { tone: "error", action: { label: "Try again", onAction: () => void unblock(handle) } }); }
    finally { setBusy(null); }
  }
  const blocked = query.data?.blocked;
  return <section id="blocked"><Stack gap={4}>
    <Text as="h2" size="lg" weight="bold">Blocked people</Text>
    {query.error && !blocked && <ErrorPanel title="Couldn't load who you blocked" onRetry={query.reload}>{query.error}</ErrorPanel>}
    {blocked && blocked.length === 0 && <Text tone="muted">You haven't blocked anyone. Block someone from the More menu on their deck or profile.</Text>}
    {blocked?.map(b => <Row key={b.handle} gap={3} justify="between">
      <Text>{b.display_name} <Text as="span" tone="faint">@{b.handle}</Text></Text>
      <Button size="sm" disabled={busy !== null} onClick={() => void unblock(b.handle)}>{busy === b.handle ? "Unblocking…" : "Unblock"}</Button>
    </Row>)}
  </Stack></section>;
}
