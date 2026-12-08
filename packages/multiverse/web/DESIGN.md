# Design system

Kind: Architecture.

## Principles

1. **The deck list anchors editing.** Details use the side panel, banner or hover.
2. **Colour carries meaning.** Neutral black surfaces carry structure; semantics carry colour.
3. **Text first in the editor.** Images are on demand, not row art.
4. **Density supports reading.** Compact desktop rows; touch rules win on narrow screens.
5. **Every agent write is visibly an agent's.** Violet plus agent name; public views use generic attribution.
6. **Reasons are cheap.** One optional field accepts Enter to commit.
7. **Numbers use the sans with tabular figures and are server-supplied.** Monospace is for code and export text only.

## Tokens and Type

- `src/design/tokens.css` owns all tokens; component CSS never states raw values.
- True black surfaces; text tiers meet ≥4.5:1 contrast.
- Semantic palette: violet (`--agent`) = agent, green (`--add`) = add, red (`--cut`) = cut, amber (`--warn`) = warn.
- Nothing interactive is blue (`--mana-u` is a mana colour only). The primary, focus, selection, pressed toggles and filters that are on are ivory (`--action`, `--sel`) with black ink.
- Edges: raised surfaces and controls take one hairline ring (`--edge`, `--elevation-*` when raised) over a transparent border for forced colours; text fields a border as faint; glass none. Focus is an outline (fields: ivory border, `--focus-halo`).
- System font. Motion: dialogs fade and rise (`--enter`); art settles in; the primary never animates; reduced motion removes all of it.

## Responsive layout and navigation

- Narrow screens and touch tablets use touch targets; the sheet is the touch form.
- Nav order: Home, My decks, Browse, Playgroups, Play, Inbox, Memories, Activity, Settings, then decks. Playgroups shows once you are in one or invited; Inbox while something waits; Memories and Activity once an agent is connected or they hold something; the open page keeps its item. Signed out, the rail is Home, Browse, Play and Sign in.
- Deck panel views follow the same rule: Review and Memories with an agent or content; Power, Checks and History once the deck holds more than its commander.
- Sign-in is a pop-up over the page that asked for it, never a page of its own. Agents are reached only from Settings ▸ Connections and a deck's More ▸ Work with an AI agent.

## Components

- Every `ui/` component needs a `/design` example.
- No native `<select>`.
- Individual decisions come before Review all.
- No coloured outlines on buttons; label chips may keep a tint without one. Meaning goes in `Button tone` (the leading icon, or a primary's fill). Accept/reject: rows with room use tone + icon on secondary buttons; one decision in a dialog or banner is a ghost Reject then a green primary Accept; tight rows, panels and phone use round `IconButton`s.
- Everything on card art, credits included, is lineless frosted glass (`--glass*`; contrast and fallbacks in tokens.css): grouped as a `Toolbar` (ivory primary, ghost text actions, a separator, labelled icons), alone as `Button variant="glass"`.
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

Stored, credited card art only (`cards.scryfall.io/art_crop/` with nonblank artist). Never use generated, stock, bundled or uncredited art.
