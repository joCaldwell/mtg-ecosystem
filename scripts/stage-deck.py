#!/usr/bin/env python3
"""Compile the registered R7 bundle and stage a four-seat mirror of one deck.

  stage-deck.py SIM OUTPUT (--deck NAME | --decklist FILE) [--decks FILE] [--archive R7.jsonl]

SIM admits the four rosters through its dynamic headless pod template. A deck
snapshot or decklist provides Oracle IDs, quantities and commander roles.
OUTPUT is new and holds the frozen bulk bundle, the pod input and its pins.
"""
import argparse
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

ROOT = Path(__file__).resolve().parents[1]
INPUTS = ROOT / "packages/game-engine/tests/fixtures/compile-inputs-grammar-batch-r7-2.json"


def read(path):
    return json.loads(Path(path).read_bytes())


def write(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n")


def shared_generated(name):
    """This checkout's generated/ input, else the primary checkout's."""
    local = ROOT / "generated" / name
    if local.exists():
        return local
    common = subprocess.run(["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], cwd=ROOT,
                            capture_output=True, text=True).stdout.strip()
    return Path(common).parent / "generated" / name if common else local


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
    pins = read(INPUTS)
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
        source = INPUTS.parent / pins[role]["path"]
        if not source.is_file():
            source = shared_generated(source.name)
        pins[role]["path"] = os.path.relpath(source.resolve(), scratch)
    header = INPUTS.parent / pins["r6"]["archiveManifest"]
    pins["r6"]["archiveManifest"] = os.path.relpath(header.resolve(), scratch)
    inputs = scratch / INPUTS.name
    write(inputs, pins)
    return inputs, cache


def native(binary, *args):
    result = subprocess.run([binary, *args], check=True, stdout=subprocess.PIPE)
    return json.loads(result.stdout)


def stage(binary, output, deck, archive):
    output = new_output(output)
    name = slug(deck["name"])
    seed_domain = f"commander-deck-{name}-v1"
    roster = [{"oracle_id": card["oracle_id"], "quantity": card["quantity"],
               "role": "commander" if card.get("is_commander") is True else "main"} for card in deck["cards"]]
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
        admission = native(binary, "pod-match", "--bulk-artifact", bundle, "--manifest-sha", pin,
                           "--pod-decks", decks, "admit", seed_domain)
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
    parser.add_argument("--decks", type=Path, default=shared_generated("phase1-target-decks.json"))
    parser.add_argument("--archive", type=Path, default=shared_generated(read(INPUTS)["archive"]["file"]))
    args = parser.parse_args(argv)
    try:
        seed_domain = stage(args.binary.resolve(strict=True), args.output, select_deck(args),
                            args.archive.resolve(strict=True))
    except (KeyError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"stage-deck: {error}")
    print(seed_domain)


if __name__ == "__main__":
    main()
