// What anyone sees at /u/<handle> (contract §18.5): the chosen name and the
// banner art. Kept apart from About you, which agents read (§6).

import { lazy, Suspense, useId, useState, type CSSProperties } from "react";
import { api } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import type { CreditedArt } from "../../domain/art.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, ErrorLine, Field, Row, Stack, Text, TextField } from "../../ui/index.ts";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";

const BannerPicker = lazy(() => import("./BannerPicker.tsx").then(m => ({ default: m.BannerPicker })));

// The server's limit (deck-builder/src/profiles.ts DISPLAY_NAME_LENGTH).
const NAME_LENGTH = 40;

export interface PickedBanner { oracle_id: string; printing_id: string; art: CreditedArt }
type Banner = { art: CreditedArt; printing_id?: string } | null;

export function ProfileCard() {
  const { session, reload } = useSession(), user = session.user!;
  const size = useIsPhone() ? "touch" : "md";
  const [picking, setPicking] = useState(false);
  const [nameChecked, setNameChecked] = useState(false);
  const nameErrorId = useId();
  const name = useSettingsAutosave({
    saved: { text: user.display_name, chosen: Boolean(user.name_chosen) },
    label: "Display name",
    equal: (a, b) => a.text === b.text && a.chosen === b.chosen,
    normalize: value => {
      const text = value.text.trim().replace(/\s+/g, " ");
      return text ? { text, chosen: true } : undefined;
    },
    write: async value => {
      const updated = await api.updateProfile({ display_name: value.text });
      reload();
      return { text: updated.display_name, chosen: Boolean(updated.name_chosen) };
    },
  });
  const banner = useSettingsAutosave<Banner>({
    saved: user.banner ? { art: user.banner } : null,
    label: "Banner",
    equal: (a, b) => a?.art.oracle_id === b?.art.oracle_id
      && a?.art.image_art_crop === b?.art.image_art_crop && a?.art.artist === b?.art.artist,
    normalize: value => value === null || value.printing_id ? value : undefined,
    write: async value => {
      const updated = await api.updateProfile({ banner: value && { oracle_id: value.art.oracle_id, printing_id: value.printing_id! } });
      reload();
      return updated.banner ? { art: updated.banner } : null;
    },
  });
  const nameInvalid = nameChecked && name.value.text.trim() === "";
  const shown = banner.value?.art;
  return <section id="profile"><Stack gap={4}>
    <Row gap={3} wrap align="center" justify="between">
      <Text as="h2" size="lg" weight="bold">Public profile</Text>
      <a href={href({ page: "user", handle: user.handle })}>View profile</a>
    </Row>
    <Field label="Display name" hint={user.name_chosen ? undefined : "Editing your display name makes it public."}>
      <TextField value={name.value.text} maxLength={NAME_LENGTH} autoComplete="nickname" required
        invalid={nameInvalid} aria-describedby={nameInvalid || name.error ? nameErrorId : undefined}
        onFocus={name.focus} onBlur={() => { setNameChecked(true); name.blur(); }}
        onCompositionStart={name.compositionStart} onCompositionEnd={name.compositionEnd}
        onChange={e => { setNameChecked(false); name.edit({ text: e.target.value, chosen: true }); }} />
    </Field>
    {nameInvalid && <ErrorLine id={nameErrorId}>Enter the name people see.</ErrorLine>}
    {name.error && <ErrorLine id={nameErrorId} action={{ label: "Try again", onAction: name.flush }}>{name.error}</ErrorLine>}
    <Stack gap={3}>
        <Text as="h3" weight="bold">Banner</Text>
        {shown ? <div style={{ "--art-feature-height": "9rem" } as CSSProperties}><DeckArt cards={[shown]} variant="feature" named /></div> : <Text tone="muted">No banner yet.</Text>}
        <Row gap={2} wrap>
          <Button size={size} onClick={() => setPicking(true)}>{shown ? "Change art" : "Choose art"}</Button>
          {shown && <Button size={size} variant="ghost" onClick={() => banner.edit(null, true)}>Remove</Button>}
        </Row>
    </Stack>
    {banner.error && <ErrorLine action={{ label: "Try again", onAction: banner.flush }}>{banner.error}</ErrorLine>}
  </Stack>
  {picking && <Suspense fallback={null}><BannerPicker onClose={() => setPicking(false)} onPick={b => { banner.edit(b, true); setPicking(false); }} /></Suspense>}
  </section>;
}
