// Link previews for shared pages (contract §18.5). Discord, Slack
// and search engines read the HTML they are served, not what the app renders
// afterwards, so /d/<slug> and /u/<handle> get their tags in index.html.
// Tags follow the Open Graph protocol (https://ogp.me/: og:title, og:type,
// og:image and og:url are the required four) and X's card markup
// (https://developer.x.com/en/docs/x-for-websites/cards/overview/markup).

import { imagePath } from "./image-source.ts";
import { creditedArt } from "./art.ts";
import type { Database } from "./sqlite.ts";
import type { Actor } from "./actor.ts";
import { ServiceError } from "./errors.ts";
import { formatOf } from "./formats.ts";
import { publicProfile } from "./profiles.ts";
import { publicDeckState } from "./state.ts";

const SITE = "Multiverse";
const COLOURS: Record<string, string> = { W: "White", U: "Blue", B: "Black", R: "Red", G: "Green" };

export interface LinkPreview {
  /** 404 when the requester cannot read what the path names. */
  status: 200 | 404;
  head: string;
}

function escape(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

function identityName(identity: string): string {
  return identity ? identity.split("").map((c) => COLOURS[c] ?? c).join(", ") : "Colourless";
}

function tags(t: { title: string; description: string; url: string; image?: string | null; type: string; index: boolean }): string {
  const meta = (attr: "name" | "property", key: string, value: string) => `<meta ${attr}="${key}" content="${escape(value)}" />`;
  const path = t.image && imagePath(t.image, "public");
  return [
    `<title>${escape(t.title)}</title>`,
    meta("name", "description", t.description),
    ...(t.index ? [] : [meta("name", "robots", "noindex")]),
    meta("property", "og:site_name", SITE),
    meta("property", "og:type", t.type),
    meta("property", "og:title", t.title),
    meta("property", "og:description", t.description),
    meta("property", "og:url", t.url),
    ...(path ? [meta("property", "og:image", new URL(path, t.url).href)] : []),
    meta("name", "twitter:card", path ? "summary_large_image" : "summary"),
  ].join("\n    ");
}

/** The head tags for a shared page, or null when the path is not one. */
export function linkPreview(db: Database, viewer: Actor | null, pathname: string, origin: string): LinkPreview | null {
  const deck = pathname.match(/^\/d\/([^/]+)$/);
  const user = pathname.match(/^\/u\/([^/]+)$/);
  if (!deck && !user) return null;
  const url = `${origin}${pathname}`;
  const missing = (what: string): LinkPreview => ({
    status: 404,
    head: tags({ title: `${what} not found · ${SITE}`, description: "This page is private or no longer exists.", url, type: "website", index: false }),
  });
  try {
    if (deck) {
      const shared = publicDeckState(db, viewer, decodeURIComponent(deck[1]));
      const commanders = shared.cards.filter((c) => c.role === "commander" && !c.maybe);
      const format = formatOf(shared.deck.format);
      const target = shared.power.target?.mapping;
      const bracket = target?.bracket != null ? `Bracket ${target.bracket}${target.provisional ? " (provisional)" : ""}${target.name ? ` · ${target.name}` : ""} target` : null;
      // Art only with its credit (contract §18.5); an unrefreshed database has none.
      const credited = (format.commanders ? commanders : shared.cards.filter((c) => c.oracle_id === shared.deck.cover_oracle_id)).map(creditedArt).find(c => c !== null);
      const art = credited?.image_art_crop ?? null;
      const artist = credited?.artist ?? null;
      const description = [
        ...(format.commanders ? [commanders.length ? commanders.map((c) => c.name).join(" and ") : "No commander yet",
          identityName(shared.deck.color_identity)] : []),
        bracket,
        `${format.name} deck by ${shared.deck.owner.handle}`,
        artist && art ? `Art by ${artist}` : null,
      ].filter(Boolean).join(" · ");
      return {
        status: 200,
        head: tags({ title: `${shared.deck.name} · ${shared.deck.owner.handle}`, description, url, image: art, type: "website", index: shared.deck.visibility === "public" }),
      };
    }
    const profile = publicProfile(db, viewer, decodeURIComponent(user![1]));
    const count = profile.decks.length;
    return {
      status: 200,
      head: tags({
        title: `${profile.display_name} (${profile.handle}) · ${SITE}`,
        description: [`${count} public deck${count === 1 ? "" : "s"} by ${profile.handle}`, profile.banner ? `Art by ${profile.banner.artist}` : null].filter(Boolean).join(" · ") + ".",
        url, image: profile.banner?.image_art_crop ?? null, type: "profile", index: count > 0,
      }),
    };
  } catch (e) {
    if (e instanceof ServiceError && e.status === 404) return missing(deck ? "Deck" : "Profile");
    if (e instanceof URIError) return missing(deck ? "Deck" : "Profile");
    throw e;
  }
}

/** index.html with the preview's tags in place of its own title. */
export function withPreview(html: string, preview: LinkPreview): string {
  // Replacer functions: a deck named "A$'B" must not be read as a "$'" pattern.
  const head = html.replace(/<title>[^<]*<\/title>/, () => "");
  return head.replace("</head>", () => `  ${preview.head}\n  </head>`);
}
