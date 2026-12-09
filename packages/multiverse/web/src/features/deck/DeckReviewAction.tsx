import { Button, ButtonLink } from "../../ui/index.ts";
import styles from "./DeckReviewAction.module.css";

export function DeckReviewAction({ count, ...action }: { count: number } & ({ onOpen: (invoker: HTMLButtonElement) => void } | { href: string })) {
  if (!count) return null;
  const props = { variant: "ghost", size: "sm", className: styles.control, "aria-label": `Review ${count} ${count === 1 ? "change" : "changes"}` } as const;
  const label = <>Review <span>{count}</span></>;
  return "href" in action
    ? <ButtonLink {...props} href={action.href}>{label}</ButtonLink>
    : <Button {...props} onClick={event => action.onOpen(event.currentTarget)}>{label}</Button>;
}
