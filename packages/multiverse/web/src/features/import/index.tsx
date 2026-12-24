import { lazy, Suspense } from "react";
import type { ImportDialogProps } from "./ImportDialog.tsx";

const Loaded = lazy(() => import("./ImportDialog.tsx").then(m => ({ default: m.ImportDialog })));

/** The import screen, downloaded when it opens. */
export function ImportDialog(props: ImportDialogProps) {
  return <Suspense fallback={null}><Loaded {...props} /></Suspense>;
}
