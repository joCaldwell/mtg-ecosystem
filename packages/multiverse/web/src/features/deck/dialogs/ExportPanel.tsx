import { useEffect, useRef, useState } from "react";
import { api } from "../../../api/client.ts";
import { useQuery } from "../../../api/useQuery.ts";
import { Button, Checkbox, ErrorLine, Row, Spacer, Stack, Text, TextArea } from "../../../ui/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { useSharedDeckView } from "../DeckViewContext.ts";
import styles from "./ExportPanel.module.css";

export function ExportPanel() {
  const { deckId } = useDeck();
  const { deck, cards } = useDeckState();
  const { matches } = useSharedDeckView();
  const [printings, setPrintings] = useState(true);
  const [filtered, setFiltered] = useState(matches.active);
  const [categories, setCategories] = useState(!matches.active);
  // When every match is on the maybe list, a filtered export without it would
  // be empty, so it opens with the maybe list included.
  const [includeMaybe, setIncludeMaybe] = useState(() => matches.active && matches.cardIds.size > 0
    && [...matches.cardIds].every(id => cards.some(c => c.oracle_id === id && c.maybe)));
  const [copyError, setCopyError] = useState<string | null>(null);
  // Copy confirms itself on the button ("Copied") for about two seconds,
  // instead of a toast across the screen; "Copied 1 line" is announced.
  const [copied, setCopied] = useState<string | null>(null);
  const copiedTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(copiedTimer.current), []);

  const oracleIds = filtered ? [...matches.cardIds].sort() : undefined;
  const queryKey = JSON.stringify([deckId, printings, categories, includeMaybe, oracleIds, deck.revision]);
  // Keep a previous scope's response from being copied while the new export loads.
  const exported = useQuery(
    async () => ({ key: queryKey, result: await api.exportDeck(deckId, { printings, categories, oracleIds, includeMaybe }) }),
    [queryKey], { resources: ["deck"], deckId },
  );
  const result = exported.data?.key === queryKey && !exported.error ? exported.data.result : null;
  // A changed scope is a different export; what was copied no longer describes it.
  useEffect(() => {
    window.clearTimeout(copiedTimer.current);
    setCopied(null);
  }, [queryKey]);
  // An empty filtered export whose matches sit only on the maybe list says so;
  // the Include maybe list box above is the way to include them.
  const maybeMatches = filtered && !includeMaybe
    ? cards.filter((c) => c.maybe && matches.cardIds.has(c.oracle_id)).length
    : 0;

  async function copy() {
    if (!result?.text) return;
    setCopyError(null);
    try {
      await navigator.clipboard.writeText(result.text);
      window.clearTimeout(copiedTimer.current);
      setCopied(`Copied ${result.line_count} ${result.line_count === 1 ? "line" : "lines"}`);
      copiedTimer.current = window.setTimeout(() => setCopied(null), 2000);
    } catch {
      setCopyError("Your browser blocked copying. Select the text and copy it yourself.");
    }
  }

  return (
    <Stack gap={5}>
      <Row gap={6} wrap>
        <Checkbox checked={filtered} onChange={setFiltered} disabled={!matches.active && !filtered} label="Only current filter matches" />
        {cards.some(c => c.printings) && <Checkbox checked={printings} onChange={setPrintings} label="Include chosen printings" />}
        <Checkbox checked={includeMaybe} onChange={setIncludeMaybe} label="Include maybe list" />
        <Checkbox checked={categories} onChange={setCategories} label="Include categories" />
      </Row>
      {exported.error ? <ErrorLine action={{ label: "Try again", onAction: exported.reload }}>Couldn't prepare the export. {exported.error}</ErrorLine> : null}
      {copyError ? <ErrorLine>{copyError}</ErrorLine> : null}

      {result && result.text ? (
        <TextArea
          readOnly
          rows={12}
          value={result.text}
          aria-label="Exported list"
          className={styles.text}
          onFocus={(e) => e.currentTarget.select()}
        />
      ) : result && maybeMatches > 0 ? (
        <Text tone="muted" as="p" className={styles.empty}>
          {maybeMatches === 1 ? "1 match is on the maybe list." : `${maybeMatches} matches are on the maybe list.`}
        </Text>
      ) : result ? (
        <Text tone="muted" as="p" className={styles.empty}>
          {filtered ? "No cards match these filters and export options." : "Nothing to export with these options."}
        </Text>
      ) : !exported.error ? <Text tone="muted">Preparing export…</Text> : null}

      <Row>
        {result ? (
          <Text tone="muted" size="sm">
            <Text tone="soft">
              {result.card_count}
            </Text>{" "}
            {result.card_count === 1 ? "card" : "cards"} on{" "}
            <Text tone="soft">
              {result.line_count}
            </Text>{" "}
            {result.line_count === 1 ? "line" : "lines"}
            {", in Archidekt format, without pending proposals"}
          </Text>
        ) : null}
        <Spacer />
        {/* Always present, so the polite announcement is heard when it fills;
            visually the button's "Copied" says it. */}
        <Text role="status" aria-live="polite" className="visually-hidden">{copied}</Text>
        {/* Disabled looks disabled: an empty export has no primary action. */}
        <Button variant={result?.text ? "primary" : "default"} onClick={copy} disabled={!result?.text}>
          {copied ? "Copied" : "Copy"}
        </Button>
      </Row>
    </Stack>
  );
}
