// A deck's comments (contract §19.3): the Comments tab of a shared deck's
// side panel. Plain text, flat, oldest first; @-mentions are emphasised and
// nothing is a link. Loaded only when the tab opens.

import { useEffect, useRef, useState, type FormEvent, type RefObject } from "react";
import { api, errorWords, type DeckComment, type DeckComments } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href, requestSignIn } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { ago } from "../../domain/time.ts";
import { Button, Checkbox, ConfirmDialog, ErrorLine, ErrorPanel, Loading, Menu, type MenuItem, Text, TextArea, useToast } from "../../ui/index.ts";
import { Avatar } from "../../mtg/index.ts";
import { PostBody } from "../playgroups/post.tsx";
import { ReportDialog } from "../safety/SafetyMenu.tsx";
import styles from "./CommentsPanel.module.css";

type Open = { report: DeckComment } | { block: string } | { remove: DeckComment } | null;

/** Why the composer is closed, said plainly (the page never offers what would fail). */
const CLOSED = {
  off: "The owner has turned comments off for this deck.",
  closed: "You can't comment on this deck.",
  suspended: "Your account is suspended, so you can't comment.",
  agent: "Comments are written in the app.",
} as const;

export function CommentsPanel({ slug, onCount }: { slug: string; onCount: (count: number, off: boolean) => void }) {
  const { session } = useSession();
  const { toast } = useToast();
  const [data, setData] = useState<DeckComments | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [open, setOpen] = useState<Open>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const [body, setBody] = useState("");
  const signedIn = session.mode === "local" || !!session.user;

  useEffect(() => {
    let current = true;
    api.comments(slug).then(d => { if (current) { setData(d); setError(null); onCount(d.comments.length, d.off); } },
      e => current && setError(errorWords(e)));
    return () => { current = false; };
  }, [slug, attempt]); // eslint-disable-line react-hooks/exhaustive-deps -- onCount is the page's setter
  // Opening the tab reads what the Inbox said was waiting here.
  useEffect(() => { if (session.user) void api.markCommentsSeen({ slug }).catch(() => {}); }, [slug, session.user]);
  const reload = () => setAttempt(n => n + 1);

  if (error && !data) return <ErrorPanel title="Couldn't load the comments" onRetry={reload}>{error}</ErrorPanel>;
  if (!data) return <Loading />;

  async function setOff(off: boolean) {
    try { await api.setCommentsOff(slug, off); toast(off ? "Comments are off. Only you see the ones here." : "Comments are on."); reload(); }
    catch (e) { toast(`Couldn't turn comments ${off ? "off" : "on"}. ${errorWords(e)}`, { tone: "error" }); }
  }
  function reply(handle: string) {
    setBody(b => `@${handle} ${b.replace(new RegExp(`^@${handle}\\s*`), "")}`);
    requestAnimationFrame(() => { const el = composer.current; if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } });
  }
  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); toast("Comment copied."); } catch { toast("Couldn't copy. Select the text and copy it yourself.", { tone: "error" }); }
  }

  return <div className={styles.panel}>
    {data.is_owner && <Checkbox checked={data.off} onChange={off => void setOff(off)} label="Turn off comments" />}
    {data.can_post ? <Composer slug={slug} avatar={data.avatar} max={data.max_length} body={body} setBody={setBody} inputRef={composer} onPosted={reload} />
      : data.refusal === "signed_out" ? <button type="button" className={styles.prompt} aria-haspopup="dialog" onClick={() => requestSignIn("Sign in to comment")}>Add a comment…</button>
      : <Text size="sm" tone="muted" as="p">{data.is_owner && data.off ? "Comments are off. Only you see these." : CLOSED[data.refusal ?? "closed"]}</Text>}
    {data.off && !data.is_owner ? null : data.comments.length === 0
      ? <Text size="sm" tone="muted" as="p">{data.off ? "No comments." : "No comments yet."}</Text>
      : <ol className={styles.list}>
        {data.comments.map(c => <Comment key={c.id} comment={c} signedIn={signedIn && session.mode === "hosted"}
          onReply={data.can_post && c.author ? () => reply(c.author!.handle) : undefined} onCopy={() => void copy(c.body)}
          onReport={() => setOpen({ report: c })} onBlock={h => setOpen({ block: h })} onDelete={() => setOpen({ remove: c })} />)}
      </ol>}
    {open && "report" in open && <ReportDialog target={{ kind: "comment", id: open.report.id, handle: open.report.author!.handle }} onClose={() => setOpen(null)}
      onReported={() => { setOpen(null); toast("Reported. An admin will review it."); }} />}
    {open && "block" in open && <BlockComment handle={open.block} onClose={() => setOpen(null)} onBlocked={() => { setOpen(null); toast(`Blocked @${open.block}.`); reload(); }} />}
    {open && "remove" in open && <DeleteComment comment={open.remove} onClose={() => setOpen(null)} onDeleted={() => { setOpen(null); toast("Comment deleted."); reload(); }} />}
  </div>;
}

