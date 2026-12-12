import { useWindowScroll } from "../../app/windowScroll.ts";
import styles from "./StandalonePage.module.css";
import { useSession } from "../../app/Session.tsx";
import { RichText } from "../../mtg/index.ts";
import { Page, PageHeader, Stack, Text } from "../../ui/index.ts";
import { LegalFooter } from "./LegalFooter.tsx";
const privacy = `## Privacy policy

We store your provider account identifier, display name, email and optional avatar through Better Auth; your chosen handle; decks, cards, notes, memories, proposals, decisions, activity, settings and saved playtest state; personal-token hashes; sessions and OAuth grants. Provider credentials are used to complete sign-in. We use this data to operate your account and authorize the agents you connect. We make no AI calls and sell no personal data.

Essential HttpOnly session cookies keep you signed in. A short-lived registration cookie carries your invite or claim intent through sign-in. No advertising or analytics cookies are used. Your browser sends IP address and request headers to the service; authentication may store session IP/user-agent metadata. Rate limits use temporary in-memory identifiers.

We record operational request and tool logs with timestamps, request IDs, account IDs, client labels, route or tool names, status and duration. We omit request bodies, query strings, cookies, credentials, tool arguments/results and raw IP addresses. Normal health probes are not logged. Railway retains these logs for up to 7 days on the current Hobby plan; the operator does not export them to a separate long-term log store.

Hosted infrastructure is provided by Railway. Discord or Google handles identity under its own policy. Multiverse serves card images and symbols. If an image is missing, our server requests it from Scryfall without forwarding your IP address, cookies or referrer. Agents you connect receive data you authorize them to read; their providers have their own policies.

Data is kept until you delete it or your account. Settings offers a JSON account export, including Archidekt deck text, and permanent account deletion. Deletion removes your owned service records and credentials immediately. Authorship in other accounts’ content and spent invite records is retained under a deleted-account identity. Local storage keeps the newest 14 backup snapshots. After a successful bucket upload, automatic retention keeps the newest backup for each of the last 14 UTC days and each of the last 6 UTC calendar months, plus the newest uploaded snapshot. Retention resumes on the next successful upload after a failure. Restoring an older backup may require repeating deletion. Deliberate pre-change recovery archives are outside automatic retention: the operator reviews them for manual deletion after at least 30 days, verified recovery and an independent backup, keeping them longer when rollback is still needed. A quarantined pre-launch owner-only archive awaits the owner's offline archival review. Contact the operator for assistance. The final administrator must arrange another administrator before deleting their account.

This policy may change as the service evolves. Contact the operator with privacy questions. Updated 2026-10-25.`;
const terms = `## Terms of use

This free, invite-only deck-building tool is provided as is, without warranties of availability, accuracy, fitness or uninterrupted service. Keep exports of work you cannot afford to lose. Card prices are daily estimates, not offers, valuations or guarantees. You remain responsible for checking card rules and deck legality.

You retain rights to your content. You permit the operator to store and process it solely to provide the service, including delivering it to agents you authorize. Keep credentials private, connect only agents you trust, and do not abuse the service or attempt to access another account. The operator may suspend abusive access and contact you about service operation.

You may export your data and delete your account from Settings. Deletion and backup retention are described in the privacy policy. This service is not affiliated with or endorsed by Wizards of the Coast, Scryfall, Discord, Google, Anthropic or OpenAI. Magic: The Gathering and related marks belong to their owners. Use is subject to the Wizards of the Coast Fan Content Policy. Updated 2026-10-25.`;
export function LegalPage({page}:{page:"privacy"|"terms"}) {
  useWindowScroll();
  const {session}=useSession();
  return <main id="main-content" tabIndex={-1} className={styles.page}><Page width="md" header={<PageHeader title={page === "privacy" ? "Privacy" : "Terms"} />}><Stack gap={6}><Text>Operator: {session.legal?.operator_name}. Contact: {session.legal?.contact_email}.</Text><RichText text={page === "privacy" ? privacy : terms} /><a href="/">Back to Multiverse</a><LegalFooter /></Stack></Page></main>;
}
