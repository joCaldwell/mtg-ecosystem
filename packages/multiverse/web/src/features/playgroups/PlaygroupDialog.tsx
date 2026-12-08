import { useId, useState, type FormEvent } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { navigate } from "../../app/routes.ts";
import type { ArtFacts } from "../../domain/art.ts";
import { Button, Dialog, ErrorLine, Field, Stack, Text, TextField, useToast } from "../../ui/index.ts";
import { CommanderSearch } from "../decks/CommanderSearch.tsx";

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
    if (busy || !trimmed || !changed) return;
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
    <Dialog title={edit ? "Edit playgroup" : "New playgroup"} width="sm" busy={busy} onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<><Button size={size} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        <Button size={size} variant="primary" type="submit" form={formId} disabled={busy || !trimmed || !changed}>{busy ? "Saving…" : edit ? "Save" : "Start playgroup"}</Button></>}>
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={5}>
          <Field label="Name">
            <TextField value={name} maxLength={40} disabled={busy} onChange={e => setName(e.target.value)} data-autofocus="" />
          </Field>
          <Field label="Banner">
            {picking ? <CommanderSearch autoFocus label="Search for a card" disabled={busy} onPick={card => { setBanner(card); setPicking(false); }} />
              : <Stack gap={2}>
                {/* Search results carry no artist, so the pick is named, not drawn (credited art only). */}
                <Text tone={banner ? "default" : "muted"} as="p">{banner ? `The art of ${banner.name}` : "No banner yet."}</Text>
                <div><Button size={size} variant="ghost" disabled={busy} onClick={() => setPicking(true)}>{banner ? "Change banner" : "Choose a card"}</Button>
                  {banner && <Button size={size} variant="ghost" disabled={busy} onClick={() => setBanner(null)}>Remove</Button>}</div>
              </Stack>}
          </Field>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}
