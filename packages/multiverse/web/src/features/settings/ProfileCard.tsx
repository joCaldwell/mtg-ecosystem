// What anyone sees at /u/<handle> (contract §18.5): the chosen name and the
// banner art. Kept apart from About you, which agents read (§6).

import { lazy, Suspense, useState, type CSSProperties } from "react";
import { api, errorWords } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import type { CreditedArt } from "../../domain/art.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, ErrorLine, Field, Row, Stack, Text, TextField, useToast } from "../../ui/index.ts";

const BannerPicker = lazy(() => import("./BannerPicker.tsx").then(m => ({ default: m.BannerPicker })));

// The server's limit (deck-builder/src/profiles.ts DISPLAY_NAME_LENGTH).
const NAME_LENGTH = 40;

export interface PickedBanner { oracle_id: string; printing_id: string; art: CreditedArt }

export function ProfileCard() {
  const { session, reload } = useSession(), user = session.user!;
  const { toast } = useToast();
  const size = useIsPhone() ? "touch" : "md";
  const [name, setName] = useState(user.display_name);
  // undefined keeps the stored banner, null removes it.
  const [banner, setBanner] = useState<PickedBanner | null | undefined>(undefined);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const trimmed = name.trim().replace(/\s+/g, " ");
  const shown = banner === undefined ? user.banner : banner?.art ?? null;
  // A sign-in provider's name is public only once saved here (or shown on a Public deck).
  const nameNew = trimmed !== user.display_name || !user.name_chosen;
  const changed = nameNew || banner !== undefined;
  async function save() {
    setBusy(true); setError(null);
    try {
      await api.updateProfile({
        ...(nameNew ? { display_name: trimmed } : {}),
        ...(banner !== undefined ? { banner: banner && { oracle_id: banner.oracle_id, printing_id: banner.printing_id } } : {}),
      });
      await reload();
      setName(trimmed); setBanner(undefined);
      toast("Profile saved.");
    } catch (e) { setError(`Couldn't save your profile. ${errorWords(e)}`); } finally { setBusy(false); }
  }
  return <section id="profile"><Stack gap={4}>
    <Row gap={3} wrap align="center" justify="between">
      <Text as="h2" size="lg" weight="bold">Public profile</Text>
      <a href={href({ page: "user", handle: user.handle })}>View profile</a>
    </Row>
    <Field label="Display name" hint={user.name_chosen ? undefined : `Until you save a name, your profile shows @${user.handle} unless you have a Public deck.`}>
      <TextField value={name} maxLength={NAME_LENGTH} disabled={busy} autoComplete="nickname"
        aria-invalid={!trimmed || undefined} onChange={e => setName(e.target.value)} />
    </Field>
    {!trimmed && <ErrorLine>Enter the name people see.</ErrorLine>}
    <Stack gap={3}>
        <Text as="h3" weight="bold">Banner</Text>
        {shown ? <div style={{ "--art-feature-height": "9rem" } as CSSProperties}><DeckArt cards={[shown]} variant="feature" named /></div> : <Text tone="muted">No banner yet.</Text>}
        <Row gap={2} wrap>
          <Button size={size} disabled={busy} onClick={() => setPicking(true)}>{shown ? "Change art" : "Choose art"}</Button>
          {shown && <Button size={size} variant="ghost" disabled={busy} onClick={() => setBanner(null)}>Remove</Button>}
        </Row>
    </Stack>
    <Row gap={2} wrap>
      <Button size={size} variant="primary" disabled={!changed || !trimmed || busy} onClick={() => void save()}>Save profile</Button>
      {(trimmed !== user.display_name || banner !== undefined) && <Button size={size} variant="ghost" disabled={busy} onClick={() => { setName(user.display_name); setBanner(undefined); setError(null); }}>Discard</Button>}
    </Row>
    {error && <ErrorLine>{error}</ErrorLine>}
  </Stack>
  {picking && <Suspense fallback={null}><BannerPicker onClose={() => setPicking(false)} onPick={b => { setBanner(b); setPicking(false); }} /></Suspense>}
  </section>;
}
