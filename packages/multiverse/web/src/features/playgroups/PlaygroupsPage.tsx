import { lazy, Suspense, useEffect, useId, useState } from "react";
import { api, errorWords, type PlaygroupInvite } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { navigate, parseRoute } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Dialog, ErrorLine, Field, TextField, ErrorPanel, Icon, Loading, Menu, Page, PageHeader, Text, useLocalStorage, useToast } from "../../ui/index.ts";
import { PlaygroupPanel } from "./PlaygroupPanel.tsx";
import styles from "./Playgroups.module.css";

const PlaygroupDialog = lazy(() => import("./PlaygroupDialog.tsx").then(m => ({ default: m.PlaygroupDialog })));

/** Resolve the landing page to a real group URL so Back restores the previous chat. */
export function PlaygroupsPage({ id }: { id?: number }) {
  const { session } = useSession();
  const [last, remember] = useLocalStorage(`playgroup.last.${session.user?.id ?? "local"}`, Number, String);
  const [wantedGroup] = useState<number | true | undefined>(() => !id ? (last || true) : undefined);
  const query = useQuery(() => api.playgroups(wantedGroup), [wantedGroup], { resources: ["playgroups"] });
  const [dialog, setDialog] = useState<"new" | "join" | null>(null);
  const data = query.data;
  const groups = data?.playgroups ?? [];
  const landing = id ? undefined : (groups.find(g => g.id === last) ?? groups[0])?.id;
  const member = groups.some(g => g.id === id);
  useEffect(() => {
    if (landing) navigate({ page: "playgroup", id: landing }, { replace: true });
    else if (id && member) remember(id);
  }, [id, landing, member, remember]);

  const activeId = id ?? landing;
  const initialGroup = data?.initial && data.initial.id === activeId ? data.initial : undefined;
  const empty = !id && data && !groups.length && !data.invites.length;
  const showActions = !!activeId || (data && !landing && !empty);
  const size = useIsPhone() ? "touch" : "md";
  const actions = <div className={styles.choices}>
    <Button size={size} variant={activeId ? "default" : "primary"} icon={<Icon name="plus" />} onClick={() => setDialog("new")}>New playgroup</Button>
    <Button size={size} icon={<Icon name="link" />} onClick={() => setDialog("join")}>Join with link</Button>
  </div>;
  return <Page header={!activeId && <PageHeader hideTitle title="Playgroups" />}>
    {query.error && !data && <ErrorPanel title="Couldn't load your playgroups" onRetry={query.reload}>{query.error}</ErrorPanel>}
    {!activeId && query.loading && <Loading />}
    {showActions && <div className={styles.top}>
      {groups.length > 0 && <Menu size={size} label={<><Icon name="people" />Playgroups</>} items={groups.map(g => ({
        id: String(g.id), checked: g.id === activeId,
        label: <span className={styles.option}>{g.name}</span>,
        onSelect: () => navigate({ page: "playgroup", id: g.id }),
      }))} />}
      {actions}
    </div>}
    {data && data.invites.length > 0 && <section className={styles.section} aria-labelledby="invites">
      <h2 id="invites">Invites</h2>
      <ul className={styles.invites}>{data.invites.map(i => <InviteRow key={i.id} invite={i} />)}</ul>
    </section>}
    {empty && <section className={styles.welcome}>
      <Icon name="people" size={32} />
      <h2>Bring your playgroup together</h2>
      <p>Share decks, suggest changes and keep up with friends in a private group.</p>
      {actions}
    </section>}
    {activeId && <PlaygroupPanel key={activeId} id={activeId} initial={initialGroup} />}
    {dialog === "new" && <Suspense fallback={null}><PlaygroupDialog onClose={() => setDialog(null)} /></Suspense>}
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
    <Button size={size} disabled={busy} onClick={() => void answer(true)}>Join</Button>
    <Button size={size} variant="ghost" disabled={busy} onClick={() => void answer(false)}>Decline</Button>
  </li>;
}
