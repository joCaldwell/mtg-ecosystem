#!/usr/bin/env python3
"""Compile the registered R7 bundle and stage a four-seat mirror of one deck.

  stage-deck.py SIM OUTPUT (--deck NAME | --decklist FILE) [--decks FILE] [--archive R7.jsonl]

SIM admits the four rosters through its dynamic headless pod template. A deck
has a name and a cards array. Each card has oracle_id, quantity, a boolean
is_commander and an optional display name. At least one card is a commander.
OUTPUT is new and holds the frozen bulk bundle, the pod input and its pins.
If the pod rejects the deck, read OUTPUT.gaps.json for its issues and the
matching compile outcomes. Stderr names the report, including on a retry.
"""
import argparse
from collections import defaultdict
import ctypes
import errno
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from inputs import TARGET_DECKS, current_archive, current_compile_inputs, input_path


def read(path):
    return json.loads(Path(path).read_bytes())


def write(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n")


def slug(name):
    value = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")
    if not value:
        raise ValueError(f"deck name {name!r} has no slug")
    return value


def select_deck(args):
    if args.decklist:
        return read(args.decklist)
    decks = read(args.decks)["decks"]
    matches = [d for d in decks if args.deck in (d["name"], slug(d["name"]), str(d.get("id")))]
    if len(matches) != 1:
        names = ", ".join(repr(d["name"]) for d in decks)
        raise ValueError(f"expected one deck named {args.deck!r}; available: {names}")
    return matches[0]


def validate_deck(deck):
    if not isinstance(deck, dict) or not isinstance(deck.get("name"), str):
        raise ValueError("decklist requires a string name")
    cards = deck.get("cards")
    if not isinstance(cards, list):
        raise ValueError("decklist requires a cards array")
    for index, card in enumerate(cards):
        field = f"decklist cards[{index}]"
        if not isinstance(card, dict):
            raise ValueError(f"{field} must be an object")
        unknown = card.keys() - {"oracle_id", "quantity", "is_commander", "name"}
        if unknown:
            raise ValueError(f"{field} has unknown key {min(unknown)!r}")
        if not isinstance(card.get("oracle_id"), str):
            raise ValueError(f"{field} requires a string 'oracle_id'")
        if type(card.get("quantity")) is not int:
            raise ValueError(f"{field} requires an integer 'quantity'")
        if not isinstance(card.get("is_commander"), bool):
            raise ValueError(f"{field} requires a boolean 'is_commander'")
        if card.get("name") is not None and not isinstance(card["name"], str):
            raise ValueError(f"{field} requires a string or null 'name'")
    if not any(card["is_commander"] for card in cards):
        raise ValueError("decklist has no commander (at least one 'is_commander' must be true)")


def publish(stage, output):
    """Linux renameat2(2) with RENAME_NOREPLACE: never replaces anything at OUTPUT."""
    rename = ctypes.CDLL(None, use_errno=True).renameat2
    rename.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
    at_fdcwd, rename_noreplace = -100, 1
    if rename(at_fdcwd, os.fsencode(stage), at_fdcwd, os.fsencode(output), rename_noreplace):
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), str(output))


def new_output(path):
    """OUTPUT with only its parent resolved. Even a dangling symlink at OUTPUT rejects."""
    output = path.parent.resolve() / path.name
    if os.path.lexists(output):
        raise ValueError(f"{output} already exists")
    return output


def frozen_inputs(scratch, archive):
    current = current_compile_inputs()
    pins = read(current)
    archive_name = pins["archive"]["file"]
    if not archive.is_file() or archive.stat().st_size != pins["archive"]["bytes"]:
        raise ValueError(f"{archive} is not the registered R7 archive size")
    cache = archive.parent
    if archive.name != archive_name:
        cache = scratch / "cache"
        cache.mkdir()
        try:
            os.link(archive, cache / archive_name)
        except OSError as error:
            if error.errno != errno.EXDEV:
                raise
            shutil.copyfile(archive, cache / archive_name)

    # Relocate only the files read by the native cached compile. The manifest's
    # logical pins remain identical. No archive records enter Python.
    for role in ("oracle", "paperEvidence"):
        source = input_path(Path(pins[role]["path"]).name)
        pins[role]["path"] = os.path.relpath(source, scratch)
    header = current.parent / pins["r6"]["archiveManifest"]
    pins["r6"]["archiveManifest"] = os.path.relpath(header.resolve(), scratch)
    inputs = scratch / current.name
    write(inputs, pins)
    return inputs, cache


def native(binary, *args, capture_stderr=False):
    result = subprocess.run([binary, *args], check=True, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE if capture_stderr else None)
    if result.stderr:
        print(result.stderr.decode(errors="replace"), end="", file=sys.stderr)
    return json.loads(result.stdout)


