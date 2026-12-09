import { editTitle } from "../../domain/documents.ts";
import { proposer } from "../../domain/changeReview.ts";
import { ago } from "../../domain/time.ts";
import type { MouseEvent } from "react";
import { Chip } from "../../ui/index.ts";
import { describeEdit, plainText, type Entry } from "./entries.ts";
import styles from "./InboxEntry.module.css";

function parts(entry: Entry) {
  if (entry.type === "changes") {
    const names = [...new Set(entry.proposals.map((p) => proposer(p).name))];
    const latest = entry.proposals[entry.proposals.length - 1];
    return {
      chip: "Changes",
      where: entry.deckName,
      author: names.length > 2 ? `${names[0]} and ${names.length - 1} others` : names.join(" and "),
      title: `${entry.count} ${entry.count === 1 ? "change" : "changes"} waiting`,
      sub: latest.summary ? plainText(latest.summary) : "no summary given",
    };
  }
  if (entry.type === "invite") {
    const { invite } = entry;
    return { chip: "Invite", where: invite.playgroup, author: invite.invited_by, title: `Join ${invite.playgroup}?`,
      sub: invite.members === 1 ? "1 member" : `${invite.members} members` };
  }
  if (entry.type === "mention") {
    const { mention } = entry;
    return { chip: "Mention", where: mention.playgroup, author: mention.author, title: mention.body, sub: "mentioned you" };
  }
  if (entry.type === "comment") {
    const { comment } = entry;
    return { chip: comment.mention ? "Mention" : "Comment", where: comment.deck, author: comment.author, title: comment.body,
      sub: comment.mention ? "mentioned you" : "commented on your deck" };
  }
  const { edit } = entry;
  return {
    chip: edit.kind === "profile" ? "About you edit" : "Brief edit",
    where: edit.deck_name ?? "About you",
    author: edit.author_display ?? edit.author,
    title: editTitle(edit),
    sub: describeEdit(edit),
  };
}

/** One row of the queue. */
export function InboxEntry({ entry, selected, onSelect, href }: { entry: Entry; selected: boolean; onSelect: () => void; href?: string }) {
  const p = parts(entry);
  const Tag = href ? "a" : "button";
  return (
    <Tag
      href={href}
      type={href ? undefined : "button"}
      data-entry
      className={styles.entry}
      aria-current={selected ? "true" : undefined}
      onClick={(e: MouseEvent) => {
        if (!e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && e.button === 0) onSelect();
      }}
    >
      <span className={styles.top}>
        <Chip>{p.chip}</Chip>
        <span className={styles.where}>{p.where}</span>
        <span className={styles.when}>{ago(entry.created_at)}</span>
      </span>
      <span className={styles.title}>{p.title}</span>
      <span className={styles.top}>
        <span className={styles.author}>{p.author}</span>
        <span className={styles.sub}>· {p.sub}</span>
      </span>
    </Tag>
  );
}
