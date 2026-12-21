import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { api, errorWords, type Playgroup } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href } from "../../app/routes.ts";
import { clockTime, dayLabel } from "../../domain/time.ts";
import { Avatar, CardRef } from "../../mtg/index.ts";
import { Button, Dialog, ErrorLine, Menu, Text, TextArea } from "../../ui/index.ts";
import { CommanderSearch } from "../decks/index.ts";
import { PostBody } from "./post.tsx";
import styles from "./Chat.module.css";

type Message = Playgroup["messages"][number];
const LIMIT = 1000;

// Only turn deck references into links when the current reader can see that
// deck in this group. Comments and arbitrary URLs stay plain text.
function MessageBody({ body, decks }: { body: string; decks: Playgroup["decks"] }) {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const match of body.matchAll(/\[\[([^\[\]\n]+)\]\]|(?<!\S)(?:https?:\/\/[^\s/]+)?\/d\/([\w-]+)(?=$|[\s.,!?)])/gi)) {
    const [raw, card, slug] = match;
    const deck = slug && (raw.startsWith("/") || raw.startsWith(location.origin + "/"))
      ? decks.find(d => d.slug === slug) : undefined;
    if (!deck && !card?.trim()) continue;
    parts.push(<PostBody key={`text${at}`} body={body.slice(at, match.index)} />);
    parts.push(deck ? <a key={match.index} href={href({ page: "shared", slug: deck.slug })}>{deck.name}</a>
      : <CardRef key={match.index} name={card.trim()} />);
    at = match.index + raw.length;
  }
  return <>{parts}<PostBody body={body.slice(at)} /></>;
}

export function Chat({ group, active, reload, onDelete, onReport }: {
  group: Playgroup; active: boolean; reload: () => void; onDelete: (id: number) => void; onReport: (message: Message) => void;
}) {
  const phone = useIsPhone(), size = phone ? "touch" : "sm";
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [behind, setBehind] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const last = group.messages.at(-1)?.id;
  const viewed = useRef(last);
  const you = group.members.find(m => m.you)?.handle;
  const others = group.members.filter(m => !m.you);
  function latest() {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
    follow.current = true;
    viewed.current = last;
    setBehind(false);
  }
  useLayoutEffect(() => {
    if (!active) return;
    if (follow.current) latest();
    else setBehind(last !== viewed.current);
  }, [last, active]);

  function insert(value: string) {
    const field = input.current;
    if (!field || busy) return;
    const before = body.slice(0, field.selectionStart);
    const prefix = before + (before && !/\s$/.test(before) ? " " : "") + value + " ";
    const next = prefix + body.slice(field.selectionEnd);
    if (next.length > LIMIT) return setError("Make room in your message before adding that.");
    setBody(next);
    setError(null);
    requestAnimationFrame(() => {
      field.focus();
      field.setSelectionRange(prefix.length, prefix.length);
    });
  }

  async function send() {
    const text = body.trim();
    if (!text || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.post(group.id, text);
      setBody("");
      follow.current = true;
      reload();
    } catch (e) { setError(`Couldn't send. ${errorWords(e)}`); }
    finally { setBusy(false); }
  }

  return <>
    <div className={styles.log} ref={log} role="log" aria-label="Group messages" onScroll={e => {
      const el = e.currentTarget;
      follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
      if (follow.current) { viewed.current = last; setBehind(false); }
    }}>
      {!group.messages.length && <p className={styles.empty}>{others.length
        ? "Start the conversation with your playgroup."
        : "Leave a welcome message for the first players to join."}</p>}
      {group.messages.map(m => <article key={m.id} className={styles.message}>
        <Avatar art={m.person.avatar} />
        <div>
          <strong>{m.person.handle === you ? "You" : m.person.handle}</strong>
          <time dateTime={m.at}>{dayLabel(m.at)} · {clockTime(m.at)}</time>
          {m.hidden && <Text tone="warn"> (hidden by an admin)</Text>}
          <p><MessageBody body={m.body} decks={group.decks} /></p>
        </div>
        <Menu icon="more" label="Message actions" variant="ghost" size="sm" align="end" items={[
          ...(m.person.handle !== you ? [{ id: "report", label: "Report message…", onSelect: () => onReport(m) }] : []),
          ...(m.can_delete ? [{ id: "delete", label: "Delete message", tone: "cut" as const, onSelect: () => onDelete(m.id) }] : []),
        ]} />
      </article>)}
    </div>
    {behind && <Button size="sm" onClick={latest}>Jump to latest</Button>}
    <form className={styles.composer} onSubmit={e => { e.preventDefault(); void send(); }}>
      <TextArea ref={input} autosize rows={1} maxLength={LIMIT} value={body} readOnly={busy}
        aria-label="Message playgroup" placeholder={`Message ${group.name}…`} onChange={e => setBody(e.target.value)}
        onKeyDown={e => {
          if (e.key === "Enter" && !e.nativeEvent.isComposing && !e.shiftKey && (!phone || e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            void send();
          }
        }} />
      <div className={styles.tools}>
        <Button size={size} variant="ghost" disabled={busy} onClick={() => setPicking(true)}>Card</Button>
        {!!group.decks.length && <Menu size={size} variant="ghost" label="Deck" items={group.decks.map(deck => ({
          id: deck.slug, label: <span className={styles.option}>{deck.name} · {deck.owner}</span>,
          onSelect: () => insert(href({ page: "shared", slug: deck.slug })),
        }))} />}
        {!!others.length && <Menu size={size} variant="ghost" label="@" ariaLabel="Mention" items={others.map(m => ({
          id: m.handle, label: `@${m.handle}`, onSelect: () => insert(`@${m.handle}`),
        }))} />}
        <Button size={phone ? "touch" : "md"} variant="primary" type="submit" disabled={busy || !body.trim()}>Send</Button>
      </div>
    </form>
    {body.length > LIMIT - 100 && <Text size="xs" tone="faint">{LIMIT - body.length} characters left</Text>}
    {error && <ErrorLine>{error}</ErrorLine>}
    {picking && <Dialog title="Add a card" width="md" placement={phone ? "sheet" : "center"} onClose={() => setPicking(false)}>
      <CommanderSearch anyCard autoFocus label="Search for a card" onPick={card => {
        setPicking(false);
        insert(`[[${card.name}]]`);
      }} />
    </Dialog>}
  </>;
}
