import { useContext, useState } from "react";
import { Playmat, TableLookContext, TableSleeve, TableThrow } from "@multiverse/game-ui";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { Button, Icon, Select } from "../../ui/index.ts";
import styles from "./TableSettings.module.css";

const formats = { "D20 + D6": [20, 6], D20: [20], "2D6": [6, 6], D12: [12] };
const army = ["Llanowar Elves", "Jade Mage", "Qasali Pridemage", "Rhys the Redeemed"];
const lands = ["Sol Ring", "Plains", "Forest", "Command Tower", "Forest", "Arcane Signet"];
const hand = ["Swords to Plowshares", "Plains", "Swiftfoot Boots", "Selesnya Sanctuary"];
const zones = { Command: "Emmara, Soul of the Accord", Library: "", Graveyard: "Evolving Wilds", Exile: "Temple Garden" };
const query = (names: string[]) => [...new Set(names)].filter(Boolean).map(name => `!"${name}"`).join(" or ");

// Keep each search under the anonymous query limit and share across deck switches.
export function usePreviewCards() {
  const board = useCardSearch(query([...army, ...lands]));
  const other = useCardSearch(query([...hand, ...Object.values(zones)]));
  return [...board.results ?? [], ...other.results ?? []];
}

export function usePreviewDice() {
  const [format, setFormat] = useState<keyof typeof formats>("D20 + D6");
  const [result, setResult] = useState<{ id: number; dice: { sides: number; value: number }[]; coins: [] } | null>(null);
  const [fan, setFan] = useState(false);
  const roll = () => {
    setFan(false);
    const dice = formats[format].map(sides => ({ sides, value: 1 + Math.floor(Math.random() * sides) }));
    setResult({ id: (result?.id ?? 0) + 1, dice, coins: [] });
  };
  return { format, setFormat, result, roll, clear: () => setResult(null), fan, setFan };
}

export function TablePreview({ preview, cards }: { preview: ReturnType<typeof usePreviewDice>; cards: ReturnType<typeof usePreviewCards> }) {
  const look = useContext(TableLookContext);
  const { format, setFormat, result, roll, clear, fan, setFan } = preview;
  const [stack, setStack] = useState(false);
  const [bare, setBare] = useState(false);
  const [landed, setLanded] = useState<typeof result>(null);
  const face = (name: string) => {
    const card = cards.find(c => c.name === name);
    return card?.image_normal ? <img src={card.image_normal} alt="" /> : <span>{name}</span>;
  };
  const row = (names: string[], tapped: number) => names.map((name, i) =>
    <div className={styles.card} key={i} data-tapped={i < tapped || undefined}>{face(name)}</div>);
  return <>
    <div className={styles.preview} role="group" aria-label="Table preview">
      <div className={styles.bar}>
        <strong>Round 8</strong><span>Upkeep</span><span>Draw</span><b>Main</b><span>Combat</span><span>Main 2</span><span>End</span>
        <Button size="sm" aria-expanded={stack} onClick={() => setStack(!stack)}>Stack 1</Button>
      </div>
      <div className={styles.seats} aria-hidden="true">
        {["You", "Mae", "Rowan", "Sol"].map((name, i) => <div key={name}><strong>{[35, 30, 28, 32][i]}</strong>
          <span>{name}<small>{[4, 5, 3, 6][i]} in hand</small></span></div>)}
      </div>
      <div className={styles.felt}>
        <Playmat bare={bare} />
        {!bare && <>
          <div className={styles.board} aria-hidden="true">
            <div>{row(army, 1)}</div><div>{row(lands, 3)}</div>
          </div>
          <div className={styles.piles}>
            {Object.entries(zones).map(([name, card]) => <div key={name}>
              {name}
              {card ? <div className={styles.card}>{face(card)}</div>
                : <button className={styles.card} type="button" aria-label="Inspect sleeve" onClick={() => setFan(true)}><TableSleeve deck /></button>}
            </div>)}
          </div>
        </>}
        {stack && <div className={styles.stack}>
          <strong>Stack</strong>{face(hand[0]!)}<span>{hand[0]}</span><small>Target</small>{army[1]}
        </div>}
        {result && <TableThrow key={result.id} result={result} onFinish={() => setLanded(result)} />}
        {fan && <button type="button" className={styles.fan} aria-label="Close sleeve preview" onClick={() => setFan(false)}>
          {[0, 1, 2].map(i => <span key={i}><TableSleeve /></span>)}<Icon name="close" />
        </button>}
      </div>
      <div className={styles.shelf}>
        <output>{result && (landed === result ? result.dice.map(d => d.value).join(" · ") : "Rolling…")}</output>
        {!bare && <div aria-hidden="true">{row(hand, 0)}</div>}
        <small>{typeof look.sleeve === "string" ? look.sleeve : look.sleeve.name}</small>
      </div>
    </div>
    <div className={styles.row}>
      <div className={styles.tools}>
        <Button variant="primary" onClick={roll}>Roll dice</Button>
        <Select fitLabel aria-label="Dice to roll" value={format} onChange={v => setFormat(v as keyof typeof formats)}
          options={Object.keys(formats).map(value => ({ value, label: value }))} />
        <Button size="sm" variant="ghost" disabled={!result} aria-label="Clear dice" onClick={clear}><Icon name="close" /></Button>
      </div>
      <div className={styles.tools}>
        <Button aria-pressed={bare} onClick={() => { setBare(!bare); setFan(false); }}>{bare ? "Show cards" : "Hide cards"}</Button>
        <Button aria-pressed={fan} onClick={() => setFan(!fan)}>Sleeves</Button>
      </div>
    </div>
  </>;
}
