/** Product-owned production SPA surface. API/MCP/auth transports remain backend
 * routes; any other extensionless path gets the app's 404 page with a 404 status. */
export function isApplicationPath(pathname: string): boolean {
  return /^\/(?:play(?:\/games\/[a-f0-9]{32})?|servers(?:\/connect)?|decks|browse|inbox|memories|profile|activity|settings|design|signin|consent|privacy|terms|deck\/[^/]+(?:\/(?:review|playtest))?|[du]\/[^/]+)?$/.test(pathname);
}
