#!/usr/bin/env bash
# Stage a deck from the registered R7 bundle and play/replay one seeded
# headless four-seat match from the committed HEAD:
#
#   scripts/play-deck.sh "Jo's Cascade" [SEED] [--decks FILE] [--archive R7.jsonl]
#   scripts/play-deck.sh --decklist deck.json [SEED] [--archive R7.jsonl]
#
# A detached checkout of HEAD under the printed evidence directory runs its own
# scripts/stage-deck.py and builds release mtg-sim: nothing from the invoking
# checkout's working tree enters the evidence except the resolved archive and
# deck inputs. The one build holds the checkout's target lock through the
# cache check, Cargo and executable copy. The same binary stages the bulk pod,
# runs it with a live journal and verifies both the game and journal.
set -euo pipefail
if [[ $# -lt 1 ]]; then
    echo "Usage: $0 DECK|--decklist FILE [SEED] [--decks FILE] [--archive R7.jsonl]" >&2
    exit 2
fi
root=$(git rev-parse --show-toplevel)
# Default inputs: this checkout's generated/ file, else the primary checkout's.
shared() {
    if [[ -e "$root/generated/$1" ]]; then
        echo "$root/generated/$1"
    else
        echo "$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/generated/$1"
    fi
}
decks=$(shared phase1-target-decks.json)
archive=$(shared oracle-ast-r7-grammar-b1-candidate.jsonl)
if [[ $1 == --decklist ]]; then
    select=(--decklist "$(realpath -e "$2")")
    shift 2
else
    select=(--deck "$1")
    shift
fi
seed=0
if [[ $# -gt 0 && $1 =~ ^[0-9]+$ ]]; then
    seed=$1
    shift
fi
while [[ $# -gt 0 ]]; do
    case $1 in
        --decks) decks=$2; shift 2 ;;
        --archive) archive=$2; shift 2 ;;
        *) echo "Unknown option $1" >&2; exit 2 ;;
    esac
done
# Resolve every external input before leaving the invoking checkout.
archive=$(realpath -e "$archive")
inputs=(--archive "$archive")
if [[ ${select[0]} == --deck ]]; then
    inputs+=(--decks "$(realpath -e "$decks")")
fi
cd "$root"
mkdir -p generated
run=$(mktemp -d "$root/generated/deck-play.XXXXXXXX")
echo "Evidence: $run" >&2
git worktree add --detach "$run/source" HEAD >&2
cd "$run/source"
# The detached checkout builds in its own target: never the invoking checkout's
# (engine-env/npm export CARGO_TARGET_DIR), whose gate cache it would grow or evict.
CARGO_TARGET_DIR="$run/source/target/engine"
export CARGO_TARGET_DIR
lock=$(sh scripts/engine-env.sh python3 -B scripts/engine-cache.py lock)
mkdir -p "$(dirname -- "$lock")"
(
    flock -x 9
    MTG_ENGINE_LOCK_FD=9 sh scripts/engine-env.sh python3 -B scripts/engine-cache.py check > "$run/sim-build-cache.json"
    sh scripts/engine-env.sh cargo build --locked --release -p mtg-sim --message-format=json > "$run/sim-build.jsonl"
    executable=$(jq -rs '[.[] | select(.reason=="compiler-artifact" and .target.name=="mtg-sim" and .executable!=null) | .executable] | last // error("missing sim executable")' "$run/sim-build.jsonl")
    cp "$executable" "$run/mtg-sim"
) 9>>"$lock"
stage="$run/stage"
seed_domain=$(python3 -B scripts/stage-deck.py "$run/mtg-sim" "$stage" "${select[@]}" "${inputs[@]}")
pin=$(jq -er '.admission.bulk_manifest_sha256' "$stage/producer.json")
pod=("$run/mtg-sim" pod-match --bulk-artifact "$stage/bulk" --manifest-sha "$pin" --pod-decks "$stage/pod-decks.json")
# Live journals (accepted inputs, the only record of an interrupted match) land
# in $run/live-journals, outside the disposable detached checkout.
"${pod[@]}" game "$seed_domain" "$seed" --journal-dir "$run/live-journals" > "$run/game.json"
jq -e '.outcome=="finished" or .outcome=="draw"' "$run/game.json" >/dev/null
"${pod[@]}" replay "$run/game.json" > "$run/replay.json"
jq -e --slurpfile game "$run/game.json" '.status=="match_replay_verified" and .state_sha256==$game[0].final_state_sha256' "$run/replay.json"
"${pod[@]}" replay-live "$run/live-journals"/run-*.jsonl > "$run/live-replay.json"
jq -e --slurpfile game "$run/game.json" '
    .status == "live_journal_footer_verified" and .outcome_verification == "rules_terminal"
    and .state_sha256 == $game[0].final_state_sha256 and .accepted_inputs == $game[0].decisions
' "$run/live-replay.json" >/dev/null
echo "Verified $seed_domain seed $seed: $run" >&2
