# Design system

Kind: Architecture.

Dark, dense tool for reading card text and making decisions (`/design` is the live
reference). [ARCHITECTURE](ARCHITECTURE.md) owns boundaries, data flow, routes and
breakpoints; this doc owns appearance and interaction. Exact values live in tokens
and CSS Modules; regression floors live in `browser-checks/check-*.mjs`.

## Principles

1. **The deck list anchors editing.** Details use the side panel, banner or hover
   card; only an explicitly requested dialog/sheet covers it.
2. **Colour carries meaning.** Neutral black surfaces carry structure; features do
   not get their own colours.
3. **Text first in the editor.** Images are on-demand references, not row art.
4. **Density supports reading.** Compact desktop rows space groups, not rows; touch
   rules win at narrower widths.
5. **Every agent write is visibly an agent's.** Violet plus agent name; public
   readers see generic agent attribution and private names never leak.
6. **Reasons are cheap.** One optional field accepts Enter to commit.
7. **Numbers are monospaced and server-supplied.**

## Tokens and type

`src/design/tokens.css` owns all tokens (component CSS never states raw values);
`design/base.css` owns `.visually-hidden`.

| Meaning | Tokens / treatment |
| --- | --- |
| Agent authorship, proposals, waiting | Violet `--agent` |
| Add, pass, accept | Green `--add` |
| Cut, fail, reject | Red `--cut` |
| Missing, provisional, off target | Amber `--warn` |
| Owner selection, focus, primary action | Blue `--sel`; `--action` aliases it |
| Deck identity | `--identity-*`, stripe/gallery fallback and permitted charts only |
| Structure, lifecycle, visibility | Neutral greys; words/icons convey state |

