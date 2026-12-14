/** The Effects panel as shown. `wanted` is the "open Effects when there are
 * effects" setting: the panel closes itself when the last effect ends and
 * opens again when effects return if the setting is on. The Effects button
 * opens or closes it in between; opened with none, it stays open. */
export interface EffectsPanel { readonly open: boolean; readonly any: boolean }
export function effectsPanel(wanted: boolean, any: boolean): EffectsPanel {
  return { open: wanted && any, any };
}
/** The panel once the effects change: only a change between none and some
 * moves it, and effects beginning never close one the player opened. */
export function effectsPanelAfter(panel: EffectsPanel, wanted: boolean, any: boolean): EffectsPanel {
  return panel.any === any ? panel : { open: any && (panel.open || wanted), any };
}
