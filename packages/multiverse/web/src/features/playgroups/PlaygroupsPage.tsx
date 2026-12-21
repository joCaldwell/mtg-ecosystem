import { useId, useState } from "react";
import { api, errorWords, type PlaygroupInvite } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href, navigate, parseRoute } from "../../app/routes.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { Button, Dialog, ErrorLine, Field, TextField, ErrorPanel, Icon, Loading, Page, PageHeader, Text, useToast } from "../../ui/index.ts";
import { PlaygroupDialog } from "./PlaygroupDialog.tsx";
import styles from "./Playgroups.module.css";

/** Your playgroups, and invites waiting for an answer. */
export function PlaygroupsPage() {
  const query = useQuery(() => api.playgroups(), [], { resources: ["playgroups"] });
  const [dialog, setDialog] = useState<"new" | "join" | null>(null);
  const data = query.data;
  const empty = data && !data.playgroups.length && !data.invites.length;
  const size = useIsPhone() ? "touch" : "md";
  const actions = <div className={styles.choices}>
    <Button size={size} variant="primary" icon={<Icon name="plus" />} onClick={() => setDialog("new")}>New playgroup</Button>
    <Button size={size} onClick={() => setDialog("join")}>Join with link</Button>
  </div>;
  return <Page header={<PageHeader hideTitle title="Playgroups" actions={data && !empty && actions} />}>
    {query.error && !data ? <ErrorPanel title="Couldn't load your playgroups" onRetry={query.reload}>{query.error}</ErrorPanel>
      : !data ? <Loading />
      : <>
        {data.invites.length > 0 && <section className={styles.section} aria-labelledby="invites">
          <h2 id="invites">Invites</h2>
          <ul className={styles.invites}>{data.invites.map(i => <InviteRow key={i.id} invite={i} />)}</ul>
        </section>}
        {empty && <section className={styles.welcome}>
          <Icon name="people" size={32} />
          <h2>Bring your playgroup together</h2>
          <p>Share decks, suggest changes and keep up with friends in a private group.</p>
          {actions}
        </section>}
        {data.playgroups.length > 0 && <ul className={styles.list}>{data.playgroups.map(g => <li key={g.id}>
            <a className={styles.group} href={href({ page: "playgroup", id: g.id })}>
              <DeckThumbnail cards={g.banner ? [g.banner] : null} className={styles.groupArt} />
              <span className={styles.groupName}>{g.name}</span>
              <span className={styles.groupMeta}>{g.members === 1 ? "1 member" : `${g.members} members`}{g.is_owner && ", yours"}</span>
            </a>
          </li>)}</ul>}
      </>}
    {dialog === "new" && <PlaygroupDialog onClose={() => setDialog(null)} />}
    {dialog === "join" && <JoinDialog onClose={() => setDialog(null)} />}
  </Page>;
}

function JoinDialog({ onClose }: { onClose: () => void }) {
  const form = useId();
  const [value, setValue] = useState("");
  const [invalid, setInvalid] = useState(false);
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  function preview() {
    const input = value.trim();
    const url = URL.parse(input.includes("/") ? input : `/join/${input}`, location.origin);
    const route = url && url.origin === location.origin && parseRoute(url.pathname);
    if (!route || route.page !== "join") return setInvalid(true);
    onClose();
    navigate(route);
  }
  return <Dialog title="Join a playgroup" width="sm" placement={phone ? "sheet" : "center"} onClose={onClose}
    footer={<><Button size={size} variant="ghost" onClick={onClose}>Cancel</Button>
      <Button size={size} variant="primary" type="submit" form={form} disabled={!value.trim()}>Preview invite</Button></>}>
    <form id={form} onSubmit={e => { e.preventDefault(); preview(); }}>
      <Field label="Invite link or code">
        <TextField data-autofocus="" autoCapitalize="none" autoComplete="off" spellCheck={false} value={value}
          aria-invalid={invalid} onChange={e => { setValue(e.target.value); setInvalid(false); }} />
      </Field>
      {invalid && <ErrorLine>Enter an invite link from this site or its 12-character code.</ErrorLine>}
    </form>
  </Dialog>;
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
      <Text as="p" size="xs" tone="faint">{invite.members === 1 ? "1 member" : `${invite.members} members`}. Members see your playgroup decks and when you're online.</Text></div>
    <Button size={size} variant="primary" disabled={busy} onClick={() => void answer(true)}>Join</Button>
    <Button size={size} variant="ghost" disabled={busy} onClick={() => void answer(false)}>Decline</Button>
  </li>;
}
