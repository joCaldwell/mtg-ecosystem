import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { api, ApiError, errorWords, type FeedItem, type Playgroup } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { APP_TITLE, href, navigate } from "../../app/routes.ts";
import { ago } from "../../domain/time.ts";
import { Avatar, DeckCard, DeckGrid, DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, ConfirmDialog, EmptyState, ErrorLine, ErrorPanel, Icon, Loading, Menu, type MenuItem, Stack, Tabs, Text, Toolbar, ToolbarSeparator, useToast } from "../../ui/index.ts";
import type { ReportTarget } from "../safety/SafetyMenu.tsx";
import { Chat } from "./Chat.tsx";
import { DeckTile } from "./parts.tsx";
import { PostBody } from "./post.tsx";
import styles from "./Playgroups.module.css";

const InviteDialog = lazy(() => import("./InviteDialog.tsx").then(m => ({ default: m.InviteDialog })));
const PlaygroupDialog = lazy(() => import("./PlaygroupDialog.tsx").then(m => ({ default: m.PlaygroupDialog })));
const ReportDialog = lazy(() => import("../safety/SafetyMenu.tsx").then(m => ({ default: m.ReportDialog })));

type Open = "invite" | "edit" | "leave" | { remove: string } | { report: ReportTarget } | null;

export function PlaygroupPanel({ id, initial }: { id: number; initial?: Playgroup }) {
  // Reuse the landing payload returned by GET /api/playgroups?with_group=...
  // on the first render; live SSE updates and reload() fetch fresh state.
  const initialRef = useRef<Playgroup | undefined>(initial);
  const query = useQuery(async () => {
    if (initialRef.current && initialRef.current.id === id) {
      const first = initialRef.current;
      initialRef.current = undefined;
      return { playgroup: first };
    }
    try { return await api.playgroup(id); }
    catch (error) {
      if (!(error instanceof ApiError && error.status === 404)) throw error;
      error.shown = true;
      return { playgroup: null };
    }
  }, [id], { resources: ["playgroups"] });
  const group = query.data?.playgroup ?? (initial?.id === id ? initial : undefined);
  if (group === null) return <EmptyState heading="h1" icon="people" title="You're not in this playgroup"
    action={<ButtonLink href={href({ page: "playgroups" })}>Your playgroups</ButtonLink>} />;
  if (query.error && !group) return <ErrorPanel heading="h1" title="Couldn't load this playgroup" onRetry={query.reload}>{query.error}</ErrorPanel>;
  if (!group) return <Loading />;
  return <Group group={group} reload={query.reload} />;
}

