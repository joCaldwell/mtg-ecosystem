import { useEffect, useState, type FormEvent } from "react";
import { api, errorWords, type FeedItem, type Playgroup } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href, navigate } from "../../app/routes.ts";
import { ago } from "../../domain/time.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, ConfirmDialog, EmptyState, ErrorLine, ErrorPanel, Eyebrow, Loading, Menu, type MenuItem, Page, Stack, Tabs, Text, TextArea, useToast } from "../../ui/index.ts";
import { ReportDialog, type ReportTarget } from "../safety/SafetyMenu.tsx";
import { InviteDialog } from "./InviteDialog.tsx";
import { PlaygroupDialog } from "./PlaygroupDialog.tsx";
import { DeckTile } from "./parts.tsx";
import { Avatar, PostBody } from "./post.tsx";
import styles from "./Playgroups.module.css";

const POST_LENGTH = 1000;
type Open = "invite" | "edit" | "leave" | { remove: string } | { report: ReportTarget } | null;

/** A playgroup (contract §18.8): members only. The feed is the primary social
 *  feed; members sit beside it with who is online. */
export function PlaygroupPage({ id }: { id: number }) {
  const query = useQuery(() => api.playgroup(id), [id], { resources: ["playgroups"] });
  const inbox = useInbox();
  const group = query.data?.playgroup;
  // Reading the feed reads the mentions in it.
  const unread = inbox.inbox?.playgroups.mentions.some(m => m.playgroup_id === id) ?? false;
  useEffect(() => { if (group && unread) void api.markMentionsSeen({ playgroup_id: id }).then(inbox.reload, () => {}); }, [group?.id, unread]);
  if (query.error && !group) {
    const missing = /no playgroup/i.test(query.error);
    return <Page>{missing ? <EmptyState heading="h1" icon="people" title="You're not in this playgroup" action={<ButtonLink href={href({ page: "playgroups" })}>Your playgroups</ButtonLink>} />
      : <ErrorPanel heading="h1" title="Couldn't load this playgroup" onRetry={query.reload}>{query.error}</ErrorPanel>}</Page>;
  }
  if (!group) return <Page><Loading /></Page>;
  return <Page><Group group={group} reload={query.reload} /></Page>;
}

function Group({ group, reload }: { group: Playgroup; reload: () => void }) {
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  const { toast } = useToast();
  const [tab, setTab] = useState("feed");
  const [open, setOpen] = useState<Open>(null);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  useEffect(() => { document.title = `${group.name} · Multiverse`; return () => { document.title = "Multiverse"; }; }, [group.name]);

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
  return <>
    <section className={styles.hero} aria-labelledby="playgroup-title">
      <DeckArt cards={group.banner ? [group.banner] : null} variant="feature" priority="high">
        <div className={styles.heroContent}>
          <div>
            <Eyebrow>Playgroup · {group.members.length === 1 ? "1 member" : `${group.members.length} members`}</Eyebrow>
            <h1 id="playgroup-title">{group.name}</h1>
          </div>
          <div className={styles.acts}>
            {/* The game browser seats one person against bots, so this opens Play; it can't invite the group yet. */}
            <ButtonLink size={size} variant="primary" href={href({ page: "play" })}>Start a game</ButtonLink>
            <Button size={size} variant="glass" onClick={() => setOpen("invite")}>Invite</Button>
            <Menu icon="more" label="More" variant="glass" size={size} align="end" items={menu} />
          </div>
        </div>
      </DeckArt>
    </section>
    <div className={styles.body}>
      <div>
        <Tabs className={styles.tabs} value={tab} onChange={setTab} tabs={[{ id: "feed", label: "Feed" }, { id: "decks", label: `Decks · ${group.decks.length}` }]} />
        {tab === "feed" ? <>
          {others > 0 && <Composer group={group} onPosted={reload} />}
          {group.feed.length === 0
            ? <EmptyState icon="people" title={others > 0 ? "Nothing here yet" : "Invite your playgroup"} action={others > 0 ? undefined : <Button onClick={() => setOpen("invite")}>Invite</Button>} />
            : <ul className={styles.feed}>{group.feed.map((item, i) => <Item key={`${item.kind}-${"id" in item ? item.id : i}`} item={item}
              onDelete={item.kind === "post" ? () => act(() => api.deletePost(item.id), "Post deleted.") : undefined}
              onReport={item.kind === "post" ? () => setOpen({ report: { kind: "post", id: item.id, handle: item.person.handle } }) : undefined}
              you={group.members.find(m => m.you)?.handle} />)}</ul>}
        </> : group.decks.length === 0
          ? <EmptyState icon="decks" title="No playgroup decks yet" />
          : <ul className={styles.deckGrid}>{group.decks.map(d => <li key={d.slug}>
            <DeckTile href={href({ page: "shared", slug: d.slug })} name={d.name} art={d.commander_art} meta={<>{d.owner} · {d.card_count} cards</>} />
          </li>)}</ul>}
      </div>
      <aside className={styles.side} aria-label="Members">
        <h2>Members</h2>
        <ul className={styles.members}>{group.members.map(m => <li key={m.handle} className={styles.member}>
          <Avatar art={m.avatar} online={m.online} />
          <span className={styles.memberName}><a className={styles.who} href={href({ page: "user", handle: m.handle })}>{m.you ? "you" : m.handle}</a>{m.owner && <span className={styles.small}> · owner</span>}</span>
          {m.online && <span className={styles.small}>online</span>}
          {group.is_owner && !m.you && <Menu icon="more" label={`More for ${m.handle}`} variant="ghost" size="sm" align="end"
            items={[{ id: "remove", label: "Remove from playgroup…", tone: "cut", onSelect: () => setOpen({ remove: m.handle }) }]} />}
        </li>)}</ul>
      </aside>
    </div>

    {open === "invite" && <InviteDialog group={group} onClose={() => setOpen(null)} onChanged={reload} />}
    {open === "edit" && <PlaygroupDialog edit={{ id: group.id, name: group.name, banner: group.banner }} onClose={() => { setOpen(null); reload(); }} />}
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
    {open && typeof open === "object" && "report" in open && <ReportDialog target={open.report} onClose={() => setOpen(null)}
      onReported={() => { setOpen(null); toast("Reported. An admin will review it."); }} />}
  </>;
}

