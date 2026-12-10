import { api, type PriceSource } from "../../api/client.ts";
import { ErrorLine, Field, Row, Select, Stack, Text } from "../../ui/index.ts";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";

/** Personal prices, below both front doors; agents can only read (§4.4). */
export function PriceSourceCard({ source, onSaved }: { source: PriceSource; onSaved: () => void }) {
  const { value, edit, flush, error } = useSettingsAutosave({
    saved: source,
    label: "Price source",
    equal: (a, b) => a.currency === b.currency && a.store === b.store,
    write: async price_source => {
      const settings = await api.updateSettings({ price_source });
      onSaved();
      return settings.price_source;
    },
  });
  return <section><Stack gap={5}>
    <Text as="h2" size="lg" weight="bold">Price source</Text>
    <Text tone="muted" size="sm">Daily Scryfall estimates of the cheapest playable printing; no currency conversion.</Text>
    <Row gap={5} wrap>
      <Field label="Currency"><Select options={[{ value: "USD", label: "USD — US dollars" }, { value: "EUR", label: "EUR — euros" }]} value={value.currency} onChange={currency => edit({ currency: currency as PriceSource["currency"], store: "lowest" }, true)} /></Field>
      <Field label="Store"><Select options={[{ value: "lowest", label: `Lowest in ${value.currency} (${value.currency === "USD" ? "TCGplayer" : "Cardmarket"})` }, value.currency === "USD" ? { value: "tcgplayer", label: "TCGplayer" } : { value: "cardmarket", label: "Cardmarket" }]} value={value.store} onChange={store => edit({ ...value, store: store as PriceSource["store"] }, true)} /></Field>
    </Row>
    {error && <ErrorLine action={{ label: "Try again", onAction: flush }}>{error}</ErrorLine>}
  </Stack></section>;
}
