// A post's text, shared by the playgroup page and deck
// comments (§19.3). Kept apart from the page's parts so comments load light.

import type { ReactNode } from "react";
import styles from "./post.module.css";

// Must match the server's mention rule (deck-builder/src/playgroups.ts).
const MENTION = /(?<![\w@])@([a-z0-9_-]{3,24})/gi;

/** A post as plain text (§19.3): mentions are emphasised, nothing is a link. */
export function PostBody({ body }: { body: string }) {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const m of body.matchAll(MENTION)) {
    parts.push(body.slice(at, m.index), <span key={m.index} className={styles.mention}>{m[0]}</span>);
    at = m.index + m[0].length;
  }
  parts.push(body.slice(at));
  return <>{parts}</>;
}