function Group({ group, reload }: { group: Playgroup; reload: () => void }) {
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  const { toast } = useToast();
  const [tab, setTab] = useState("chat");
  const inbox = useInbox();
  const mentions = inbox.inbox?.playgroups.mentions.filter(m => m.playgroup_id === group.id) ?? [];
  const latestMention = mentions[0]?.post_id;
  useEffect(() => {
    if (tab !== "chat" || !latestMention) return;
    const read = () => {
      if (!document.hidden) void api.markMentionsSeen({ playgroup_id: group.id }).then(inbox.reload, () => {});
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => document.removeEventListener("visibilitychange", read);
  }, [group.id, tab, latestMention]);
  const [open, setOpen] = useState<Open>(null);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  useEffect(() => { document.title = `${group.name} · ${APP_TITLE}`; return () => { document.title = APP_TITLE; }; }, [group.name]);

  const heir = group.members.find(m => !m.owner)?.handle;
  async function act(run: () => Promise<unknown>, done: string, after?: () => void) {
    setBusy(true); setError(null);
    try { await run(); toast(done); setOpen(null); after ? after() : reload(); }
    catch (e) { setError(errorWords(e)); }
    setBusy(false);
  }
  async function linksOn() {
    try { await api.updatePlaygroup(group.id, { links_off: false }); toast("Invite links are on."); reload(); }
    catch (e) { toast(`Couldn't turn links on. ${errorWords(e)}`, { tone: "error" }); }
  }
  const menu: MenuItem[] = [
    ...(group.is_owner ? [
      { id: "edit", label: "Rename or change banner…", onSelect: () => setOpen("edit") },
      ...(group.links_off ? [{ id: "links", label: "Turn invite links on", onSelect: () => void linksOn() }] : []),
    ] : [{ id: "report", label: "Report the name…", onSelect: () => setOpen({ report: { kind: "playgroup", id: group.id, name: group.name } }) }]),
    { id: "leave", label: "Leave playgroup…", tone: "cut", separated: true, onSelect: () => setOpen("leave") },
  ];
  const others = group.members.length - 1;
  const identity = <div className={styles.who}>
    <div className={styles.identity}>
      <h1 id="playgroup-title">{group.name}</h1>
      <p className={styles.meta}>
        <span><Icon name="people" />{others ? `${group.members.length} members` : "1 member"}</span>
        {group.is_owner ? "You own this group" : `Hosted by ${group.owner}`}
      </p>
    </div>
    <Toolbar label="Playgroup actions" className={styles.actions}>
      <Button size={size} variant="primary" icon={<Icon name="plus" />} onClick={() => setOpen("invite")}>Invite</Button>
      <ButtonLink size={size} variant="ghost" icon={<Icon name="play" />} href={href({ page: "play" })}>Play vs bots</ButtonLink>
      <ToolbarSeparator />
      <Menu icon="more" label="More" variant="ghost" size={size} align="end" items={menu} />
    </Toolbar>
  </div>;
  return <div className={styles.detail}>
    <section className={styles.hero} aria-labelledby="playgroup-title">
      {group.banner ? <DeckArt variant="banner" cards={[group.banner]} priority="high" named>
        <div className={styles.fade}>{identity}</div>
      </DeckArt> : identity}
    </section>
    <div className={styles.body}>
      <div>
        <Tabs className={styles.tabs} value={tab} onChange={setTab} aria-label="Playgroup" tabs={[
          { id: "chat", label: "Chat", badge: tab !== "chat" && mentions.length ? mentions.length : undefined },
          { id: "activity", label: "Activity" },
          { id: "decks", label: group.decks.length ? `Decks ${group.decks.length}` : "Decks" },
        ]} />
        <div hidden={tab !== "chat"}>
          <Chat group={group} active={tab === "chat"} reload={reload}
            onDelete={async id => {
              try { await api.deletePost(id); reload(); }
              catch (e) { toast(`Couldn't delete the message. ${errorWords(e)}`, { tone: "error" }); }
            }}
            onReport={message => setOpen({ report: { kind: "post", id: message.id, handle: message.person.handle } })} />
        </div>
        {tab === "activity" && (group.activity.length === 0
          ? <EmptyState icon="people" title="No activity yet" />
          : <ul className={styles.feed}>{group.activity.map((item, i) => <Item key={i} item={item}
              you={group.members.find(m => m.you)?.handle} />)}</ul>)}
        {tab === "decks" && (group.decks.length === 0
          ? <EmptyState icon="decks" title="No playgroup decks yet" />
          : <DeckGrid view="panorama">{group.decks.map(d => <DeckCard key={d.slug} name={d.name} href={href({ page: "shared", slug: d.slug })}
            art={d.commander_art} identity={d.color_identity} commanders={d.commander_art.map(c => c.name).join(" + ") || <Text tone="faint">No commander yet</Text>}>
            {d.card_count !== 100 && <span data-wide>{d.card_count} of 100</span>}
            <span data-end>{d.owner}</span>
          </DeckCard>)}</DeckGrid>)}
      </div>
      <aside className={styles.side} aria-labelledby="members-title">
        <h2 id="members-title">Members</h2>
        <ul className={styles.members}>{group.members.map(m => <li key={m.handle} className={styles.member}>
          <Avatar art={m.avatar} online={m.online} />
          <a className={styles.person} href={href({ page: "user", handle: m.handle })}>{m.you ? "you" : m.handle}</a>
          {m.owner && <span className={styles.small}>owner</span>}
          {m.online && <span className={styles.small}>online</span>}
          {group.is_owner && !m.you && <Menu icon="more" label={`More for ${m.handle}`} variant="ghost" size="sm" align="end"
            items={[{ id: "remove", label: "Remove from playgroup…", tone: "cut", onSelect: () => setOpen({ remove: m.handle }) }]} />}
        </li>)}</ul>
      </aside>
    </div>

    {open === "invite" && <Suspense fallback={null}><InviteDialog group={group} onClose={() => setOpen(null)} onChanged={reload} /></Suspense>}
    {open === "edit" && <Suspense fallback={null}><PlaygroupDialog edit={{ id: group.id, name: group.name, banner: group.banner }} onClose={() => { setOpen(null); reload(); }} /></Suspense>}
    {open === "leave" && <ConfirmDialog title={`Leave ${group.name}?`} tone="danger" confirmLabel="Leave" busy={busy} sheet={phone}
      onClose={() => { setOpen(null); setError(null); }}
      onConfirm={() => void act(() => api.leavePlaygroup(group.id), `You left ${group.name}.`, () => navigate({ page: "playgroups" }))}>
      <Stack gap={3}>
        <Text as="p">Your posts here are deleted, and your playgroup decks stop showing to its members.</Text>
        {group.is_owner && <Text as="p" tone="muted">{heir ? `@${heir} becomes the owner.` : "You're the last member, so the playgroup is deleted."}</Text>}
        {error && <ErrorLine>{error}</ErrorLine>}
      </Stack>
    </ConfirmDialog>}
    {open && typeof open === "object" && "remove" in open && <ConfirmDialog title={`Remove @${open.remove}?`} tone="danger" confirmLabel="Remove" busy={busy} sheet={phone}
      onClose={() => { setOpen(null); setError(null); }}
      onConfirm={() => void act(() => api.removeMember(group.id, open.remove), `Removed @${open.remove}.`)}>
      <Stack gap={3}>
        <Text as="p">Their posts here are deleted. They can rejoin only with a new invite.</Text>
        {error && <ErrorLine>{error}</ErrorLine>}
      </Stack>
    </ConfirmDialog>}
    {open && typeof open === "object" && "report" in open && <Suspense fallback={null}><ReportDialog target={open.report} onClose={() => setOpen(null)}
      onReported={() => { setOpen(null); toast("Reported. An admin will review it."); }} /></Suspense>}
  </div>;
}

function Item({ item, you }: { item: FeedItem; you?: string }) {
  const who = <b>{item.person.handle === you ? "you" : item.person.handle}</b>;
  const deck = "deck" in item ? <a href={href({ page: "shared", slug: item.deck.slug })}><b>{item.deck.name}</b></a> : null;
  return <li className={styles.item}>
    <Avatar art={item.person.avatar} />
    <div>
      {item.kind === "joined" ? <p className={styles.line}>{who} joined the playgroup</p>
        : item.kind === "shared" ? <>
          <p className={styles.line}>{who} shared a new deck</p>
          <div className={styles.deckRow}><DeckTile href={href({ page: "shared", slug: item.deck.slug })} name={item.deck.name} art={item.deck.commander_art} meta={`${item.deck.card_count} cards`} /></div>
        </> : item.kind === "changed" ? <>
          <p className={styles.line}>{who} changed {deck}</p>
          <Diff added={item.added} cut={item.cut} />
        </> : <>
          <p className={styles.line}>{who} commented on {deck}</p>
          <p className={styles.quote}><PostBody body={item.excerpt} /></p>
        </>}
    </div>
    <time className={styles.when} dateTime={item.at}>{ago(item.at)}</time>
  </li>;
}

const DIFF_SHOWN = 10;
function Diff({ added, cut }: { added: string[]; cut: string[] }) {
  const all = [...added.map(n => ({ n, add: true })), ...cut.map(n => ({ n, add: false }))];
  return <ul className={styles.diff}>
    {all.slice(0, DIFF_SHOWN).map(c => <li key={`${c.add}${c.n}`} className={c.add ? styles.add : styles.cut}>{c.add ? "+" : "−"} {c.n}</li>)}
    {all.length > DIFF_SHOWN && <li>{all.length - DIFF_SHOWN} more</li>}
  </ul>;
}
