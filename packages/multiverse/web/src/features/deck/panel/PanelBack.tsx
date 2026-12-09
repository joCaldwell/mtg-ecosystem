import type { Ref } from "react";
import { Icon, IconButton } from "../../../ui/index.ts";
import { useDeckUi } from "../DeckUi.tsx";
import { panelViewLabel } from "../panelViews.ts";
import styles from "./PanelBack.module.css";

/** The icon-only arrow leaves room for long names and announces the previous view. */
export function PanelBack({ backRef, fromReview }: { backRef: Ref<HTMLButtonElement>; fromReview?: boolean }) {
  const ui = useDeckUi();
  const destination = ui.reviewing && !fromReview ? "Review" : panelViewLabel(ui.tab);
  return (
    <IconButton ref={backRef} label={`Back to ${destination}`} className={styles.back} onClick={fromReview ? ui.closeReview : () => ui.openCardPanel(null)}>
      <Icon name="back" />
    </IconButton>
  );
}
