# Design system

Kind: Architecture.

## Principles

1. **The deck list anchors editing.** Details use the side panel or hover.
2. **Colour carries meaning.** Neutral black surfaces carry structure; semantics carry colour.
3. **Text first in the editor.** Images are on demand, not row art.
4. **Density supports reading.** Compact desktop rows; touch rules win on narrow screens.
5. **Every agent write is visibly an agent's.** A small square mark and plain words ("deckhelper for rowan"), never a colour; public views use generic attribution. Agent state stays off deck tiles and lists.
6. **Reasons are cheap.** One optional field accepts Enter to commit.
7. **Numbers use the sans with tabular figures and are server-supplied.** Monospace is for code and export text only.

## Tokens and Type

- `src/design/tokens.css` owns all tokens; component CSS never states raw values.
- True black surfaces; text tiers meet ≥4.5:1 contrast.
- Semantic palette: green (`--add`) = add, red (`--cut`) = cut, amber (`--warn`) = warn. Agents have no colour.
- Gold (`--brand`, `--brand-deep`) marks the primary action per group, active tabs, active deck toolbar labels, deck title wash, mana curve and card-type bars. Use role tokens. Editable fields use muted gold (`--field-focus-line`) on focus. Selection, button focus and active filters stay ivory (`--sel`, `--on`). Blue is for mana only.
- Use borderless fills for inline panels (`--surface`), dialogs and floating panels (`--overlay`), fields, buttons, filters and neutral chips. Floating panels use shadows. Thin horizontal rules can separate sections within a surface. Preserve warning and dashed edges. Dropdowns share the field fill (`--field-bg`) and button radius. Active filters stay ivory. Keep transparent borders for forced colours and visible focus outlines.
- Type: the system sans everywhere, numbers in tabular figures. One serif, `--font-heading` (self-hosted EB Garamond 600), sets headings: a deck's name, the Home hero, a profile's name; pointing the token at `--font-sans` removes it. Scale `--text-sm` to `--text-3xl` (13, 14, 15, 18, 24, 36).
- No template chrome: section heads are sentence case at 15–18px with any count beside them; no uppercase eyebrows, no middle dots in meta lines (commas), no zero counts, no boxes inside boxes.
- Motion: dialogs fade and rise (`--enter`); art settles in; the primary never animates; reduced motion removes all of it.

## Responsive layout and navigation

- Narrow screens and touch tablets use touch targets; the sheet is the touch form.
- The black rail pairs icons with labels, highlights the current row and keeps ivory counts. Deck shortcuts follow, with the avatar, handle and sign-out action at the foot. A phone has a top bar (mark, section, Inbox count) and bottom tabs: Home, Decks, Browse, Groups, Play.
- Single-level folders, their order and expansion are private owner preferences shared by the rail and My decks. Search reveals collapsed matches temporarily. Filing any deck, including an archived one, leaves its data and sharing unchanged. Removing a folder keeps its decks.
- Nav order: Home, My decks, Browse, Playgroups, Play, Inbox, Memories, Activity, Settings, then decks. Playgroups is always visible when signed in; Inbox shows while something waits; Memories and Activity once an agent is connected or they hold something; the open page keeps its item. Signed out, the rail is Home, My decks, Browse, Play, Settings (Table only) and Sign in.
- Deck panel views follow the same rule: Memories with an agent or content; Power, Checks and History once the deck holds more than its commander.
- Direct sign-in, registration and private links use a full-screen glass form over credited art. In-page actions open the same form in a centered dialog. Agent setup lives in Settings ▸ Connections, linked from the deck’s More menu and commander-only empty state.

## Components

