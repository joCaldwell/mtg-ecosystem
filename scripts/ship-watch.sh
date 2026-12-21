#!/bin/sh
# Release the self-hosted server when origin's `ship` branch moves
# (docs/self-hosted-server.md). Run by scripts/systemd timers from the
# runner worktree; never on CI (the build needs local inputs and the Railway key).
#
#   sh scripts/ship-watch.sh            # ship-watch.timer, every 2 minutes
#   sh scripts/ship-watch.sh --nightly  # ship-advance.timer, 21:00: fast-forward ship to origin/main first
#
# Holds the same flock as `server-release.mjs ship`. A failed or skipped commit
# is recorded in ship-last and not retried until `ship` moves again.
set -eu
state=$HOME/.local/share/mtg-ecosystem/agent-state/coordinator
runner=$state/ship-runner
lock=$state/ship.lock
mkdir -p "$state"
if [ -z "${MTG_SHIP_LOCKED:-}" ]; then
    # -o: the ship's children never inherit the lock. The nightly advance waits
    # for a running watch or ship instead of being skipped.
    wait=-n; [ "${1:-}" != --nightly ] || wait='-w 7200'
    # shellcheck disable=SC2086
    MTG_SHIP_LOCKED=1 exec flock $wait -o -E 0 "$lock" sh "$0" "$@"
fi

# Everything runs inside main so checking out another script version mid-run is safe.
main() {
    cd "$runner"
    approval_files=":(exclude)packages/game/server/release.json :(exclude)packages/game/web/src/session/qualification.ts"
    summary() { printf '%s %s %s\n' "$(date -Is)" "$1" "$2" >>"$state/ships.log"; }
    notify() { notify-send -a 'Multiverse ship' "$1" "$2" 2>/dev/null || true; }
    ship=$(git ls-remote origin refs/heads/ship | cut -f1)
    git fetch --quiet origin main release ${ship:+ship}
    built=$(git show origin/release:packages/game/server/release.json | sed -n 's/^ *"build": *"\([0-9a-f]*\)".*/\1/p')
    # Changes outside the approval files since the released build (unquoted: one pathspec each).
    # shellcheck disable=SC2086
    changed() { ! git diff --quiet "$built" "$1" -- . $approval_files; }

    if [ "${1:-}" = --nightly ]; then
        head=$(git rev-parse origin/main)
        if { [ -n "$ship" ] && git merge-base --is-ancestor "$head" "$ship"; } || ! changed "$head"; then
            summary "$(printf %.12s "$head")" 'advance: nothing new on main'
        elif git push --quiet origin "$head:refs/heads/ship"; then # creates ship if missing; never forces
            summary "$(printf %.12s "$head")" 'advance: ship fast-forwarded to origin/main'
            ship=$head
        else
            summary "$(printf %.12s "$head")" 'advance: fast-forward refused; ship left alone'
        fi
    fi

    [ -n "$ship" ] && [ "$ship" != "$built" ] || return 0
    [ "$(cat "$state/ship-last" 2>/dev/null)" != "$ship" ] || return 0
    printf '%s\n' "$ship" >"$state/ship-last"
    short=$(printf %.12s "$ship")
    if ! changed "$ship"; then
        summary "$short" "skipped: no changes since $(printf %.12s "$built")"
        return 0
    fi
    log=$state/ship-$(printf %.9s "$ship").log
    started=$(date +%s)
    if ! git checkout --quiet --force --detach "$ship" >>"$log" 2>&1 ||
        ! sh scripts/engine-env.sh node scripts/server-release.mjs ship --commit "$ship" >>"$log" 2>&1; then
        summary "$short" "FAILED after $(($(date +%s) - started))s ($log)"
        notify "Ship $short failed" "$log"
        return 0
    fi
    if npm run engine:bin-fill -- --commit "$ship" >>"$log" 2>&1; then fill=ok; else fill=FAILED; fi
    summary "$short" "shipped in $(($(date +%s) - started))s; bin-fill $fill ($log)"
    notify "Shipped server-$short" "bin-fill $fill"
}
main "$@"; exit $?
