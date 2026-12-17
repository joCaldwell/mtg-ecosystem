// Who can read this deck (contract §18.2). Only the owner chooses, here; no
// agent can. The selected control is the visibility state; a link appears
// once the deck has one.

import { useRef, useState } from "react";
import { api } from "../../../api/client.ts";
import { href } from "../../../app/routes.ts";
import { Button, ButtonLink, Checkbox, Dialog, ErrorLine, Eyebrow, Icon, Row, Segmented, Spacer, Stack, Text, TextField } from "../../../ui/index.ts";
import { creditedArt } from "../../../domain/art.ts";
import { useDeckState } from "../DeckStore.tsx";
import { useAttempt } from "./useAttempt.ts";

const audience = {
  private: "Only you can view this deck.",
  playgroups: "Only your playgroups have access.",
  unlisted: "Anyone with the link has access.",
  public: "Anyone can find this deck in Browse.",
};

export function ShareDialog({ onClose }: { onClose: () => void }) {
  const state = useDeckState();
  const { deck } = state;
  const { error, busy, mutate } = useAttempt();
  const [copyStatus, setCopyStatus] = useState("");
  const copyVersion = useRef(0);
  const link = deck.slug ? `${location.origin}${href({ page: "shared", slug: deck.slug })}` : null;

  async function copy() {
    if (!link) return;
    const version = ++copyVersion.current;
    let message = "Link copied.";
    try {
      await navigator.clipboard.writeText(link);
    } catch {
      message = "Could not copy the link. Select the link and copy it manually.";
    }
    if (version === copyVersion.current) setCopyStatus(message);
  }

  function updateSharing(patch: Parameters<typeof api.setSharing>[1]) {
    copyVersion.current++;
    setCopyStatus("");
    void mutate(() => api.setSharing(deck.id, patch));
  }

  return (
    <Dialog
      title="Share this deck"
      art={creditedArt(state.cards.filter((c) => c.role === "commander" && !c.maybe))[0]}
      busy={busy}
      onClose={onClose}
      footer={<>
        {link && <ButtonLink href={link} target="_blank" rel="noreferrer">Preview page</ButtonLink>}
        <Spacer />
        <Button onClick={onClose} disabled={busy}>Done</Button>
      </>}
    >
      <Stack gap={6}>
        <Stack gap={3}>
          <Segmented
            label="Who can see this deck"
            disabled={busy}
            value={deck.visibility}
            onChange={(visibility) => { if (visibility !== deck.visibility) updateSharing({ visibility }); }}
            options={[
              { value: "private", label: "Private" },
              { value: "playgroups", label: <><Icon name="people" /> Playgroups</>, title: "Everyone in your playgroups" },
              { value: "unlisted", label: <><Icon name="link" /> Unlisted</> },
              { value: "public", label: <><Icon name="globe" /> Public</> },
            ]}
          />
          <Text tone="muted" as="p" size="sm">{audience[deck.visibility]}</Text>
        </Stack>

        <Stack gap={3}>
          <Row justify="between">
            <Eyebrow as="h3">Link</Eyebrow>
            <Text role="status" tone="muted" size="sm">{busy ? "Saving sharing settings…" : copyStatus}</Text>
          </Row>
          <Row>
            <TextField
              readOnly
              disabled={!link}
              value={link ?? ""}
              placeholder="Share to create a link"
              aria-label="Link to this deck"
              onFocus={(e) => e.currentTarget.select()}
            />
            <Button onClick={() => void copy()} disabled={!link || busy || deck.visibility === "private"}>Copy link</Button>
          </Row>
        </Stack>

        <Stack gap={3}>
          <Eyebrow as="h3">Decisions</Eyebrow>
          <Checkbox
            checked={deck.publish_decisions}
            disabled={busy}
            onChange={(publish_decisions) => updateSharing({ publish_decisions })}
            label="Show this deck's decisions log on its page"
          />
        </Stack>
        {error && <ErrorLine>{error}</ErrorLine>}
      </Stack>
    </Dialog>
  );
}