function Composer({ slug, avatar, max, body, setBody, inputRef, onPosted }: {
  slug: string; avatar: DeckComments["avatar"]; max: number; body: string; setBody: (v: string) => void; inputRef: RefObject<HTMLTextAreaElement | null>; onPosted: () => void;
}) {
  const phone = useIsPhone();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const text = body.trim();
  async function post(e: FormEvent) {
    e.preventDefault();
    if (!text || busy) return;
    setBusy(true); setError(null);
    try { await api.comment(slug, text); setBody(""); onPosted(); }
    catch (err) { setError(`Couldn't post the comment. ${errorWords(err)}`); }
    setBusy(false);
  }
  const left = max - body.length;
  return <form className={styles.composer} method="post" onSubmit={post}>
    <Avatar art={avatar} />
    <div className={styles.compose}>
    <TextArea ref={inputRef} rows={2} maxLength={max} value={body} disabled={busy} placeholder="Add a comment…" aria-label="Add a comment"
      onChange={e => setBody(e.target.value)} onKeyDown={e => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void post(e); }} />
    <div className={styles.composerRow}>
      <Text size="xs" tone={left < 50 ? "warn" : "faint"}>{left <= 100 ? `${left} characters left` : "Plain text. @handle mentions someone."}</Text>
      <Button size={phone ? "touch" : "sm"} variant="primary" type="submit" disabled={busy || !text}>{busy ? "Posting…" : "Comment"}</Button>
    </div>
    {error && <ErrorLine>{error}</ErrorLine>}
    </div>
  </form>;
}

function Comment({ comment: c, signedIn, onReply, onCopy, onReport, onBlock, onDelete }: {
  comment: DeckComment; signedIn: boolean; onReply?: () => void; onCopy: () => void; onReport: () => void; onBlock: (handle: string) => void; onDelete: () => void;
}) {
  const other = !!c.author && !c.mine;
  const menu: MenuItem[] = [
    ...(c.author ? [{ id: "copy", label: "Copy text", onSelect: onCopy }] : []),
    ...(onReply && !c.mine ? [{ id: "reply", label: "Reply", onSelect: onReply }] : []),
    ...(other && signedIn ? [
      { id: "report", label: "Report comment…", separated: true, onSelect: onReport },
      { id: "block", label: `Block @${c.author!.handle}…`, tone: "cut" as const, onSelect: () => onBlock(c.author!.handle) },
    ] : []),
    ...(c.can_delete ? [{ id: "delete", label: "Delete comment…", tone: "cut" as const, separated: true, onSelect: onDelete }] : []),
  ];
  return <li className={styles.comment}>
    <Avatar art={c.author?.avatar ?? null} />
    <div className={styles.text}>
      <p className={styles.line}>
        <b>{c.author ? <a className={styles.who} href={href({ page: "user", handle: c.author.handle })}>{c.author.handle}</a> : "Deleted account"}</b>
        <span className={styles.when}>{c.author?.owner ? ", owner" : ""}, <time dateTime={c.created_at}>{ago(c.created_at)}</time></span>
        {c.hidden && <Text size="xs" tone="warn">, hidden while a report is reviewed</Text>}
      </p>
      {c.author ? <p className={styles.body}><PostBody body={c.body} /></p> : <Text size="sm" tone="faint" as="p">This comment's account was deleted.</Text>}
    </div>
    {menu.length > 0 && <Menu icon="more" label="Comment actions" variant="ghost" size="sm" align="end" items={menu} />}
  </li>;
}

function BlockComment({ handle, onClose, onBlocked }: { handle: string; onClose: () => void; onBlocked: () => void }) {
  const phone = useIsPhone();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function block() {
    setBusy(true); setError(null);
    try { await api.block(handle); onBlocked(); } catch (e) { setError(`Couldn't block @${handle}. ${errorWords(e)}`); setBusy(false); }
  }
  return <ConfirmDialog title={`Block @${handle}?`} tone="danger" confirmLabel="Block" cancelLabel="Keep unblocked" busy={busy} sheet={phone} onConfirm={() => void block()} onClose={onClose}>
    <Text as="p">They aren't told. You stop seeing their comments, and they can't comment on your decks, invite you or sit at your table.</Text>
    {error && <ErrorLine>{error}</ErrorLine>}
  </ConfirmDialog>;
}

function DeleteComment({ comment, onClose, onDeleted }: { comment: DeckComment; onClose: () => void; onDeleted: () => void }) {
  const phone = useIsPhone();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function remove() {
    setBusy(true); setError(null);
    try { await api.deleteComment(comment.id); onDeleted(); } catch (e) { setError(`Couldn't delete the comment. ${errorWords(e)}`); setBusy(false); }
  }
  return <ConfirmDialog title="Delete this comment?" tone="danger" confirmLabel="Delete" cancelLabel="Keep it" busy={busy} sheet={phone} onConfirm={() => void remove()} onClose={onClose}>
    <Text as="p">{comment.mine || !comment.author ? "It's removed for everyone." : `@${comment.author.handle}'s comment is removed for everyone. They aren't told.`}</Text>
    {error && <ErrorLine>{error}</ErrorLine>}
  </ConfirmDialog>;
}
