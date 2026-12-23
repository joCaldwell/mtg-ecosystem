import { useState } from "react";
import { palette, type Paint } from "../../domain/sleeve.ts";
import { Button, Icon, IconButton, Segmented, TextField } from "../../ui/index.ts";
import styles from "./Sleeve.module.css";

export function Slider({ label, value, min, max, unit, onChange }: {
  label: string; value: number; min: number; max: number; unit: string; onChange: (v: number) => void;
}) {
  return <label className={styles.slider}>{label}
    <input aria-label={label} type="range" min={min} max={max} value={value} onChange={e => onChange(e.target.valueAsNumber)}/>
    <output>{Math.round(value)}{unit}</output>
  </label>;
}

function Hex({ color, index, set }: { color: string; index: number; set: (color: string) => void }) {
  const [draft, edit] = useState<string>();
  return <TextField aria-label={`Hex color ${index + 1}`} spellCheck={false} maxLength={7} value={draft ?? color.toUpperCase()}
    onFocus={e => e.target.select()} onBlur={() => edit(undefined)} onChange={e => {
      edit(e.target.value);
      if (/^#?[a-f0-9]{6}$/i.test(e.target.value)) set("#" + e.target.value.replace("#", "").toLowerCase());
    }}/>;
}

export function SleevePaint({ paint, change }: { paint: Paint; change: (p: Paint, key?: string) => void }) {
  const [active, select] = useState(0);
  const { fill, colors } = paint;
  const stop = Math.min(active, colors.length - 1);
  const recolor = (i: number, color: string, key?: string) => change({ ...paint, colors: colors.with(i, color) }, key);
  return <div className={styles.paint}>
    <Segmented label="Fill" value={fill} options={(["Solid", "Linear", "Radial"] as const).map(value => ({ value, label: value }))}
      onChange={next => {
        if (next === fill) return;
        select(0);
        change({ ...paint, fill: next, colors: next === "Solid" ? colors.slice(0, 1)
          : colors.length > 1 ? colors : [colors[0], colors[0] === "#142238" ? "#ffe18f" : "#142238"] });
      }}/>
    {colors.length > 1 && <div className={styles.ramp} style={{ background: `linear-gradient(to right,${colors.join(",")})` }}/>}
    {colors.map((color, i) => <div className={styles.color} key={i} onFocus={() => select(i)}>
      <label style={{ background: color }} data-current={i === stop}>
        <input type="color" aria-label={`Color ${i + 1}`} value={color} onChange={e => recolor(i, e.target.value, "paint" + i)}/>
      </label>
      <Hex color={color} index={i} set={c => recolor(i, c, "hex" + i)}/>
      {colors.length === 3 ? <IconButton label={`Remove color ${i + 1}`} onClick={() => change({ ...paint, colors: colors.toSpliced(i, 1) })}><Icon name="close"/></IconButton>
        : colors.length === 2 && <small>{i * 100}%</small>}
    </div>)}
    <div className={styles.palette}>{palette.map(color => <button key={color} type="button" aria-label={`Use ${color}`}
      title={`Color ${stop + 1} • ${color}`} style={{ background: color }} aria-pressed={color === colors[stop]} onClick={() => recolor(stop, color)}/>)}</div>
    {colors.length === 2 && <Button size="sm" icon={<Icon name="plus"/>} onClick={() => {
      select(1); change({ ...paint, colors: colors.toSpliced(1, 0, "#9b73ae") });
    }}>Add color</Button>}
    {fill === "Linear" && <Slider label="Angle" min={0} max={360} value={paint.angle} unit="°" onChange={angle => change({ ...paint, angle }, "angle")}/>}
  </div>;
}
