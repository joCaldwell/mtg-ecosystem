import { join } from "node:path";
import type { GameIdentity } from "../shared/contracts.ts";
import { readPrivate, observePrivateFailure, type NativeFileObserver } from "./native-private.ts";

/** Lazy lifecycle access preserves identity -> state -> root -> file ordering.
 * A number is that person's seat bootstrap; `operator` is the host-only issued file
 * whose capability only supervision presents (the relay forwards the seat's). */
export function readNativeBootstrap(identity: GameIdentity, expected: GameIdentity,
  state: () => { session?: string; stopping: boolean; child: { exitCode: number | null; signalCode: string | null } } | undefined,
  root: () => string, observe: NativeFileObserver | undefined, file: number | "operator"): string {
  let check: "identity" | "lifecycle" = "identity";
  let path: string;
  try {
    if (!["catalog_sha256", "profile", "engine_build_id", "server_build_id"].every(key => identity[key as keyof GameIdentity] === expected[key as keyof GameIdentity])) throw new Error("Native lifecycle unavailable");
    check = "lifecycle";
    const current = state();
    if (!current?.session || current.stopping || current.child.exitCode !== null || current.child.signalCode !== null) throw new Error("Native lifecycle unavailable");
    check = "identity";
    path = file === "operator" ? join(root(), "operator.json") : join(root(), current.session, `seat-${file}.json`);
  } catch (error) {
    observePrivateFailure(observe, { file_scope: "bootstrap_guard", file_step: "guard", file_check: check });
    throw error;
  }
  return readPrivate(path, 4096, detail => observePrivateFailure(observe, { file_scope: file === "operator" ? "operator" : "bootstrap_seat", ...detail }));
}
