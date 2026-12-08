import { useState } from "react";
import { api, errorWords, type PlaygroupInvite } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href, navigate } from "../../app/routes.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, EmptyState, ErrorPanel, Icon, Loading, Page, PageHeader, Text, useToast } from "../../ui/index.ts";
import { PlaygroupDialog } from "./PlaygroupDialog.tsx";
import styles from "./Playgroups.module.css";

/** Your playgroups, and invites waiting for an answer. */
export function PlaygroupsPage() {
  const query = useQuery(() => api.playgroups(), [], { resources: ["playgroups"] });
  const [creating, setCreating] = useState(false);
  const data = query.data;
  return <Page header={<PageHeader title="Playgroups" actions={<Button variant="primary" icon={<Icon name="plus" />} onClick={() => setCreating(true)}>New playgroup</Button>} />}>
    {query.error && !data ? <ErrorPanel title="Couldn't load your playgroups" onRetry={query.reload}>{query.error}</ErrorPanel>
      : !data ? <Loading />
      : <>
        {data.invites.length > 0 && <section className={styles.section} aria-labelledby="invites">
          <h2 id="invites">Invites</h2>
          <ul className={styles.invites}>{data.invites.map(i => <InviteRow key={i.id} invite={i} />)}</ul>
        </section>}
        {data.playgroups.length === 0
          ? <EmptyState icon="people" title="You're not in a playgroup yet" action={<Button variant="primary" onClick={() => setCreating(true)}>New playgroup</Button>} />
          : <ul className={styles.list}>{data.playgroups.map(g => <li key={g.id}>
            <a className={styles.groupCard} href={href({ page: "playgroup", id: g.id })}>
              <DeckArt cards={g.banner ? [g.banner] : null} variant="feature">
                <div className={styles.groupCaption}>
                  <h2>{g.name}</h2>
                  <Text tone="soft" size="sm">{g.members === 1 ? "1 member" : `${g.members} members`}{g.is_owner && " · yours"}</Text>
                </div>
              </DeckArt>
            </a>
          </li>)}</ul>}
      </>}
    {creating && <PlaygroupDialog onClose={() => setCreating(false)} />}
  </Page>;
}

/** An invite by handle: join or decline. Also drawn by the Inbox. */
export function InviteRow({ invite }: { invite: PlaygroupInvite }) {
  const size = useIsPhone() ? "touch" : "md";
  const { toast } = useToast();
  const inbox = useInbox();
  const [busy, setBusy] = useState(false);
  async function answer(join: boolean) {
    setBusy(true);
    try {
      const { playgroup_id } = await api.answerPlaygroupInvite(invite.id, join);
      inbox.reload();
      if (join && playgroup_id) navigate({ page: "playgroup", id: playgroup_id });
      else toast(join ? "Joined." : "Declined.");
    } catch (e) { toast(`Couldn't ${join ? "join" : "decline"}. ${errorWords(e)}`, { tone: "error" }); setBusy(false); }
  }
  return <li className={styles.invite}>
    <div><b>{invite.invited_by}</b> invited you to <b>{invite.playgroup}</b>
      <Text as="p" size="xs" tone="faint">{invite.members === 1 ? "1 member" : `${invite.members} members`} · Members see your playgroup decks and when you're online.</Text></div>
    <Button size={size} variant="primary" disabled={busy} onClick={() => void answer(true)}>Join</Button>
    <Button size={size} variant="ghost" disabled={busy} onClick={() => void answer(false)}>Decline</Button>
  </li>;
}
