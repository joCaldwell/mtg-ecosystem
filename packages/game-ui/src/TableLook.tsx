import { type ReactNode, createContext, useContext } from 'react';
import type { DieFinish } from './draw-throw.ts';
import styles from './TableLook.module.css';

export const felts = {
  Classic: '#191c17', Charcoal: '#242425', Navy: '#182943',
  Wine: '#4a1e29', Plum: '#392448', Walnut: '#453329',
};
const sleeves = {
  Multiverse: ['#241b14', '#785839', '#ffdc91', 'M50 42 56 63 70 70 56 76 50 98 44 76 30 70 44 63Z'],
  Daybreak: ['#471d17', '#b95524', '#ffdd8c', 'M50 57a13 13 0 1 0 .01 0'],
  Eclipse: ['#191739', '#4552a5', '#bde2ff', 'M60 49a22 22 0 1 0 10 34Q39 85 60 49M62 58l2 7 7 2-7 2-2 7-2-7-7-2 7-2Z'],
  Canopy: ['#052621', '#137055', '#fae0a1', 'M50 41 39 58h6L31 73h7L25 85h22v7l-9 6 12-3 12 3-9-6v-7h22L62 73h7L55 58h6Z'],
  Obsidian: ['#090910', '#3e3a4c', '#f3d093', 'M50 41 69 68 50 99 31 68ZM50 50 43 68 50 91 57 68Z'],
  Aether: ['#072239', '#127999', '#c8f5fb', 'M50 60Q79 53 56 40Q85 57 50 70Z'],
  Wildfire: ['#360912', '#a11822', '#feaf54', 'M47 42Q64 55 56 69Q67 64 64 55Q82 82 53 93Q63 81 50 70Q53 81 45 82L45 93Q20 83 37 59Q35 70 44 72Q57 58 47 42'],
  Plain: ['#18171a', '', '', ''],
} as const;
export const sleeveNames = Object.keys(sleeves) as (keyof typeof sleeves)[];
type Art = { oracle_id: string; name: string; artist: string; image_art_crop: string };
export interface TableLook {
  mat: keyof typeof felts | Art;
  intensity: number;
  dice: DieFinish;
  sleeve: keyof typeof sleeves | Art | { name: string; print: ReactNode };
}
export const defaultLook = { mat: 'Classic', intensity: 62, dice: 'Ivory', sleeve: 'Multiverse' } satisfies TableLook;
export const TableLookContext = createContext<TableLook>(defaultLook);

export function Playmat({ sample, bare, seat }: { sample?: TableLook['mat']; bare?: boolean; seat?: 'viewer' | 'opponent' }) {
  const look = useContext(TableLookContext);
  const mat = seat === 'opponent' ? 'Classic' : sample ?? look.mat;
  // In play, let the host's felt underneath supply the seat tint.
  const art = typeof mat === 'string' ? null : mat;
  const felt = typeof mat === 'string' ? mat : 'Classic';
  const color = felts[felt];
  const edge = felt === 'Classic' ? '#121611' : `color-mix(in srgb, ${color} 61%, black)`;
  return <span className={styles.fill} aria-hidden="true"
    style={seat && felt === 'Classic' ? undefined : { background: `radial-gradient(ellipse 80% 70% at 50% 40%, ${color}, ${edge} 75%)` }}>
    {art && <img className={styles.fill} src={art.image_art_crop} alt="" style={{ opacity: sample ? 1 : look.intensity / 100 }} />}
    {art && !sample && !bare && <span className={styles.shade} />}
    {!sample && <span className={`${styles.fill} ${styles.cloth}`} />}
  </span>;
}

export function TableSleeve({ sample, deck }: { sample?: TableLook['sleeve']; deck?: boolean }) {
  const look = useContext(TableLookContext);
  const sleeve = sample ?? look.sleeve;
  return <span aria-hidden="true" className={`${styles.fill} ${styles.sleeve} ${deck ? styles.deck : ''}`}>
    {typeof sleeve === 'string' ? <SleevePrint sleeve={sleeve} /> : "print" in sleeve ? sleeve.print : <img className={styles.fill} src={sleeve.image_art_crop} alt="" />}
  </span>;
}

function SleevePrint({ sleeve }: { sleeve: keyof typeof sleeves }) {
  const [base, center, foil, motif] = sleeves[sleeve];
  return <svg className={styles.fill} viewBox="0 0 100 140" preserveAspectRatio="none" aria-hidden="true">
    <rect width="100" height="140" fill={base} />
    {motif && <g fill={foil}>
      <circle cx="50" cy="70" r="47" fill={center} opacity=".42" />
      <g fill="none" stroke={foil} strokeWidth=".65">
        <rect x="5" y="5" width="90" height="130" rx="4" />
        <path d="M9 25 25 9H75L91 25V115L75 131H25L9 115Z" />
        {Array.from({ length: 8 }, (_, i) => <ellipse key={i} cx="50" cy="70" rx="14" ry="38" opacity=".25" transform={`rotate(${i * 22.5} 50 70)`} />)}
        <circle cx="50" cy="70" r="34" />
      </g>
      {Array.from({ length: 48 }, (_, i) => <path key={i} d={`M50 34V${i % 4 ? 32 : 26}`} transform={`rotate(${i * 7.5} 50 70)`} stroke={foil} strokeWidth=".65" />)}
      {sleeve === 'Daybreak' && Array.from({ length: 16 }, (_, i) => <path key={i} d={`M48 54 50 ${i % 2 ? 49 : 44} 52 54Z`} transform={`rotate(${i * 22.5} 50 70)`} />)}
      {Array.from({ length: sleeve === 'Aether' ? 7 : 1 }, (_, i) => <path key={i} d={motif} fillRule="evenodd" transform={`rotate(${i * 360 / 7} 50 70)`} />)}
    </g>}
  </svg>;
}
