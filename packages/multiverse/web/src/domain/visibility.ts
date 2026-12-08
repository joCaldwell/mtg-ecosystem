// How a shared deck's visibility is named and drawn (contract §18.2).
import type { IconName } from "../ui/index.ts";

type Shared = "playgroups" | "unlisted" | "public";
export const VISIBILITY_LABEL: Record<Shared, string> = { playgroups: "Playgroups", unlisted: "Unlisted", public: "Public" };
export const VISIBILITY_ICON: Record<Shared, IconName> = { playgroups: "people", unlisted: "link", public: "globe" };
