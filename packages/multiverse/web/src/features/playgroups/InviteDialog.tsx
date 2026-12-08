import { useEffect, useState, type FormEvent } from "react";
import { api, errorWords, type InviteLink, type Playgroup } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { href } from "../../app/routes.ts";
import { parseServerTime } from "../../domain/time.ts";
import { Button, Dialog, ErrorLine, Field, Loading, Select, Stack, Text, TextField, useToast } from "../../ui/index.ts";
import styles from "./Playgroups.module.css";

const DAYS = [1, 7, 30], USES = [1, 5, 10, 20];

/** Invite links expire and admit a limited number of people, which caps how
 *  far a leaked one spreads (§18.8). Any member makes one; the owner can
 *  turn them all off. */
export function InviteDialog({ group, onClose, onChanged }: { group: Playgroup; onClose: () => void; onChanged: () => void }) {
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  const { toast } = useToast();
  const [link, setLink] = useState<InviteLink | null>(group.my_link);
  const [changing, setChanging] = useState(false);
  const [days, setDays] = useState("7"), [uses, setUses] = useState("5");
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const [handle, setHandle] = useState(""), [inviting, setInviting] = useState(false), [inviteError, setInviteError] = useState<string | null>(null);

  async function make(d = Number(days), u = Number(uses)) {
    setBusy(true); setError(null);
    try { setLink((await api.createInviteLink(group.id, d, u)).link); setChanging(false); onChanged(); }
    catch (e) { setError(`Couldn't make a link. ${errorWords(e)}`); }
    setBusy(false);
  }
  // Opening the pop-up is asking for a link: make one when there is none.
  useEffect(() => { if (!link && !group.links_off && !group.full) void make(); }, []);

  async function linksOff() {
    setBusy(true); setError(null);
    try { await api.updatePlaygroup(group.id, { links_off: true }); toast("Invite links are off."); onChanged(); onClose(); }
    catch (e) { setError(`Couldn't turn links off. ${errorWords(e)}`); setBusy(false); }
  }
  async function invite(e: FormEvent) {
    e.preventDefault();
    const who = handle.trim().replace(/^@/, "");
    if (!who || inviting) return;
    setInviting(true); setInviteError(null);
    try { await api.inviteToPlaygroup(group.id, who); toast(`Invited @${who}. It's in their inbox.`); setHandle(""); }
    catch (err) { setInviteError(`Couldn't invite @${who}. ${errorWords(err)}`); }
    setInviting(false);
  }

  const url = link ? `${location.origin}${href({ page: "join", code: link.code })}` : "";
  const left = link ? Math.max(1, Math.ceil((parseServerTime(link.expires_at) - Date.now()) / 86_400_000)) : 0;
  return (
    <Dialog title={`Invite to ${group.name}`} width="sm" busy={busy} onClose={onClose} placement={phone ? "sheet" : "center"}>
      <Stack gap={4}>
        {group.full ? <Text as="p" tone="muted">This playgroup is full: it has {group.max_members} members.</Text>
          : group.links_off ? <Text as="p" tone="muted">{group.is_owner ? "Invite links are off. Turn them back on from the playgroup's menu." : "The owner has turned invite links off."}</Text>
          : changing ? <div className={styles.choices}>
            <Field label="Works for"><Select value={days} onChange={setDays} disabled={busy} options={DAYS.map(d => ({ value: String(d), label: d === 1 ? "1 day" : `${d} days` }))} /></Field>
            <Field label="Up to"><Select value={uses} onChange={setUses} disabled={busy} options={USES.map(u => ({ value: String(u), label: u === 1 ? "1 person" : `${u} people` }))} /></Field>
            <Button size={size} variant="primary" disabled={busy} onClick={() => void make()}>Make a new link</Button>
            <Button size={size} variant="ghost" disabled={busy} onClick={() => setChanging(false)}>Cancel</Button>
          </div>
          : !link ? (error ? null : <Loading />)
          : <>
            <div className={styles.linkRow}>
              <TextField readOnly value={url} aria-label="Invite link" onFocus={e => e.currentTarget.select()} />
              <Button size={size} variant="primary" onClick={() => void navigator.clipboard.writeText(url).then(() => toast("Link copied."), () => toast("Couldn't copy. Select the link and copy it.", { tone: "error" }))}>Copy</Button>
            </div>
            <div className={styles.spread}>
              <span>Works for {left === 1 ? "1 more day" : `${left} days`} · up to {link.max_uses - link.uses === 1 ? "1 more person" : `${link.max_uses - link.uses} people`}</span>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setChanging(true)}>Change</Button>
            </div>
          </>}
        {error && <ErrorLine>{error}</ErrorLine>}
        {!group.full && <>
          <hr className={styles.rule} />
          <form method="post" onSubmit={invite}>
            <Field label="Or invite someone by handle">
              <div className={styles.linkRow}>
                <TextField value={handle} placeholder="@handle" maxLength={25} disabled={inviting} onChange={e => setHandle(e.target.value)} autoCapitalize="none" spellCheck={false} />
                <Button size={size} type="submit" disabled={inviting || !handle.trim()}>{inviting ? "Inviting…" : "Invite"}</Button>
              </div>
            </Field>
            {inviteError && <ErrorLine>{inviteError}</ErrorLine>}
          </form>
        </>}
        {group.is_owner && !group.links_off && <>
          <hr className={styles.rule} />
          <div className={styles.spread}>
            <span>{group.active_links === 1 ? "1 link active" : `${group.active_links} links active`}</span>
            <Button size="sm" variant="ghost" tone="cut" disabled={busy} onClick={() => void linksOff()}>Turn off all links</Button>
          </div>
        </>}
      </Stack>
    </Dialog>
  );
}
