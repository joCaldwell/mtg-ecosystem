import { useState } from "react";
import { signOut as endSession } from "../api/auth.ts";
import { errorWords } from "../api/transport.ts";
import { useToast } from "../ui/index.ts";

export function useSignOut() {
  const { toast } = useToast();
  const [signingOut, setSigningOut] = useState(false);
  async function signOut() {
    setSigningOut(true);
    try {
      await endSession();
      location.assign("/");
    } catch (error) {
      setSigningOut(false);
      toast(`Couldn't sign out. ${errorWords(error)}`, {
        tone: "error", action: { label: "Try again", onAction: signOut },
      });
    }
  }
  return { signOut, signingOut };
}
