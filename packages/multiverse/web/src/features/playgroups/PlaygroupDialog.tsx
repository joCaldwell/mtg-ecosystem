import { useId, useState, type FormEvent } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { navigate } from "../../app/routes.ts";
import { creditedArt, type ArtFacts } from "../../domain/art.ts";
import { Button, Dialog, ErrorLine, Field, Stack, Text, TextField, useToast } from "../../ui/index.ts";
import { CommanderSearch } from "../decks/index.ts";
import { DeckArt } from "../../mtg/index.ts";
import styles from "./Playgroups.module.css";

/** Starts a playgroup, or (with `edit`) renames it and changes its banner.
 *  The banner is any card with credited art, picked like a commander. */
export function PlaygroupDialog({ edit, onClose }: {
  edit?: { id: number; name: string; banner: ArtFacts | null }; onClose: () => void;
}) {
  const phone = useIsPhone(), size = phone ? "touch" : "md", formId = useId();
  const { toast } = useToast();
  const [name, setName] = useState(edit?.name ?? "");
  const [banner, setBanner] = useState<ArtFacts | null>(edit?.banner ?? null);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const trimmed = name.trim();
  const changed = !edit || trimmed !== edit.name || banner?.oracle_id !== edit.banner?.oracle_id;
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy || picking || !trimmed || !changed) return;
    setBusy(true); setError(null);
    try {
      if (edit) {
        await api.updatePlaygroup(edit.id, { name: trimmed, banner_oracle_id: banner?.oracle_id ?? null });
        toast("Saved.");
        onClose();
      } else {
        const { id } = await api.createPlaygroup(trimmed, banner?.oracle_id ?? null);
        onClose();
        navigate({ page: "playgroup", id });
      }
    } catch (err) { setError(`Couldn't ${edit ? "save" : "start"} the playgroup. ${errorWords(err)}`); setBusy(false); }
  }
  return (
    <Dialog title={edit ? "Edit playgroup" : "New playgroup"} width="md" busy={busy} onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<><Button size={size} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        <Button size={size} variant="primary" type="submit" form={formId} disabled={busy || picking || !trimmed || !changed}>{busy ? "Saving…" : edit ? "Save" : "Start playgroup"}</Button></>}>
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={6}>
          <Field label="Name">
            <TextField value={name} maxLength={40} disabled={busy} onChange={e => setName(e.target.value)} data-autofocus="" />
          </Field>
          <Stack gap={3}>
            <Text size="sm" tone="muted">Banner (optional)</Text>
            {picking ? <>
              <CommanderSearch anyCard autoFocus label="Search for a card" disabled={busy} onPick={card => {
                const [art] = creditedArt([card]);
                if (!art) return setError("Choose a card with credited art.");
                setBanner(art); setPicking(false); setError(null);
              }} />
              <div><Button size={size} variant="ghost" onClick={() => { setPicking(false); setError(null); }}>Back</Button></div>
            </> : <>
              {banner && <div className={styles.preview}><DeckArt variant="banner" cards={[banner]} /></div>}
              <div className={styles.spread}>
                {banner && <strong className={styles.selection}>{banner.name}</strong>}
                <div className={styles.choices}>
                  <Button size={size} disabled={busy} onClick={() => setPicking(true)}>{banner ? "Change banner" : "Choose a card"}</Button>
                  {banner && <Button size={size} variant="ghost" disabled={busy} onClick={() => setBanner(null)}>Remove</Button>}
                </div>
              </div>
            </>}
          </Stack>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}
