import { useEffect, useMemo } from "react";
import { LiveGamePage as GameLiveGamePage } from "@multiverse/game/live-page";
import { beginGameRequestBudget, productFetch, waitForGameRequestCooldown } from "../../api/request-budget.ts";
import { clearPendingOpenings, gameBrowserHost } from "../../app/game-host.ts";
import { useSession } from "../../app/Session.tsx";

export function LiveGamePage({ gameId }: { gameId: string }) {
  const { session } = useSession();
  useEffect(() => () => clearPendingOpenings(), [session.user?.id]);
  const policy = session.mode === "hosted" && session.user ? session.ui_request_budget : undefined;
  const count = policy?.count;
  const windowMs = policy?.window_ms;
  const account = session.user ? String(session.user.id) : undefined;
  const host = useMemo<typeof gameBrowserHost>(() => {
    const base = account ? { ...gameBrowserHost, account } : gameBrowserHost;
    if (count === undefined || windowMs === undefined) return base;
    return {
      ...base,
      requestFetch: productFetch,
      startRequestBudget: () => beginGameRequestBudget({ count, window_ms: windowMs }),
      api: {
        ...gameBrowserHost.api,
        async getGame(id, signal) {
          await waitForGameRequestCooldown(signal);
          return gameBrowserHost.api.getGame(id, signal);
        },
      },
    };
  }, [account, count, windowMs]);
  return <GameLiveGamePage key={session.user?.id} host={host} gameId={gameId} />;
}