True-black canvas, neutral near-black surfaces, opaque popovers and transparent
white edges/hovers (no blue greys; derived from
[T3 Code's dark theme](https://github.com/pingdotgg/t3code/blob/main/apps/web/src/index.css)).
Fallback stacking: sticky < popover < dialog < hover < toast; native overlays use
the top layer.

Text tiers (`--text`, `--text-soft`, `--muted`, `--faint`) meet 4.5:1 on actual
surfaces; disabled ink is for disabled controls only; primary action ink stays
black. Forced Colors keeps outlines and selected/current states. Use `rem` at 100%
root for user text scaling; numbers, timestamps and code use tabular mono. Headers
align h1/actions with content (no grey bands/subtitles). Prose keeps a reading
measure; tables scroll in their own container.

## Writing in the UI

Sentence case, outcome-led actions (“Accept the edit”, not “OK”), useful empty
states, no exclamation marks. Call owner choices decisions (never “rules”/“rulings”);
preserve user text; keep revision numbers in agent-facing records. One name per
action (“New deck”). Place privacy/destructive consequences beside the decision;
label sparse help for unfamiliar concepts (“Who can edit?”), never “Learn more”.
Agent-sensitive copy uses `useVoice`; errors stay neutral. Sample data is labelled,
private and attributed to `sample-agent`; connecting an agent is optional.

## Responsive layout and navigation

Phones read and decide (spec §11.2); [ARCHITECTURE](ARCHITECTURE.md#responsive-composition-and-navigation)
owns breakpoints/scrolling. No sideways scroll at 375 px; respect 200% text scaling.
Tablet editor controls use touch targets regardless of pointer; coarse pointers omit
keyboard hints and inspect instead of hover.

Nav order: Home, My decks, Play, Inbox, Memories, Activity, Profile, Settings, then
decks (Activity is standalone; Profile has no tabs). Desktop toggle keeps position
when collapsed; rail preserves accessible names, lifecycle and Inbox count. Footer
shows latest authenticated request plus confirmed agent context without implying a
live connection. Lifecycle/sharing labels are neutral with state in accessible names
(Paper implicit); lifecycle menu confirms archiving and ends with “Who can edit?”.
Inbox badges are violet and hide zero; deck search never mutates editor state.

## Brand and card symbols

`app/BrandMark`: decorative `currentColor` SVG of three fanned cards (shared by
favicon; no raster logos). Mana uses Scryfall static SVGs in fixed boxes with spoken
labels and token-coloured fallback discs. `ColourIdentity` has one accessible name;
charts pair mana colours with named legends. Identity accents never tint
text/controls or replace semantic state colours.

## Components

`ui/` is generic; `mtg/` presents Magic facts. New components need a `/design`
example; `test/web-architecture.test.ts` checks this inventory against `ui/index.ts`.

<!-- inventory:start -->
Exported from `ui/index.ts`; nothing here knows Magic or this app.

| Exports | Use |
| --- | --- |
| `Button`, `ButtonLink`, `IconButton`, `Icon`, `Chevron`, `Kbd` | Actions with semantic variants, one neutral disabled look; IconButton requires `label` |
| `Chip`, `Badge`, `Pill`, `Dot` | Tags/filters (`dashed` when unconfirmed), counts, `aria-pressed` toggles, status marks |
| `Tabs`, `Segmented`, `Menu`, `ContextMenu` | Panels, few-view choice, action menus restoring focus |
| `TextField`, `TextArea`, `Select`, `Checkbox`, `MultiSelect`, `Field`, `Stepper` | Inputs; disabled Stepper arrows stay focusable |
| `Meter`, `Box`, `Eyebrow`, `Section`, `Stack`, `Row`, `Spacer`, `Text` | Layout and tokenized text; Section keeps h2/h3 hierarchy |
| `Banner`, `ErrorNote`, `EmptyState`, `Loading` | Strips and status lines; EmptyState may own the heading |
| `Dialog`, `ConfirmDialog`, `Explainer`, `Popover`, `placeNear`, `ToastProvider`, `useToast` | Overlays (below) |
| `DiffView`, `Table`, `ClickableRow`, `CounterControl`, `KeyValue`, `ResizeHandle` | Diffs, tables, counters, label/value lists, keyboard resize |
| `Page`, `PageHeader`, `SplitPane` | Screen frame and list/detail columns |
| `useHotkeys`, `pressesFocusedControl`, `useLocalStorage`, `tokenPx`, `useNearView` | Shortcuts (ignored while typing except Escape), storage, sizes, deferred loads |
<!-- inventory:end -->

## Overlays and controls

- **Dialog:** native `showModal()` (top layer, inertness, focus containment/return,
  `data-autofocus`), no manual Tab trap or scroll lock, with busy guards. Escape
  cancels inline editors before closing sheets; dragging selection onto backdrop
  never dismisses. Sheet/drawer are Dialog placements.
- **Popover:** top layer + CSS anchors with fallbacks, within dialog inertness,
  synced native dismissal. Escape dismisses active overlay only; screen hotkeys
  defer. **Explainer** opens a named region and returns focus.
- **Menu:** native focusgroup or one legacy ARIA keyboard system, never both.
  **Select:** trigger-focused with `aria-activedescendant` (Enter/Space commit,
  Escape cancels, Tab commits and moves on). **MultiSelect:** named native-checkbox
  group (Tab/Space/Escape/Done; empty text is not an option). Shared rotating
  chevron; no native `<select>`.
- **Forms:** native constraints, invalid submit focuses persistent error, typing
  does not re-announce, writes freeze controls and guard dismissal, IME Enter/Escape
  respect composition (incl. Safari keyCode 229). **Toast** stays on hover/focus.
- **Motion/focus:** visible focus, non-spatial feedback under reduced motion, no
  smooth scroll, remote refresh never steals focus, usable native scrollbars
  (incl. Forced Colors).

## Deck editor and inspection

Add cards keeps `/`, Enter, Shift+Enter (shortlist, keep results) and Escape (back
to input); results fit viewport; loading/errors/empty are statuses, not options.
Filters show matched/full counts and restore scroll/selection/details on clear. Wide
viewports add columns rather than stretching.

Row click opens details (neutral fill). Right-click, modifier-click, Shift+Space and
details action toggle bulk selection on editable rows (touch taps once active);
selected rows use blue outline/fill (details/review fills win). Bulk bar sits below
the list without shifting rows (sticky bottom on tablets). Maybe rows are whole
buttons outside bulk selection. `?` and inline card refs open `CardSheet` with focus
return; rules text keeps constant measure.

Panel tabs (Review, Brief, Power, Stats, Checks, Memories, History) are one
scrolling line (`aria-current`). Inspection swaps to a Back control naming the
origin while hiding/inerting the previous view (preserving drafts/scroll/cursor);
in a sheet, Escape exits inspection first.

Secondary purposes sit below primary slot, not on rows. Board offers Main deck and
server-eligible roles (keeping invalid current role for repair). Copies uses a
direct-typing Stepper whose bursts coalesce into one command/undo (floor 1, Cut
removes, ceiling `copy_limit`). Stale warnings stay visible without revision prose;
budgets live in Settings. Inbox decides the selected proposal with optional reason
(individual decisions precede Review all). Import previews cuts first. Settings
setup starts open until agent contact.

## Statistics and tokens

Server-computed (spec §§4.4–4.5, 11.4). Deck Stats leads with totals/curve, paired
WUBRG donuts and neutral type bars, visually hidden headings and always-visible
labels; any-colour, flexible, colourless and incomplete coverage stay separate.
Costs/deltas show source/date and unpriced counts. Tokens/emblems follow maybes with
producing-card counts (click/Enter opens `TokenDetail`; distinguish unavailable
catalog from empty; omit missing images).

## Art

Real stored card art only (spec §11.4): `DeckArt`/`DeckThumbnail` admit up to two
partner crops with nonblank artists and HTTPS `cards.scryfall.io/art_crop/` URLs
(checked in `src/art.ts` and `domain/art.ts`). No generated, stock, bundled,
uncredited crops or constructed API URLs. Inspection images keep printed
artist/copyright; decorative art uses empty alt, reserves space and hides credits
on error.

| Variant | Placement | Loading |
| --- | --- | --- |
| strip | Roster, public profile, styleguide | Near scroll container |
| editor / banner / showcase | Owner header / phone header / public page | Eager (showcase: high priority) |
| backdrop | Sign-in/empty-account panel, one land/visit | Eager, no rotation |
| feature | Home and Play (stored land/commander art), local scrim | Eager |
| thumbnail | Sidebar/drawer | Deferred |

Use local `--bg` scrims behind text (never full-width wash). One quiet credit per
crop (owner-directed rest opacity is the sole contrast exception). Gallery cards are
whole links; zoom only without reduced motion. Missing/failed art keeps its frame
with restrained identity tint. Editor hero folds without timed easing
([header scroll](ARCHITECTURE.md#deck-workflows)); archived notices offer switch
lifecycle or fork.

No art in Inbox, Activity, Memories, Settings or dialogs. Play tables are
image-first ([play table plan](../../../docs/play-table.md)); live art follows
[client presentation](../../../docs/game-client.md#package-privacy-and-presentation-boundaries).
