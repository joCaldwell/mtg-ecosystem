import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useDeckList } from "../DeckListStore.tsx";
import type { CardMark } from "../../../domain/marks.ts";
import styles from "./Mark.module.css";

export type MarkKind = "memory" | "unplayable" | "illegal";

// What each marker says: a row's marker is named with it, and the legend
// under the list prints it beside the same shape. Its native hover label is
// that name and nothing more (owner rule, 2026-10-29).
const LABEL = { memory: "Memory linked", unplayable: "Not playable in live games yet" };
export const markLabel = (kind: MarkKind, format: string) => kind === "illegal" ? `Not legal in ${formatOf(format).name}` : LABEL[kind];

/** A small marker on a card row. Shape as well as colour tells them apart.
 *  `decorative` when its words are printed beside it, as in the legend. */
export function Mark({ kind, decorative }: { kind: MarkKind; decorative?: boolean }) {
  const { state } = useDeckList();
  const label = markLabel(kind, state.deck.format);
  const cls = `${styles.mark} ${styles[kind]}`;
  return decorative
    ? <i className={cls} aria-hidden="true" />
    : <i className={cls} role="img" aria-label={label} title={label} />;
}

/** Every marker one card carries. */
export function Marks({ mark }: { mark: CardMark }) {
  return <>{mark.illegal && <Mark kind="illegal" />}{mark.unplayable && <Mark kind="unplayable" />}{!!mark.memories && <Mark kind="memory" />}</>;
}
