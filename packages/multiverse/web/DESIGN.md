# Design system

Kind: Architecture.

## Principles

1. **Deck list anchors editing.** Details live in the side panel or hover.
2. **Colour carries meaning.** Neutral black surfaces carry structure; semantics carry colour.
3. **Text first in the editor.** Images are on demand, not row art.
4. **Density supports reading.** Compact desktop rows; touch wins on narrow screens.
5. **Every agent write is visibly an agent's.** Small square mark + plain words ("deckhelper for rowan"), never colour; public views use generic attribution; keep agent state off deck tiles and lists.
6. **Reasons are cheap.** One optional field accepts Enter to commit.
7. **Numbers use tabular sans and are server-supplied.** Monospace is for code and export text only.

Fast iteration: web typecheck, affected tests and one screenshot capture of changed screens per round (Josh judges screenshots); full browser QA only before production promotion.

## Tokens and Type

- `src/design/tokens.css` owns all tokens; component CSS never states raw values.
- True black surfaces; text tiers meet ≥4.5:1 contrast.
- Semantics: green (`--add`), red (`--cut`), amber (`--warn`); agents have no colour; blue is for mana only.
- Gold (`--brand`, `--brand-deep`) marks primary actions, active tabs/toolbar labels, deck title wash and stats bars. Use a gold Badge for waiting edits on deck tabs and their entry points. Sidebar and Inbox counts stay ivory. Muted gold (`--field-focus-line`) marks focused fields. Ivory (`--sel`, `--on`) marks selection, button focus and active filters.
- Borderless fills (`--surface`, `--overlay` with shadows, `--field-bg`); preserve warning/dashed edges, transparent borders for forced colours and visible focus outlines.
- System sans everywhere; `--font-heading` (EB Garamond 600) sets major headings only (deck name, Home hero, profile name; pointing to `--font-sans` disables it).
- No template chrome: sentence-case section heads with count beside, no uppercase eyebrows, commas not middle dots in meta lines, no zero counts, no boxes inside boxes.
- Motion: dialogs use `--enter`, primary never animates, reduced motion removes all motion.

## Responsive layout and navigation

- Narrow screens and touch tablets use touch targets and sheets.
- Nav order: Home, My decks, Browse, Playgroups, Play, Inbox, Memories, Activity, Settings, then decks. Signed in: Playgroups always shows, Inbox only while waiting, Memories/Activity once an agent is connected or non-empty; open page keeps its item. Signed out: Home, My decks, Browse, Play, Settings (`#table`), Sign in.
- Single-level folders (order/expansion) are private owner preferences shared by rail and My decks; filing leaves deck data/sharing unchanged; removing a folder keeps its decks.
- Open on waiting edits, Brief before Power. Later edits update counts without switching tabs. Otherwise decks without slots open by card type on Stats once they have cards. Decks with slots open on slots and Brief. Only picked Type persists. Show Memories with agent content or a connected agent. Show Checks, History and Power beyond a lone commander, or Power for a waiting target.
- Direct sign-in, registration and private links use a full-screen glass form over credited art; in-page actions use a centered dialog. Agent setup lives in Settings ▸ Connections.

## Components

- Every `ui/` component needs a `/design` example; no native `<select>`.
- Review: proposed additions sit in destination groups; group totals describe the saved list; Keep/Skip each change (swap = one), Keep the rest per proposal, one Apply with one Undo and receipt; skip reasons are promised only to agents.
- No coloured button outlines (`Button tone` carries meaning). Everything on card art uses lineless frosted glass (`--glass*`).
- `Dialog` `art` only on single-deck/card dialogs with existing credited art (Share, Fork, Rename, Lifecycle). `ConfirmDialog` asks a question, states one consequence line and puts ghost "Keep …" before solid red.

## Art

Stored, credited card art only (`/api/card-images/{scope}/art/` with nonblank artist). Full-screen backdrops may use a licensed higher-res copy with a recorded grant, matching crop path and artist. Never generated, stock or uncredited art.

- `DeckPlate` renders art at native size (≤626 px), never upscaled, dimmed or faded.
- Settings: hosted accounts start on Public profile, local on Connections; Connections always links Memories and Activity under "Agent work" even while the rail hides them.
