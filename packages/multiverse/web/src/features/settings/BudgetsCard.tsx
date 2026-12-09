import { useId, useState } from "react";
import { api, type Settings } from "../../api/client.ts";
import { ErrorLine, Field, Stack, Table, Text, TextField } from "../../ui/index.ts";
import styles from "./BudgetsCard.module.css";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";

// The server's own bounds (setBudgets in memory.ts); stated here so a bad value is caught before the request.
const MIN = 100;
const MAX = 20000;
const validBudget = (value: string) => Number.isInteger(Number(value)) && Number(value) >= MIN && Number(value) <= MAX;
const range = `Enter a whole number from ${MIN.toLocaleString()} to ${MAX.toLocaleString()}.`;

/** How much memory an agent is handed without asking (contract §7), in estimated tokens. */
export function BudgetsCard({ budgets, usage, onSaved }: { budgets: Settings["budgets"]; usage: Settings["memory_usage"]; onSaved: () => void }) {
  const headingId = useId();

  return (
    <section>
      <form method="post" onSubmit={e => e.preventDefault()} aria-labelledby={headingId}><Stack gap={5}>
        <Text as="h2" id={headingId} size="lg" weight="bold">
          Memory budgets
        </Text>
        <Text tone="muted" size="sm">
          Estimated tokens; newest memories load first. Omitted notes stay searchable.
        </Text>
        <div className={styles.fields}>
          <BudgetField name="global" label="Global limit" budget={budgets.global} onSaved={onSaved} />
          <BudgetField name="deck" label="Per-deck limit" budget={budgets.deck} onSaved={onSaved} />
        </div>
        <details className={styles.usage}>
          <summary>Memory usage by deck</summary>
          <Table aria-label="Memory usage">
            <thead><tr><th scope="col">Scope</th><th scope="col">Loaded / limit</th><th scope="col">Omitted</th></tr></thead>
            <tbody>{usage.map(scope => <tr key={scope.deck_id ?? "global"}>
              <th scope="row">{scope.name}</th>
              <td><Text size="sm">{scope.used.toLocaleString()} / {scope.budget.toLocaleString()}</Text></td>
              <td><Text size="sm" tone={scope.omitted > 0 ? "warn" : "muted"}>{scope.omitted}</Text></td>
            </tr>)}</tbody>
          </Table>
        </details>
      </Stack></form>
    </section>
  );
}

function BudgetField({ name, label, budget, onSaved }: { name: "global" | "deck"; label: string; budget: number; onSaved: () => void }) {
  const field = useSettingsAutosave({
    saved: String(budget),
    label,
    normalize: value => validBudget(value) ? String(Number(value)) : undefined,
    write: async value => {
      const settings = await api.updateSettings({ budgets: { [name]: Number(value) } });
      onSaved();
      return String(settings.budgets[name]);
    },
  });
  const [checked, setChecked] = useState(false);
  const invalid = checked && !validBudget(field.value);
  const errorId = useId();
  return <Stack gap={2}>
    <Field label={`${label} (tokens)`} hint={invalid ? undefined : range}>
      <TextField type="number" name={name} min={MIN} max={MAX} step={1} required inputMode="numeric"
        value={field.value} invalid={invalid} aria-describedby={invalid || field.error ? errorId : undefined}
        onFocus={field.focus} onBlur={() => { setChecked(true); field.blur(); }}
        onChange={e => { setChecked(false); field.edit(e.target.value); }} />
    </Field>
    {invalid && <ErrorLine id={errorId}>{range}</ErrorLine>}
    {field.error && <ErrorLine id={errorId} action={{ label: "Try again", onAction: field.flush }}>{field.error}</ErrorLine>}
  </Stack>;
}