- Every `ui/` component needs a `/design` example.
- No native `<select>`.
- The deck header carries the waiting-change count when expanded and folded. Review opens over the editor's tabs with a way back to the previous view, in a sheet on tablets, and on `/deck/:id/review` on phones. In the editor, proposed additions appear in their destination groups, and plus or minus marks with emphasized names identify affected rows. Group totals describe the saved list. Inbox has its own detail pane. Keep or Skip each change (a swap is one), Keep the rest per proposal, one Apply with one Undo and a receipt. A skip reason is promised only to an agent, which reads it.
- No coloured outlines on buttons; label chips may keep a tint without one. Meaning goes in `Button tone` (the leading icon, or a primary's fill). Accept/reject: rows with room use tone + icon on secondary buttons; one decision in a dialog or banner is a ghost Reject then a green primary Accept; tight rows, panels and phone use round `IconButton`s.
- Everything on card art, credits included, is lineless frosted glass (`--glass*`; contrast and fallbacks in tokens.css): grouped as a `Toolbar` (gold primary, ghost text actions, a separator, labelled icons), alone as `Button variant="glass"`.
- `Dialog` has two layouts. With `art`, the stored commander or card crop stands beside the form (a band on narrow screens), only on dialogs about one deck or card that already has credited art (Share, Fork, Rename, Lifecycle); every other dialog is plain. `ConfirmDialog` asks a question, states one line of consequence and offers a ghost "Keep …" before a solid red action. A toast is a pill with the deck or card's round art, else a neutral mark.

<!-- inventory:start -->

| Exports | Role |
| --- | --- |
| `Button`, `ButtonLink`, `IconButton`, `Toolbar`, `ToolbarSeparator`, `Icon`, `Chevron`, `Kbd` | Actions |
| `Chip`, `Badge`, `Pill`, `Dot`, `Byline` | Tags; a name with an agent mark |
| `Tabs`, `Segmented`, `Menu`, `ContextMenu` | Menus |
| `TextField`, `TextArea`, `Select`, `Checkbox`, `MultiSelect`, `Field`, `Stepper` | Inputs |
| `Meter`, `Box`, `Eyebrow`, `Section`, `Stack`, `Row`, `Spacer`, `Text` | Layout |
| `Banner`, `ErrorLine`, `ErrorPanel`, `EmptyState`, `Loading` | Feedback |
| `Dialog`, `ConfirmDialog`, `Explainer`, `Popover`, `placeNear`, `ToastProvider`, `useToast` | Overlays |
| `DiffView`, `Table`, `ClickableRow`, `CounterControl`, `KeyValue`, `ResizeHandle` | Data |
| `Page`, `PageHeader`, `SplitPane` | Frames |
| `useHotkeys`, `pressesFocusedControl`, `useLocalStorage`, `tokenPx`, `useNearView` | Hooks |
<!-- inventory:end -->

## Art

Stored, credited card art only (`/api/card-images/{scope}/art/` with nonblank artist). Full-screen backdrops may use a licensed higher-resolution copy of the same illustration with a recorded grant, matching crop path and artist. Never use generated, stock or uncredited art.

- **Home** scales credited art behind the selected deck and fades it into the page. Only signed-in owners see deck stats. Visitors choose from public decks.
- **Plate** (`DeckPlate`): art in a mat at its own size (at most 626px wide), never upscaled, dimmed or faded; the mat is the deck's identity colours at `--plate-mat` over the surface, with one hairline; the artist sits in a glass pill.
- **Deck cards**: My decks and profiles share 4:3 covers with titles over commander art. Browse keeps the title and price below a wide crop. Each remembers its own compact view. Playgroups use the Browse layout. Keep agent state off cards.
- **Public deck page**: a side column of borderless cover with the name over its fade, "Rowan Ellis's deck", one facts line (identity, cards, bracket, price), thesis and actions, beside the list grouped by type. On a phone the list follows the lead and long groups fold to their first rows.
- **Deck editor**: the header keeps the editor's structure (title row, add bar and filters, list, tabbed panel): the serif name, the commander, one facts line (identity, price, power) and unboxed counts of cards and checks on a gold-to-black fade, with the commander's art at native size on the right fading into it; it folds to one sans line as the list scrolls. The phone deck uses a plate head.
- **Profiles** keep a wide banner undimmed behind a glass name panel. Without a banner the identity stands alone.
- **Playgroup banners**: borderless credited art, a fade under the name and a glass toolbar with Invite first. Without art the name and actions stand alone. Invite previews show the same banner above the details.
- **Playgroups**: open the last available group on this device, with a switcher above the banner. Chat opens first, with recent messages above a growing composer. Activity and Decks are separate tabs. Members sit alongside.
- **Settings**: a section index alongside one panel at a time, with no visible page heading. Hosted accounts start on Public profile, local on Connections. Connections always links Memories and Activity under "Agent work", even while the rail hides them.
- `DeckArt` keeps the bands behind content: editor, feature, backdrop and strip.