def deck_gaps(stderr):
    # Rust's main prints the serialized admission error inside a debug string.
    # Rust uses \u{...} for some Unicode characters that JSON escapes differently.
    line = stderr.strip().rpartition(b"\n")[2]
    if not line.startswith(b"Error: "):
        return None
    payload = re.sub(rb'\\\\|\\u\{([0-9a-f]+)\}', lambda m: (
        json.dumps(chr(int(m[1], 16)))[1:-1].encode() if m[1] else m[0]
    ), line.removeprefix(b"Error: "))
    try:
        error = json.loads(json.loads(payload))
    except (ValueError, TypeError):
        return None
    if isinstance(error, dict) and error.get("reason") == "deck_gaps":
        return error
    return None


def publish_gaps(error, bundle, output, deck_name, pin, scratch):
    gaps_by_id = defaultdict(list)
    for deck in error["decks"]:
        for gap in deck["card_gaps"]:
            gap["outcome"] = None
            # An invalid ID can be truncated to a valid ID in native diagnostics.
            if not any(issue["code"] == "invalid_oracle_id" for issue in gap["issues"]):
                gaps_by_id[gap["oracle_id"]].append(gap)
    if gaps_by_id:
        with (bundle / "outcomes.jsonl").open("rb") as records:
            for line in records:
                outcome = json.loads(line)
                for gap in gaps_by_id.get(outcome["oracle_id"], ()):
                    gap["outcome"] = outcome

    staged = scratch / "gaps.json"
    write(staged, {**error, "deck": deck_name, "bulk_manifest_sha256": pin})
    report = output.with_name(f"{output.name}.gaps.json")
    try:
        publish(staged, report)
    except FileExistsError:
        report = output.with_name(f"{output.name}.{scratch.name}.gaps.json")
        publish(staged, report)
    return report


def stage(binary, output, deck, archive):
    validate_deck(deck)
    output = new_output(output)
    name = slug(deck["name"])
    seed_domain = f"commander-deck-{name}-v1"
    roster = [{"oracle_id": card["oracle_id"], "quantity": card["quantity"],
               "role": "commander" if card["is_commander"] else "main"} for card in deck["cards"]]
    labels = {card["oracle_id"]: card["name"] for card in deck["cards"] if card.get("name") is not None}
    producer = hashlib.sha256(binary.read_bytes()).hexdigest()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        scratch = Path(temp)
        inputs, cache = frozen_inputs(scratch, archive)
        out = scratch / "stage"
        out.mkdir()
        bundle = out / "bulk"
        report = native(binary, "catalog", "compile", "--inputs", inputs, "--cache", cache, "--out", bundle)
        pin = report["compile_manifest"]["files"]["manifest.json"]["sha256"]
        decks = out / "pod-decks.json"
        write(decks, {"decks": [roster] * 4})
        try:
            admission = native(binary, "pod-match", "--bulk-artifact", bundle, "--manifest-sha", pin,
                               "--pod-decks", decks, "admit", seed_domain, capture_stderr=True)
        except subprocess.CalledProcessError as error:
            if error.stderr:
                print(error.stderr.decode(errors="replace"), end="", file=sys.stderr)
                try:
                    gaps = deck_gaps(error.stderr)
                    if gaps is not None:
                        path = publish_gaps(gaps, bundle, output, deck["name"], pin, scratch)
                        print(f"stage-deck: admission gaps written to {path}", file=sys.stderr)
                except (KeyError, TypeError, ValueError, OSError) as failure:
                    print(f"stage-deck: could not write admission gaps: {failure}", file=sys.stderr)
            raise
        if labels:
            for row in read(bundle / "index.json")["rows"]:
                label = labels.get(row["oracle_id"])
                if label is not None and label != row["facts"]["name"]:
                    raise ValueError(f"decklist name {label!r} differs from archived {row['facts']['name']!r}")
        if hashlib.sha256(binary.read_bytes()).hexdigest() != producer:
            raise ValueError("simulator producer changed during staging")
        write(out / "producer.json", {"binary_sha256": producer, "deck": deck["name"], "seed_domain": seed_domain,
                                      "compile_manifest_sha256": report["compile_manifest_sha256"],
                                      "admission": admission})
        publish(out, output)
    return seed_domain


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path, help="release mtg-sim built from this checkout")
    parser.add_argument("output", type=Path)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--deck", help="deck name, slug or id in --decks")
    choice.add_argument("--decklist", type=Path, help="decklist JSON in the target-deck shape")
    parser.add_argument("--decks", type=Path, default=TARGET_DECKS)
    parser.add_argument("--archive", type=Path)
    args = parser.parse_args(argv)
    try:
        seed_domain = stage(args.binary.resolve(strict=True), args.output, select_deck(args),
                            args.archive.resolve(strict=True) if args.archive else current_archive())
    except (KeyError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"stage-deck: {error}")
    print(seed_domain)


if __name__ == "__main__":
    main()
