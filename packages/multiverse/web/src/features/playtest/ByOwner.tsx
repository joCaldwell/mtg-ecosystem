import { useId, type ReactNode } from "react";
import { byOwner, type Owner } from "./boardFixes.ts";
import styles from "./PlaytestRules.module.css";

function Part({ from, children }: { from: Owner | undefined; children: ReactNode }) {
  const id = useId();
  return <div>
    {from && <h4 id={id} className={styles.owner}>{from.name}</h4>}
    <ul className={styles.list} aria-labelledby={from && id}>{children}</ul>
  </div>;
}
/** A list with your cards first, then each other player's under their name. */
export const ByOwner = <T extends { from?: Owner }>({ all, children }: { all: readonly T[]; children: (item: T) => ReactNode }) =>
  <>{byOwner(all).map(({ from, mine }) => <Part key={from?.seat ?? 0} from={from}>{mine.map(children)}</Part>)}</>;
