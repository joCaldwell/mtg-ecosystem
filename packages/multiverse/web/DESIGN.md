# Design system

Kind: Architecture.

## Principles

1. **The deck list anchors editing.** Details use the side panel, banner or hover.
2. **Colour carries meaning.** Neutral black surfaces carry structure; semantics carry colour.
3. **Text first in the editor.** Images are on-demand references, not row art.
4. **Density supports reading.** Compact desktop rows; touch rules win on narrow screens.
5. **Every agent write is visibly an agent's.** Violet plus agent name; public views use generic attribution.
6. **Reasons are cheap.** One optional field accepts Enter to commit.
7. **Numbers are monospaced and server-supplied.**

## Tokens and Type

- `src/design/tokens.css` owns all tokens; component CSS never states raw values.
- True black surfaces; text tiers meet ≥4.5:1 contrast.
- Semantic palette: violet (`--agent`) = agent, green (`--add`) = add, red (`--cut`) = cut.

## Responsive layout and navigation

- Narrow screens and touch tablets use touch targets; the sheet is the touch form.
- Nav order: Home, My decks, Play, Inbox, Memories, Activity, Profile, Settings, then decks.

## Components

- Every `ui/` component needs a `/design` example.
- No native `<select>`.
- Individual decisions come before Review all.

<!-- inventory:start -->

| Exports | Role |
| --- | --- |
| `Button`, `ButtonLink`, `IconButton`, `Icon`, `Chevron`, `Kbd` | Actions |
| `Chip`, `Badge`, `Pill`, `Dot` | Tags |
| `Tabs`, `Segmented`, `Menu`, `ContextMenu` | Menus |
| `TextField`, `TextArea`, `Select`, `Checkbox`, `MultiSelect`, `Field`, `Stepper` | Inputs |
| `Meter`, `Box`, `Eyebrow`, `Section`, `Stack`, `Row`, `Spacer`, `Text` | Layout |
| `Banner`, `ErrorNote`, `EmptyState`, `Loading` | Feedback |
| `Dialog`, `ConfirmDialog`, `Explainer`, `Popover`, `placeNear`, `ToastProvider`, `useToast` | Overlays |
| `DiffView`, `Table`, `ClickableRow`, `CounterControl`, `KeyValue`, `ResizeHandle` | Data |
| `Page`, `PageHeader`, `SplitPane` | Frames |
| `useHotkeys`, `pressesFocusedControl`, `useLocalStorage`, `tokenPx`, `useNearView` | Hooks |
<!-- inventory:end -->

## Art

Stored, credited card art only (`cards.scryfall.io/art_crop/` with nonblank artist). Never use generated, stock, bundled or uncredited art.
