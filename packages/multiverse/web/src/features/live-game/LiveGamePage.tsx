import { TableAppearance } from "../../app/TableAppearance.tsx";
import { api, type GameHistoryItem, type GameRound } from "../../api/client.ts";
import { Recap } from "../play/index.ts";
import { useToast } from "../../ui/index.ts";
import { useEffect, useMemo, useState } from "react";
import { LiveGamePage as GameLiveGamePage, LiveGameStarting as GameLiveGameStarting } from "@multiverse/game/live-page";
import { beginGameRequestBudget, productFetch, waitForGameRequestCooldown } from "../../api/request-budget.ts";
import { cancelStartingLaunch, clearPendingLaunches, finishStartingLaunchOnConflict, gameBrowserHost, type ReplayLink } from "../../app/game-host.ts";
import { useSession } from "../../app/Session.tsx";

function useHostedGameHost() {
  const { session } = useSession();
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
  return { userId: session.user?.id, host };
}

export function LiveGamePage({ gameId }: { gameId: string }) {
  const { userId, host } = useHostedGameHost();
  useEffect(() => () => clearPendingLaunches(), [userId]);
  const { toast } = useToast();
  const [recap, setRecap] = useState<{ board: GameHistoryItem["outcome"]; replay?: ReplayLink }>();
  const flush = useMemo(() => {
    const pending: GameRound[] = [];
    let writing = Promise.resolve();
    // Keep the head of the queue until acknowledged. Cursor ordering on
    // the server makes retries safe even when only the reply was lost.
    return (rounds: GameRound[] = []) => {
      writing = writing.then(async () => {
        pending.push(...rounds);
        while (pending.length) {
          const batch = pending.slice(0, 32);
          try { await api.recordRounds(gameId, batch); }
          catch {
            if (!rounds.length) toast("Some rounds couldn’t be saved.", { tone: "error" });
            return;
          }
          pending.splice(0, batch.length);
        }
      });
      return writing;
    };
  }, [gameId, userId, toast]);
  const recapHost = useMemo(() => ({ ...host, onRecap: (board: GameHistoryItem["outcome"], replay?: ReplayLink) => setRecap({ board, replay }), recordRounds: flush }), [host, flush]);
  return <>
    <GameLiveGamePage key={userId} host={recapHost} gameId={gameId} TableAppearance={TableAppearance} />
    {recap && <Recap gameId={gameId} onClose={() => setRecap(undefined)} finalBoard={recap.board} replay={recap.replay} beforeLoad={flush} />}
  </>;
}

export function LiveGameStarting({ launch }: { launch: Parameters<typeof GameLiveGameStarting>[0]["launch"] }) {
  const { userId, host } = useHostedGameHost();
  return <TableAppearance><GameLiveGameStarting key={`${userId ?? ""}:${launch.id}`} launch={launch} host={host}
    onBack={cancelStartingLaunch} onConflict={finishStartingLaunchOnConflict} /></TableAppearance>;
}
