/** Product-owned production SPA surface. API/MCP/auth transports remain backend
 * routes; any other extensionless path gets the app's 404 page with a 404 status. */
export function isApplicationPath(pathname: string): boolean {
  return /^\/(?:play(?:\/(?:games|lobbies)\/[a-f0-9]{32}|\/[0-9A-Za-z]{12})?|servers(?:\/connect)?|login|signup|decks|browse|playgroups(?:\/[1-9]\d{0,14})?|join\/[0-9A-Za-z]{12}|inbox|memories|activity|settings|moderation|design|consent|privacy|terms|deck\/[^/]+(?:\/(?:review|playtest))?|[du]\/[^/]+)?$/.test(pathname);
}
