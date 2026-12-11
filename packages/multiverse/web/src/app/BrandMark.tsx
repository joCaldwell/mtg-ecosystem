import mark from "../design/mark.svg";
import styles from "./BrandMark.module.css";

/** The surrounding wordmark or home link supplies the accessible name. */
export function BrandMark({ className }: { className?: string }) {
  return <img className={className ? `${styles.mark} ${className}` : styles.mark} src={mark} alt="" />;
}
