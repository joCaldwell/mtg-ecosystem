// A playgroup invite or mention, or a deck comment, in the Inbox (§18.8,
// §19.3): answer it or open it here.

import { useState } from "react";
import { api, errorWords, type CommentNotice, type PlaygroupInvite, type PlaygroupMention } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { href, navigate } from "../../app/routes.ts";
import { ago } from "../../domain/time.ts";
import { Button, ButtonLink, ErrorLine, Stack, Text } from "../../ui/index.ts";
import styles from "./InboxPage.module.css";

export function InviteDetail({ invite }: { invite: PlaygroupInvite }) {
  const size = useIsPhone() ? "touch" : "md";
  const { reload } = useInbox();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function answer(join: boolean) {
    setBusy(true); setError(null);
    try {
      const { playgroup_id } = await api.answerPlaygroupInvite(invite.id, join);
      reload();
      if (playgroup_id) navigate({ page: "playgroup", id: playgroup_id });
    } catch (e) { setError(`Couldn't ${join ? "join" : "decline"}. ${errorWords(e)}`); setBusy(false); reload(); }
  }
  return <Stack gap={4} className={styles.playgroupDetail}>
    <Text as="h2" size="lg" weight="bold">{invite.invited_by} invited you to {invite.playgroup}</Text>
    <Text as="p" tone="soft">{invite.members === 1 ? "1 member" : `${invite.members} members`} · {ago(invite.created_at)}</Text>
    <div className={styles.playgroupActs}>
      <Button size={size} variant="primary" disabled={busy} onClick={() => void answer(true)}>Join playgroup</Button>
      <Button size={size} variant="ghost" disabled={busy} onClick={() => void answer(false)}>Decline</Button>
    </div>
    <Text as="p" size="xs" tone="faint">Members see your playgroup decks and when you're online.</Text>
    {error && <ErrorLine>{error}</ErrorLine>}
  </Stack>;
}

export function MentionDetail({ mention }: { mention: PlaygroupMention }) {
  const size = useIsPhone() ? "touch" : "md";
  const { reload } = useInbox();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function read() {
    setBusy(true); setError(null);
    try { await api.markMentionsSeen({ post_id: mention.post_id }); reload(); }
    catch (e) { setError(`Couldn't mark it read. ${errorWords(e)}`); setBusy(false); }
  }
  return <Stack gap={4} className={styles.playgroupDetail}>
    <Text as="h2" size="lg" weight="bold">{mention.author} mentioned you in {mention.playgroup}</Text>
    <Text as="p" className={styles.mentionBody}>{mention.body}</Text>
    <Text as="p" size="xs" tone="faint">{ago(mention.created_at)}</Text>
    <div className={styles.playgroupActs}>
      <ButtonLink size={size} variant="primary" href={href({ page: "playgroup", id: mention.playgroup_id })}>Open playgroup</ButtonLink>
      <Button size={size} variant="ghost" disabled={busy} onClick={() => void read()}>Mark as read</Button>
    </div>
    {error && <ErrorLine>{error}</ErrorLine>}
  </Stack>;
}

export function CommentDetail({ comment }: { comment: CommentNotice }) {
  const size = useIsPhone() ? "touch" : "md";
  const { reload } = useInbox();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function read() {
    setBusy(true); setError(null);
    try { await api.markCommentsSeen({ comment_id: comment.comment_id }); reload(); }
    catch (e) { setError(`Couldn't mark it read. ${errorWords(e)}`); setBusy(false); }
  }
  return <Stack gap={4} className={styles.playgroupDetail}>
    <Text as="h2" size="lg" weight="bold">{comment.author} {comment.mention ? "mentioned you on" : "commented on"} {comment.deck}</Text>
    <Text as="p" className={styles.mentionBody}>{comment.body}</Text>
    <Text as="p" size="xs" tone="faint">{ago(comment.created_at)}</Text>
    <div className={styles.playgroupActs}>
      <ButtonLink size={size} variant="primary" href={href({ page: "shared", slug: comment.slug, comments: true })}>Open comments</ButtonLink>
      <Button size={size} variant="ghost" disabled={busy} onClick={() => void read()}>Mark as read</Button>
    </div>
    {error && <ErrorLine>{error}</ErrorLine>}
  </Stack>;
}
