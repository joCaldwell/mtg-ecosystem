// What anyone sees at /u/<handle> (contract §18.5): the chosen name and
// artwork. Kept apart from About you, which agents read (§6).

import { lazy, Suspense, useId, useState } from "react";
import { api } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { artCredit, type CreditedArt } from "../../domain/art.ts";
import { Avatar, DeckArt, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, ErrorLine, Field, Row, Stack, Text, TextField } from "../../ui/index.ts";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";
import styles from "./ProfileCard.module.css";

const ProfileArtPicker = lazy(() => import("./ProfileArtPicker.tsx").then(m => ({ default: m.ProfileArtPicker })));

// The server's limit (deck-builder/src/profiles.ts DISPLAY_NAME_LENGTH).
const NAME_LENGTH = 40;

export interface PickedArt { printing_id: string; art: CreditedArt }
type Selection = { art: CreditedArt; printing_id?: string } | null;

export function ProfileCard() {
  const { session, reload } = useSession(), user = session.user!;
  const phone = useIsPhone();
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
  const nameInvalid = nameChecked && name.value.text.trim() === "";
  const display = name.value.text.trim() || user.display_name;
  const identity = <div className={styles.identity}>
    <Avatar art={user.avatar ?? user.default_avatar} name={display} />
    <div><strong>{display}</strong>@{user.handle}</div>
  </div>;
  return <section id="profile" className={styles.profile}><Stack gap={5}>
    <Row gap={3} wrap align="center" justify="between">
      <Text as={phone ? "h1" : "h2"} size="lg" weight="bold">Public profile</Text>
      <ButtonLink size={phone ? "touch" : "md"} href={href({ page: "user", handle: user.handle })}>View profile <span aria-hidden="true">→</span></ButtonLink>
    </Row>
    {user.banner ? <DeckArt cards={[user.banner]} variant="banner" priority="high" named>
      <div className={styles.glass}>{identity}</div>
    </DeckArt> : identity}
    <Field className={styles.name} label="Display name" hint={user.name_chosen ? undefined : "Editing your display name makes it public."}>
      <TextField value={name.value.text} maxLength={NAME_LENGTH} autoComplete="nickname" required
        invalid={nameInvalid} aria-describedby={nameInvalid || name.error ? nameErrorId : undefined}
        onFocus={name.focus} onBlur={() => { setNameChecked(true); name.blur(); }}
        onCompositionStart={name.compositionStart} onCompositionEnd={name.compositionEnd}
        onChange={e => { setNameChecked(false); name.edit({ text: e.target.value, chosen: true }); }} />
    </Field>
    {nameInvalid && <ErrorLine id={nameErrorId}>Enter the name people see.</ErrorLine>}
    {name.error && <ErrorLine id={nameErrorId} action={{ label: "Try again", onAction: name.flush }}>{name.error}</ErrorLine>}
    <ProfileArtSetting slot="avatar" />
    <ProfileArtSetting slot="banner" />
  </Stack></section>;
}

function ProfileArtSetting({ slot }: { slot: "avatar" | "banner" }) {
  const { session, reload } = useSession(), user = session.user!;
  const size = useIsPhone() ? "touch" : "md";
  const [picking, setPicking] = useState(false);
  const label = slot === "avatar" ? "Avatar" : "Banner";
  const saved = user[slot];
  const selection = useSettingsAutosave<Selection>({
    saved: saved ? { art: saved } : null,
    label,
    equal: (a, b) => a?.art.oracle_id === b?.art.oracle_id
      && a?.art.image_art_crop === b?.art.image_art_crop && a?.art.artist === b?.art.artist,
    normalize: value => value === null || value.printing_id ? value : undefined,
    write: async value => {
      const updated = await api.updateProfile({ [slot]: value && { oracle_id: value.art.oracle_id, printing_id: value.printing_id! } });
      reload();
      const art = updated[slot];
      return art ? { art } : null;
    },
  });
  const chosen = selection.value?.art;
  const face = chosen ?? user.default_avatar;
  return <div className={styles.art}>
    <div>
      <Text as="h3" weight="bold">{label}</Text>
      {slot === "avatar" && !chosen && <Text as="p" size="sm" tone="muted">Uses your newest public deck’s commander or your initial.</Text>}
      {slot === "avatar" && face && <Text as="p" size="sm" tone="muted">{artCredit(face, false)}</Text>}
    </div>
    <Row gap={3} wrap align="center">
      {slot === "avatar" ? <Avatar art={face} name={user.display_name} />
        : chosen && <DeckThumbnail cards={[chosen]} className={styles.thumbnail} />}
      <Button size={size} onClick={() => setPicking(true)}>{chosen ? "Change" : "Choose"} {slot}</Button>
      {chosen && <Button size={size} variant="ghost" onClick={() => selection.edit(null, true)}>
        {slot === "avatar" ? "Use default avatar" : "Remove banner"}
      </Button>}
    </Row>
    {selection.error && <ErrorLine action={{ label: "Try again", onAction: selection.flush }}>{selection.error}</ErrorLine>}
    {picking && <Suspense fallback={null}><ProfileArtPicker slot={slot} onClose={() => setPicking(false)}
      onPick={choice => { selection.edit(choice, true); setPicking(false); }} /></Suspense>}
  </div>;
}
