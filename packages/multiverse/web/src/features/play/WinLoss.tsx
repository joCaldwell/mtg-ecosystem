import type { DeckRecord } from "../../domain/gameHistory.ts";

/** "4–6", with draws third when there are any; nothing before the first result. */
export function WinLoss({ record: { won, lost, drawn } }: { record: DeckRecord }) {
  if (!won && !lost && !drawn) return null;
  const words = `${won} won, ${lost} lost${drawn ? `, ${drawn} drawn` : ""}`;
  return <span title={words}><span aria-hidden="true">{[won, lost, ...(drawn ? [drawn] : [])].join("–")}</span><span className="visually-hidden">, {words}</span></span>;
}
