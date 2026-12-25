// Report and block, wherever another person's handle shows (contract §19.2,
// §19.6). Never on your own deck or profile; once reported, it says so.

import { useEffect, useId, useState, type FormEvent } from "react";
import { api, errorWords, type Relations, type ReportReason } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, type ButtonProps, Chip, ConfirmDialog, Dialog, ErrorLine, Field, Menu, type MenuItem, Select, Stack, Text, TextArea, useToast } from "../../ui/index.ts";

const REASONS: Array<{ value: ReportReason; label: string }> = [
  { value: "hate", label: "Hate or slurs" },
  { value: "harassment", label: "Harassment or threats" },
  { value: "sexual", label: "Sexual content" },
  { value: "spam", label: "Spam or scams" },
  { value: "other", label: "Something else" },
];

type Open = { report: "deck" | "profile" } | { block: true } | null;

/** `extra` items (a profile's Copy link) lead the menu, and stand alone while
 *  the viewer's relations load or when there is no one to report. */
export function SafetyMenu({ handle, slug, deckName, size, extra = [], variant = "ghost" }: { handle: string; slug?: string; deckName?: string; size?: ButtonProps["size"]; extra?: MenuItem[]; variant?: "ghost" | "glass" }) {
  const { toast } = useToast(), phone = useIsPhone();
  const [relations, setRelations] = useState<Relations | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const hosted = useSession().session.mode === "hosted"; // one local user has no one to report
  useEffect(() => {
    let current = true;
    setRelations(null);
    if (!hosted) return;
    // Silent on failure: the page reads fine without these actions.
    api.relations(slug ? { slug } : { handle }).then(r => current && setRelations(r), () => {});
    return () => { current = false; };
  }, [slug, handle, hosted]);
  // One Menu in one place, so a menu opened while relations load stays open when they arrive.
  const rel = relations && !relations.self ? relations : null;
  async function unblock() {
    if (!rel) return;
    try { setRelations({ ...rel, blocked: (await api.unblock(handle)).blocked.some(b => b.handle === handle) }); toast(`Unblocked @${handle}.`); }
    catch (e) { toast(`Couldn't unblock @${handle}. ${errorWords(e)}`, { tone: "error", action: { label: "Try again", onAction: () => void unblock() } }); }
  }
  const items: MenuItem[] = !rel ? extra : [
    ...extra,
    ...(slug ? [{ id: "deck", label: rel.reported_deck ? "Deck reported" : "Report deck…", disabled: rel.reported_deck, onSelect: () => setOpen({ report: "deck" as const }) }] : []),
    { id: "profile", label: rel.reported_profile ? `@${handle} reported` : `Report @${handle}…`, disabled: rel.reported_profile, separated: extra.length > 0, onSelect: () => setOpen({ report: "profile" }) },
    rel.blocked
      ? { id: "unblock", label: `Unblock @${handle}`, separated: true, onSelect: () => void unblock() }
      : { id: "block", label: `Block @${handle}…`, tone: "cut", separated: true, onSelect: () => setOpen({ block: true }) },
  ];
  if (!items.length) return null;
  const reported = rel && (slug ? rel.reported_deck : rel.reported_profile);
  return <>
    {reported && <Chip>Reported</Chip>}
    {rel?.blocked && <Chip>Blocked</Chip>}
    <Menu icon="more" label="More" variant={variant} size={size ?? (phone ? "touch" : "sm")} align="end" items={items} />
    {rel && open && "report" in open && <ReportDialog target={open.report === "deck" ? { kind: "deck", slug: slug!, name: deckName, handle } : { kind: "profile", handle }}
      onClose={() => setOpen(null)}
      onReported={() => { setRelations({ ...rel, ...(open.report === "deck" ? { reported_deck: true } : { reported_profile: true }) }); setOpen(null); toast("Reported. An admin will review it."); }} />}
    {rel && open && "block" in open && <BlockDialog handle={handle} onClose={() => setOpen(null)}
      onBlocked={() => { setRelations({ ...rel, blocked: true }); setOpen(null); toast(`Blocked @${handle}.`); }} />}
  </>;
}

