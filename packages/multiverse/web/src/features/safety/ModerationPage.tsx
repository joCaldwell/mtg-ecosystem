// The admin's report queue (contract §19.6): open reports grouped by what they
// name, with the reported words themselves. Every action is logged with a reason.

import { useId, useState, type FormEvent } from "react";
import { api, errorWords, type ModerationAction, type ModerationQueue } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href } from "../../app/routes.ts";
import { Box, Button, Chip, Dialog, EmptyState, ErrorLine, ErrorPanel, Field, Loading, Page, PageHeader, Row, Stack, Text, TextField } from "../../ui/index.ts";
import styles from "./ModerationPage.module.css";

type Target = ModerationQueue["targets"][number];
const ACTIONS: Record<ModerationAction, { label: string; detail: (t: Target) => string; danger?: true }> = {
  dismiss: { label: "Dismiss", detail: t => `Closes these reports${t.hidden ? " and shows it again" : ""}.` },
  hide: { label: "Hide", detail: t => HIDE[t.kind](t) },
  suspend: { label: "Suspend", detail: t => `@${t.owner.handle} can read, export and delete their account, and change nothing else.`, danger: true },
  ban: { label: "Ban", detail: t => `@${t.owner.handle} is signed out, their shared decks are hidden, and none of their sign-ins can make an account again.`, danger: true },
};
const HIDE: Record<Target["kind"], (t: Target) => string> = {
  deck: () => "Only its owner and admins can open this deck.",
  profile: t => `@${t.owner.handle}'s profile and public decks are hidden from everyone else.`,
  post: t => `Only @${t.owner.handle} still sees this post.`,
  comment: t => `Only @${t.owner.handle} still sees this comment.`,
  playgroup: () => "Its members see it named \"Playgroup\", and its invite links stop working.",
};
const KIND_WORDS: Record<Target["kind"], string> = { deck: "Deck", profile: "Profile", post: "Playgroup post", comment: "Deck comment", playgroup: "Playgroup name" };
/** What was reported, in a few words. */
const named = (t: Target) => t.kind === "deck" ? t.deck?.name ?? "A deleted deck" : t.kind === "post" || t.kind === "comment" ? `@${t.owner.handle}'s ${t.kind}`
  : t.kind === "playgroup" ? t.playgroup?.name ?? "A deleted playgroup" : `@${t.owner.handle}`;
const REASON_WORDS: Record<string, string> = { hate: "Hate or slurs", harassment: "Harassment", sexual: "Sexual content", spam: "Spam", other: "Other" };

export function ModerationPage() {
  const query = useQuery(() => api.moderationQueue(), []);
  const [acting, setActing] = useState<{ target: Target; action: ModerationAction } | null>(null);
  const queue = query.data;
  return (
    <Page width="md" header={<PageHeader title="Reports" meta={queue ? `${queue.targets.length ? `${queue.targets.length} open. ` : ""}${queue.threshold} reporters hide a target until you review it.` : undefined} />}>
      {query.error && !queue && <ErrorPanel title="Couldn't load the reports" onRetry={query.reload}>{query.error}</ErrorPanel>}
      {query.loading && !queue && <Loading />}
      {queue && queue.targets.length === 0 && <EmptyState icon="check" title="No open reports" />}
      {queue && queue.targets.length > 0 && <ul className={styles.list}>
        {queue.targets.map(t => <li key={t.id}><Box><Stack gap={4}>
          <Row gap={3} wrap>
            <Text weight="bold">{named(t)}</Text>
            <Chip>{KIND_WORDS[t.kind]}</Chip>
            {t.hidden && <Chip tone="warn">Hidden</Chip>}
            {t.owner.standing !== "active" && <Chip tone="cut">{t.owner.standing === "banned" ? "Banned" : "Suspended"}</Chip>}
          </Row>
          <Text tone="muted" as="p">
            {t.kind === "deck" ? <>By {t.owner.display_name} @{t.owner.handle}{t.deck?.slug && <>, <a href={href({ page: "shared", slug: t.deck.slug })}>Open deck</a></>}</>
              : t.kind === "post" ? <>In {t.post?.playgroup ?? "a deleted playgroup"}</>
              : t.kind === "comment" ? <>On {t.comment?.deck ?? "a deleted deck"}</>
              : t.kind === "playgroup" ? <>Owner {t.owner.display_name} @{t.owner.handle}</>
              : <>Display name: {t.owner.display_name}</>}
          </Text>
          {t.deck?.thesis && <blockquote className={styles.quote}>{t.deck.thesis}</blockquote>}
          {t.post && <blockquote className={styles.quote}>{t.post.body}</blockquote>}
          {t.comment && <blockquote className={styles.quote}>{t.comment.body}</blockquote>}
          <ul className={styles.reports}>
            {t.reports.map((r, i) => <li key={i}><Text>{REASON_WORDS[r.reason] ?? r.reason}</Text> <Text tone="faint" size="sm">{r.reporter}, {r.created_at}</Text>
              {r.note && <Text as="p" tone="muted" size="sm">{r.note}</Text>}</li>)}
          </ul>
          <Row gap={3} wrap>
            {(Object.keys(ACTIONS) as ModerationAction[]).filter(a => !(a === "hide" && t.hidden)).map(a =>
              <Button key={a} size="sm" variant={a === "dismiss" ? "ghost" : "default"} tone={ACTIONS[a].danger ? "cut" : undefined} onClick={() => setActing({ target: t, action: a })}>{ACTIONS[a].label}</Button>)}
          </Row>
        </Stack></Box></li>)}
      </ul>}
      {acting && <ActionDialog {...acting} onClose={() => setActing(null)} onDone={() => { setActing(null); query.reload(); }} />}
    </Page>
  );
}

function ActionDialog({ target, action, onClose, onDone }: { target: Target; action: ModerationAction; onClose: () => void; onDone: () => void }) {
  const formId = useId();
  const [reason, setReason] = useState(""), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const spec = ACTIONS[action], name = named(target);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    if (!reason.trim()) return setError("Say why, for the log.");
    setBusy(true); setError(null);
    try { await api.moderate(target.id, action, reason.trim()); onDone(); }
    catch (err) { setError(`That didn't go through. ${errorWords(err)}`); setBusy(false); }
  }
  const title = action === "suspend" || action === "ban" ? `${spec.label} @${target.owner.handle}?` : `${spec.label} reports on ${name}?`;
  return (
    <Dialog title={title} width="sm" busy={busy} onClose={onClose}
      footer={<><Button variant="ghost" disabled={busy} onClick={onClose} data-autofocus={spec.danger ? "" : undefined}>{spec.danger ? "Keep account active" : "Cancel"}</Button>
        <Button variant="primary" tone={spec.danger ? "cut" : undefined} type="submit" form={formId} disabled={busy}>{spec.label}</Button></>}>
      <form id={formId} method="post" onSubmit={submit}><Stack gap={5}>
        <Text as="p">{spec.detail(target)}</Text>
        <Field label="Reason, for the log"><TextField value={reason} maxLength={500} disabled={busy} onChange={e => setReason(e.target.value)} data-autofocus={spec.danger ? undefined : ""} /></Field>
        {error && <ErrorLine>{error}</ErrorLine>}
      </Stack></form>
    </Dialog>
  );
}
