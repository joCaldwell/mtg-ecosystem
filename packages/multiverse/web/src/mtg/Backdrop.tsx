import { useState } from "react";
import type { CreditedArt } from "../domain/art.ts";
import styles from "./Backdrop.module.css";

// Only licensed copies of the same illustration, keyed by catalog face and printing
// (including face and printing, excluding cache timestamps). Keep the grant on file.
const licensed = new Map<string, { src: string; artist: string; licenseRef: string }>();

/** A bounded, sharp illustration over its own diffuse fill. The caller shows the credit. */
export function Backdrop({ art, side, onError }: {
  art: CreditedArt; side: "left" | "right"; onError(): void;
}) {
  const original = licensed.get(art.image_art_crop.split("/art/")[1]?.split("@")[0] ?? "");
  const [failed, setFailed] = useState<string>();
  const highRes = original?.artist === art.artist && original.licenseRef.trim() && original.src !== failed;
  const src = highRes ? original.src : art.image_art_crop;
  return <div className={styles.art} data-side={side}>
    <img className={styles.wash} src={src} alt="" />
    <img className={styles.focus} key={src} src={src} alt="" fetchPriority="high"
      onLoad={({ currentTarget: img }) => img.style.setProperty("--source-width", img.naturalWidth + "px")}
      onError={() => highRes ? setFailed(src) : onError()} />
  </div>;
}
