import { TableAppearance } from "../../app/TableAppearance.tsx";
import { api, type GameRound } from "../../api/client.ts";
import { Recap } from "../play/index.ts";
import { useToast } from "../../ui/index.ts";
import { useEffect, useMemo, useRef, useState } from "react";
import { LiveGamePage as GameLiveGamePage, LiveGameStarting as GameLiveGameStarting } from "@multiverse/game/live-page";
import { beginGameRequestBudget, productFetch, waitForGameRequestCooldown } from "../../api/request-budget.ts";
import { cancelStartingLaunch, clearPendingLaunches, finishStartingLaunchOnConflict, gameBrowserHost } from "../../app/game-host.ts";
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
  const [board, setBoard] = useState<boolean | null>(null);
  const saves = useRef(Promise.resolve());
  const recapHost = useMemo(() => ({
    ...host, onRecap: setBoard,
    recordRounds(rounds: GameRound[]) {
      saves.current = saves.current.then(async () => {
        for (let i = 0; i < rounds.length; i += 32) await api.recordRounds(gameId, rounds.slice(i, i + 32));
      }).catch(() => { toast("Some rounds couldn’t be saved.", { tone: "error" }); });
    },
  }), [host, gameId, toast]);
  return <>
    <GameLiveGamePage key={userId} host={recapHost} gameId={gameId} TableAppearance={TableAppearance} />
    {board !== null && <Recap gameId={gameId} onClose={() => setBoard(null)} finalBoard={board} beforeLoad={() => saves.current} />}
  </>;
}

export function LiveGameStarting({ launch }: { launch: Parameters<typeof GameLiveGameStarting>[0]["launch"] }) {
  const { userId, host } = useHostedGameHost();
  return <TableAppearance><GameLiveGameStarting key={`${userId ?? ""}:${launch.id}`} launch={launch} host={host}
    onBack={cancelStartingLaunch} onConflict={finishStartingLaunchOnConflict} /></TableAppearance>;
}