/** What can be reported (§19.6). A post or comment names its author; a playgroup's name names no one. */
export type ReportTarget =
  | { kind: "deck"; slug: string; name?: string; handle: string }
  | { kind: "profile"; handle: string }
  | { kind: "post"; id: number; handle: string }
  | { kind: "comment"; id: number; handle: string }
  | { kind: "playgroup"; id: number; name: string };

const REPORT_TITLE = (t: ReportTarget) => t.kind === "deck" ? `Report ${t.name ?? "this deck"}` : t.kind === "profile" ? `Report @${t.handle}`
  : t.kind === "post" || t.kind === "comment" ? `Report @${t.handle}'s ${t.kind}` : `Report the name ${t.name}`;
const REPORT_FOR = { deck: "For the deck's name or its words.", profile: "For their handle or display name.", post: "For what the post says.", comment: "For what the comment says.", playgroup: "For the playgroup's name." };

export function ReportDialog({ target, onClose, onReported }: { target: ReportTarget; onClose: () => void; onReported: () => void }) {
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  const formId = useId();
  const [reason, setReason] = useState<ReportReason | "">(""), [note, setNote] = useState("");
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    if (!reason) return setError("Choose what's wrong.");
    setBusy(true); setError(null);
    try {
      const t = target;
      await api.report(t.kind === "deck" ? { kind: t.kind, slug: t.slug, reason, note } : t.kind === "profile" ? { kind: t.kind, handle: t.handle, reason, note } : { kind: t.kind, id: t.id, reason, note });
      onReported();
    } catch (err) { setError(`Couldn't send the report. ${errorWords(err)}`); setBusy(false); }
  }
  return (
    <Dialog title={REPORT_TITLE(target)} width="sm" busy={busy} onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<><Button size={size} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button><Button size={size} variant="primary" type="submit" form={formId} disabled={busy}>{busy ? "Sending…" : "Report"}</Button></>}>
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={5}>
          <Text tone="muted" as="p">{REPORT_FOR[target.kind]} An admin reads every report. {"handle" in target ? `@${target.handle} isn't told who sent it.` : "No one is told who sent it."}</Text>
          <Field label="What's wrong">
            <Select options={[{ value: "", label: "Choose a reason…" }, ...REASONS]} value={reason} onChange={v => setReason(v as ReportReason | "")} disabled={busy} data-autofocus="" />
          </Field>
          <Field label="Anything the admin should know (optional)">
            <TextArea rows={3} maxLength={500} value={note} disabled={busy} onChange={e => setNote(e.target.value)} />
          </Field>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}

export function BlockDialog({ handle, onClose, onBlocked }: { handle: string; onClose: () => void; onBlocked: () => void }) {
  const phone = useIsPhone();
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  async function block() {
    setBusy(true); setError(null);
    try { await api.block(handle); onBlocked(); } catch (e) { setError(`Couldn't block @${handle}. ${errorWords(e)}`); setBusy(false); }
  }
  return (
    <ConfirmDialog title={`Block @${handle}?`} tone="danger" confirmLabel="Block" cancelLabel="Keep unblocked" busy={busy} sheet={phone} onConfirm={() => void block()} onClose={onClose}>
      <Stack gap={4}>
        <Text as="p">They won’t be notified. You won’t see their comments, and they can’t comment on your decks, invite you or sit at your table.</Text>
        <Text as="p">In a game you host, they leave the table. In any other game you share, you leave. A bot takes over if anyone is still playing.</Text>
        <Text as="p" tone="muted">Their public decks and profile stay visible.</Text>
        {error && <ErrorLine>{error}</ErrorLine>}
      </Stack>
    </ConfirmDialog>
  );
}