function Composer({ group, onPosted }: { group: Playgroup; onPosted: () => void }) {
  const phone = useIsPhone();
  const [body, setBody] = useState(""), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const text = body.trim();
  async function post(e: FormEvent) {
    e.preventDefault();
    if (!text || busy) return;
    setBusy(true); setError(null);
    try { await api.post(group.id, text); setBody(""); onPosted(); }
    catch (err) { setError(`Couldn't post. ${errorWords(err)}`); }
    setBusy(false);
  }
  return <form className={styles.composer} method="post" onSubmit={post}>
    <TextArea rows={2} maxLength={POST_LENGTH} value={body} disabled={busy} placeholder="Post to the playgroup…" aria-label="Post to the playgroup"
      onChange={e => setBody(e.target.value)} onKeyDown={e => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void post(e); }} />
    <div className={styles.composerRow}>
      <Text size="xs" tone="faint">{body.length > POST_LENGTH - 100 ? `${POST_LENGTH - body.length} characters left` : "Plain text. @handle mentions a member."}</Text>
      <Button size={phone ? "touch" : "sm"} variant="primary" type="submit" disabled={busy || !text}>{busy ? "Posting…" : "Post"}</Button>
    </div>
    {error && <ErrorLine>{error}</ErrorLine>}
  </form>;
}

function Item({ item, you, onDelete, onReport }: { item: FeedItem; you?: string; onDelete?: () => void; onReport?: () => void }) {
  const who = <b>{item.person.handle === you ? "you" : item.person.handle}</b>;
  const deck = "deck" in item ? <a href={href({ page: "shared", slug: item.deck.slug })}><b>{item.deck.name}</b></a> : null;
  const menu: MenuItem[] = item.kind !== "post" ? [] : [
    ...(item.person.handle !== you && onReport ? [{ id: "report", label: "Report post…", onSelect: onReport }] : []),
    ...(item.can_delete && onDelete ? [{ id: "delete", label: "Delete post", tone: "cut" as const, onSelect: onDelete }] : []),
  ];
  return <li className={styles.item}>
    <Avatar art={item.person.avatar} />
    <div>
      {item.kind === "post" ? <>
        <p className={styles.line}>{who}{item.hidden && <Text tone="warn"> · hidden by an admin</Text>}</p>
        <p className={styles.quote}><PostBody body={item.body} /></p>
      </> : item.kind === "joined" ? <p className={styles.line}>{who} joined the playgroup</p>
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
    <div className={styles.itemEnd}>
      <time className={styles.when} dateTime={item.at}>{ago(item.at)}</time>
      {menu.length > 0 && <Menu icon="more" label="Post actions" variant="ghost" size="sm" align="end" items={menu} />}
    </div>
  </li>;
}

const DIFF_SHOWN = 10;
function Diff({ added, cut }: { added: string[]; cut: string[] }) {
  const all = [...added.map(n => ({ n, add: true })), ...cut.map(n => ({ n, add: false }))];
  return <p className={styles.diff}>
    {all.slice(0, DIFF_SHOWN).flatMap((c, i) => [i ? " · " : null, <span key={`${c.add}${c.n}`} className={c.add ? styles.add : styles.cut}>{c.add ? "+" : "−"} {c.n}</span>])}
    {all.length > DIFF_SHOWN && ` · ${all.length - DIFF_SHOWN} more`}
  </p>;
}
