// The queue: one entry per open proposal that still has something pending,
// one per pending document edit, one per playgroup invite or unread
// mention (§18.8), and one per unread deck comment (§19.3). Pure, so the
// page only arranges it.

import type { CommentNotice, DocumentEdit, Inbox, PlaygroupInvite, PlaygroupMention, Proposal } from "../../api/client.ts";
import { editDiff, isTextEdit } from "../../domain/documents.ts";
import { pendingItems } from "../../domain/inbox.ts";
import { parseServerTime } from "../../domain/time.ts";

export type Entry =
  | { key: string; type: "proposal"; created_at: string; proposal: Proposal }
  | { key: string; type: "edit"; created_at: string; edit: DocumentEdit }
  | { key: string; type: "invite"; created_at: string; invite: PlaygroupInvite }
  | { key: string; type: "mention"; created_at: string; mention: PlaygroupMention }
  | { key: string; type: "comment"; created_at: string; comment: CommentNotice };

/** Oldest first: it is a queue, and the stalest request is the one waiting longest. */
export function inboxEntries(inbox: Inbox): Entry[] {
  const entries: Entry[] = [
    ...inbox.proposals
      .filter((p) => p.status === "open" && pendingItems(p).length > 0)
      .map((proposal): Entry => ({ key: `proposal-${proposal.id}`, type: "proposal", created_at: proposal.created_at, proposal })),
    ...inbox.document_edits
      .filter((e) => e.status === "pending" && (e.group_id == null || e.group_id === e.id))
      .map((edit): Entry => ({ key: `edit-${edit.id}`, type: "edit", created_at: edit.created_at, edit })),
    ...inbox.playgroups.invites.map((invite): Entry => ({ key: `invite-${invite.id}`, type: "invite", created_at: invite.created_at, invite })),
    ...inbox.playgroups.mentions.map((mention): Entry => ({ key: `mention-${mention.post_id}`, type: "mention", created_at: mention.created_at, mention })),
    ...inbox.comments.map((comment): Entry => ({ key: `comment-${comment.comment_id}`, type: "comment", created_at: comment.created_at, comment })),
  ];
  return entries.sort((a, b) => parseServerTime(a.created_at) - parseServerTime(b.created_at));
}

/** One phrase for what a document edit does, for the list. */
export function describeEdit(edit: DocumentEdit): string {
  if (isTextEdit(edit)) {
    const lines = editDiff(edit);
    const added = lines.filter((l) => l.kind === "add").length;
    const removed = lines.filter((l) => l.kind === "del").length;
    const parts = [added && `${added} ${added === 1 ? "line" : "lines"} added`, removed && `${removed} removed`].filter(Boolean);
    return parts.length ? parts.join(", ") : "no change to the text";
  }
  return edit.kind === "engine_remove" ? "removes an engine" : "defines an engine";
}

export { plainText } from "../../domain/inbox.ts";
