import { request } from "./transport.ts";

// Public profiles can end a session without loading the editor's API client.
export const signOut = () => request("POST", "/api/auth/sign-out", {});
