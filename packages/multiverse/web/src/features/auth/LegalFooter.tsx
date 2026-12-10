import { calendarDate } from "../../domain/time.ts";
import styles from "./LegalFooter.module.css";

// Required notice: https://company.wizards.com/en/legal/fancontentpolicy (§2).
/** The site footer: legal links, the Fan Content notice and where card data comes from. */
export function LegalFooter({ asOf, className }: { asOf?: string | null; className?: string }) {
  return <footer className={className ? `${styles.footer} ${className}` : styles.footer}>
    <nav className={styles.links} aria-label="Legal"><a href="/privacy">Privacy</a><a href="/terms">Terms</a></nav>
    <p>Multiverse is unofficial Fan Content permitted under the Fan Content Policy. Not approved/endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC.</p>
    <p>Card data and images from Scryfall. Prices are daily estimates from Scryfall bulk data{asOf ? `, as of ${calendarDate(asOf)}` : ""}.</p>
  </footer>;
}
