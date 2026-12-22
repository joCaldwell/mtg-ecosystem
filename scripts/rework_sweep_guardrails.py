"""Read-only Rust source metrics for the rework sweep.

The counts measure declarations and legacy routing sites, not semantic
equivalence. Keep names in the receipt so a change can be reviewed in source.
"""
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re


def binder_guardrails(archive):
    """Count the retired binder's fields on the measured archive's rows."""
    fields = set()
    with archive.open('rb') as stream:
        next(stream)  # Verified archive header.
        for line in stream:
            fields.update(json.loads(line).keys() & {'binding', 'bindingSha256', 'resolution', 'resolutionSha256'})
    return {'binder_fields': {'count': len(fields), 'names': sorted(fields)}}


def retired_cut_references(crates, sources, literals):
    """Track retired archive paths and readers through the fixture migration."""
    crates = Path(crates)
    legacy_symbols = re.compile(
        r'\b(?:ArchiveCut::R[456]|CardInput::R5|R5_MANIFEST|R6Pins|(?:frozen::)?read_r[56])\b'
    )
    legacy_paths = re.compile(
        r'phase1-r[56](?:/[^"\s,]+|[-.][^"\s,]*)?'
        r'|archive-manifest-r[56]-[^"\s,]+'
        r'|(?:expected-|catalogs/)?[\w-]+-r[56](?:-ir)?(?:\.json|\.sha256)?'
    )
    rust = dict(sources)
    strings = dict(literals)
    for path in sorted(crates.glob('*')):
        extra = [path / 'build.rs']
        for directory in ('tests', 'examples', 'benches'):
            extra.extend((path / directory).rglob('*.rs'))
        for source in sorted(extra):
            if source.is_file():
                name = source.relative_to(crates).as_posix()
                rust[name], strings[name], _ = rust_source(source.read_text())
    names = []
    for name, code in sorted(rust.items()):
        names.extend(f'{name}:{match.group()}' for match in legacy_symbols.finditer(code))
        for match in re.finditer(r'\benum\s+ArchiveCut\b', code):
            names.extend(f'{name}:enum ArchiveCut::{member}'
                         for member, _, _ in variants(body(code, match.end()))
                         if member in ('R4', 'R5', 'R6'))
        for _, literal in strings.get(name, []):
            names.extend(f'{name}:{match.group()}' for match in legacy_paths.finditer(literal))
    fixtures = crates.parent / 'tests/fixtures'
    registry = fixtures / 'accepted-archives.json'
    if registry.exists():
        names.extend(f'accepted-archives.json:{row["manifest_file"]}'
                     for row in json.loads(registry.read_text()) if row.get('cut') in ('r4', 'r5', 'r6'))
    if fixtures.exists():
        names.extend(sorted(
            path.relative_to(fixtures).as_posix()
            for path in fixtures.rglob('*')
            if path.is_file() and (
                re.search(r'(^|-)r4(-|\.|$)', path.name)
                or (path.parent not in (fixtures / 'catalogs', fixtures / 'profiles')
                    and legacy_paths.search(path.relative_to(fixtures).as_posix()))
            )
        ))
        for directory in ('catalogs', 'profiles'):
            for path in sorted((fixtures / directory).glob('*.json')):
                name = path.relative_to(fixtures).as_posix()
                if legacy_paths.search(name):
                    names.append(name)
                names.extend(f'{name}:{match.group()}' for match in legacy_paths.finditer(path.read_text()))
    legacy_routes = (r'\b(?:ArchiveEvidence::verify_fixture'
                     r'|CardInput::(?:frozen_)?fixture'
                     r'|lower_frozen_fixture|compile_frozen_witness)\b')
    path = 'compiler/src/lib.rs'
    code = sources.get(path, '')
    if entry := re.search(r'\bpub fn compile\s*\(', code):
        names.extend(f'{path}:compile:{match.group()}' for match in
                     re.finditer(legacy_routes, body(code, entry.end())))
    for path in ('sim/src/main.rs', 'sim/src/cli.rs'):
        code = sources.get(path, '')
        names.extend(f'{path}:{match.group()}' for match in
                     re.finditer(legacy_routes + r'|\bembedded_catalog\b', code))
    for path in ('compiler/src/ingest/r6.rs', 'compiler/src/ingest/schema5.rs'):
        code = sources.get(path, '')
        if row := re.search(r'\bstruct Schema5Record\b', code):
            names.extend(f'{path}:Schema5Record::{match[1]}' for match in re.finditer(
                r'\b(binding|binding_sha256|resolution|resolution_sha256)\s*:',
                body(code, row.end())))
    path = 'contracts/src/archives.rs'
    code = sources.get(path, '')
    if header := re.search(r'\bfn validate_header\s*\(', code):
        opening = code.index('{', header.end())
        closing = opening + len(body(code, header.end())) + 1
        names.extend(f'{path}:validate_header:{literal[1:-1]}'
                     for offset, literal in literals.get(path, []) if opening < offset < closing
                     and literal in ('"bindingSummary"', '"resolutionSummary"'))
    return {'count': len(names), 'names': names}


OLD_CUT_ROUTES = (r'\b(?:ArchiveCut::R[456]|ArchiveEvidence|CardInput::(?:R5|frozen_fixture|fixture)'
                  r'|frozen::\w+|read_r[456]|frozen_schema5_reader|verify_(?:pinned_)?fixture'
                  r'|lower_frozen_fixture|compile_frozen_witness|is_schema5)\b')


def old_cut_whole_archive_sites(crates, sources):
    """Count old-cut routes reachable from whole-archive compile, bulk and coverage.

    Those paths read an archive only through the ingest fence
    (`current_cut`, `current_manifest`, `CurrentEvidence`), which admits the
    current cut alone. Count frozen-cut names in their production code and
    the `composition_gaps` example, in the fence and the evidence and row
    methods it reaches, and every live script that still defaults to the R5
    archive. Frozen tools (`catalog verify`/`extract`, single-row witnesses)
    keep their cuts outside this set.
    """
    def production(code):
        for gate in re.finditer(r'#\[cfg\(test\)\]\s*mod\s+\w+\s*\{', code):
            end = gate.end() + len(body(code, gate.end() - 1))
            code = code[:gate.start()] + ' ' * (end - gate.start()) + code[end:]
        return code

    # Whole-archive code may not open the registry itself; the fence does.
    bypass = OLD_CUT_ROUTES + r'|\baccepted_manifest\b'
    names = []
    for path in ('compiler/src/compile.rs', 'compiler/src/bulk.rs', 'compiler/src/coverage.rs'):
        names.extend(f'{path}:{match.group()}'
                     for match in re.finditer(bypass, production(sources.get(path, ''))))
    example = Path(crates) / 'compiler/examples/composition_gaps.rs'
    if example.exists():
        code, _, _ = rust_source(example.read_text())
        names.extend(f'compiler/examples/composition_gaps.rs:{match.group()}'
                     for match in re.finditer(bypass, code))
    fence = (r'\bfn\s+(current_cut|current_manifest|verify_schema5_row)\b'
             r'|\bimpl\b[^{;]*?\b(CurrentEvidence|Schema5Evidence|VerifiedRow)\b[^{;]*\{')
    for path in ('compiler/src/ingest/r6.rs', 'compiler/src/ingest/schema5.rs'):
        code = sources.get(path, '')
        for item in re.finditer(fence, code):
            names.extend(f'{path}:{item[1] or item[2]}:{match.group()}'
                         for match in re.finditer(OLD_CUT_ROUTES, body(code, item.start())))
    root = Path(crates).resolve().parents
    scripts = root[2] / 'scripts' if len(root) > 2 else None
    if scripts and scripts.is_dir():
        for script in sorted(scripts.iterdir()):
            if (script.suffix not in ('.py', '.sh', '.ts') or script.name.startswith('test-')
                    or script.name.endswith('.test.ts')):
                continue
            for number, line in enumerate(script.read_text().splitlines(), 1):
                if re.search(r'oracle-ast-phase1-r5\.jsonl', line) and re.search(
                        r'\bdefault\s*=|^\s*(?:export\s+)?\w+=|^\s*[A-Z_]+\s*=', line):
                    names.append(f'scripts/{script.name}:{number}')
    return {'count': len(names), 'names': names}


# Ignore comments and literal contents when looking for Rust declarations and braces.
LEXICAL_NOISE = re.compile(
    r'(?P<comment>//[^\n]*|/\*)|(?P<raw>(?:br|cr|r)(?P<hashes>\#*)".*?"(?P=hashes))'
    r'|(?P<string>"(?:\\.|[^"\\])*")|(?P<char>\'(?:\\.|[^\'\\\n])\')', re.S,
)
BUILTIN_PERMIT = re.compile(r'/// Non-decomposable \(CR \d+\.\d+[a-z]?\): \S.*')


def rust_source(text):
    """Mask comments and literals without moving source offsets."""
    code = []
    strings = []
    permits = []
    cursor = 0
    while match := LEXICAL_NOISE.search(text, cursor):
        code.append(text[cursor:match.start()])
        end = match.end()
        if match['comment'] == '/*':
            depth = 1
            while depth:
                marker = re.search(r'/\*|\*/', text[end:])
                if not marker:
                    raise ValueError('unterminated Rust block comment')
                depth += 1 if marker[0] == '/*' else -1
                end += marker.end()
        if match['raw'] or match['string']:
            strings.append((match.start(), match[0]))
        if match['comment'] and BUILTIN_PERMIT.fullmatch(match['comment']):
            permits.append(match.start())
        code.append(re.sub(r'[^\n]', ' ', text[match.start():end]))
        cursor = end
    code.append(text[cursor:])
    return ''.join(code), strings, permits


def body(source, start):
    """Return the contents of a brace-delimited body after a declaration."""
    opening = source.index('{', start)
    depth = 0
    for delimiter in re.finditer(r'[{}]', source[opening:]):
        depth += 1 if delimiter[0] == '{' else -1
        if depth == 0:
            return source[opening + 1:opening + delimiter.start()]
    raise ValueError('unterminated Rust body')


def variants(contents):
    """Read each enum member's identifier and the range that precedes it."""
    start = depth = 0
    for token in re.finditer(r'[][(){},]', contents + ','):
        if token[0] == ',' and depth == 0:
            member = contents[start:token.start()]
            if match := re.match(r'\s*(?:#\[[^\]]*\]\s*)*(\w+)', member):
                yield match[1], start, start + match.start(1)
            start = token.end()
        elif token[0] in '[({':
            depth += 1
        elif token[0] in '])}':
            depth -= 1


def one_enum(enums, name, optional=False):
    matches = enums[name]
    if optional and not matches:
        return []
    if len(matches) != 1:
        raise ValueError(f'expected one {name} enum, found {len(matches)}')
    return matches[0][1]


# Guardrail rows (mechanic-named and single-producer) cover these enums. The
# review-diff variant listing covers every compiler-constructed contracts enum
# instead; see kir_variant_inventory.
KIR_VARIANT_ENUMS = ('Verb', 'Node', 'StaticEffect', 'StaticRule', 'Atom', 'Destination',
                     'EventPattern', 'Payment', 'Amount', 'SetExpr', 'Ref', 'Cond', 'Until',
                     'InstallableRule', 'ReplacedEvent', 'EventChange', 'ReplacementUses')
SINGLE_PRODUCER_ENUMS = (*KIR_VARIANT_ENUMS, 'QuantityModification')


def kir_variant_inventory(sources):
    """Variants of each contracts-crate enum (the compiler's output vocabulary, KIR
    under contracts/src/kir/ and its carriers such as ActivationKeyword) whose
    `Enum::Variant` paths appear in compiler/src/. Same-named enums merge."""
    declared = defaultdict(set)
    for name, code in sources.items():
        if name.startswith('contracts/src/'):
            for match in re.finditer(r'\benum\s+(\w+)', code):
                declared[match[1]].update(member for member, _, _ in variants(body(code, match.end())))
    compiler = '\n'.join(code for name, code in sources.items() if name.startswith('compiler/src/'))
    constructed = set(re.findall(r'\b(' + '|'.join(declared) + r')::[A-Z]', compiler)) if declared else set()
    return {enum: sorted(declared[enum]) for enum in sorted(constructed)}


def single_producer_kir_variants(sources, groups):
    """Report source construction sites, excluding Rust patterns and test modules.

    Count compiler sources and shared IR constructors in contracts/src/builders.rs.
    This source inventory does not follow aliases, macro expansion or calls.
    """
    constructors = defaultdict(list)
    variants = {enum: set(groups.get(enum, ())) for enum in SINGLE_PRODUCER_ENUMS}
    pattern = re.compile(r'\b(' + '|'.join(SINGLE_PRODUCER_ENUMS) + r')::([A-Z]\w*)\b')
    delimiters = re.compile(r'\blet\b|\bmatches!|=>|(?<![=!<>])=(?!=)|[;{}()[\],]')
    for path, code in sources.items():
        if ((not path.startswith('compiler/src/') and path != 'contracts/src/builders.rs')
                or '/tests/' in path
                or path.endswith(('/tests.rs', '_tests.rs'))):
            continue
        test_modules = re.finditer(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', code)
        excluded = [(match.start(), match.end() + len(body(code, match.start())) + 1)
                    for match in test_modules]
        scopes = [[]]
        # A block that directly follows an arm arrow is that arm's body. Its
        # closing brace ends the arm, so the next pattern starts after it.
        arm_bodies = set()
        # Every delimiter level is walked once. Once an arm arrow or a let
        # assignment is reached, the preceding span was a pattern.
        for token in delimiters.finditer(code):
            glyph = token[0]
            scope = scopes[-1]
            if glyph in ('{', '(', '['):
                previous = scope[-1] if scope else None
                if (glyph == '{' and previous and previous[0] == '=>'
                        and not code[previous[1] + 2:token.start()].strip()):
                    arm_bodies.add(token.start())
                # A matches! argument scope carries a distinct marker so a bare
                # matches! token that opens a block is not mistaken for one.
                scopes.append([(glyph, token.start()),
                               ('matches-args', token.end())] if previous and previous[0] == 'matches!'
                              else [(glyph, token.start())])
            elif glyph in ('}', ')', ']') and len(scopes) > 1:
                if len(scope) > 1 and scope[1][0] == 'matches-args' and scope[1][1] != scope[0][1] + 1:
                    excluded.append((scope[1][1], token.start()))
                scopes.pop()
                if glyph == '}' and scope[0][1] in arm_bodies:
                    scopes[-1].append((glyph, token.start()))
            elif glyph == ',' and len(scope) > 1 and scope[1][0] == 'matches-args':
                if scope[1][1] == scope[0][1] + 1:
                    scope[1] = ('matches-args', token.end())
            elif glyph == '=>':
                excluded.append((scope[-1][1] + 1 if scope else 0, token.start()))
                scope.append((glyph, token.start()))
            elif glyph == '=' and scope and scope[-1][0] == 'let':
                excluded.append((scope[-1][1] + 3, token.start()))
                scope.append((glyph, token.start()))
            else:
                scope.append((glyph, token.start()))
        for match in pattern.finditer(code):
            enum, variant = match.groups()
            if variant in variants[enum] and not any(a <= match.start() < b for a, b in excluded):
                line = code.count('\n', 0, match.start()) + 1
                constructors[match.group()].append(f'{path}:{line}')
    return {name: sites[0] for name, sites in sorted(constructors.items()) if len(sites) == 1}


RUNTIME_BRIDGES = {
    'flat_commit_trace': re.compile(
        r'\bEvent::(?:Committed|ObjectLeftGame)\b|\.\s*events\(\)|\bfn events\('
        r'|\btrace(?:\(\))?\s*\.\s*events\b|\bevents:\s*History<Event>'
    ),
    'move_witness': re.compile(r'\.movement\(\)|\bTriggerEventWitness::Moved\b'),
    'observed_object_capture': re.compile(
        r'\b(?:ObservedObject|binds_legacy_observed_object)\b|\.observed_object\('
    ),
    # CR 608.2d: one random authority for public pools (`Choose` by
    # `ChoiceBy::Random`); the retired search-side sampler stays gone.
    'random_selection_cursor': re.compile(
        r'\brandom_discard_step\b|\brandom_search_spec\b|\bframe\.random_discard\b'
        r'|\bSampleCards\b|\bsampled_cards\b'
    ),
    'scenario_library_fallback': re.compile(r'if let Some\(libraries\) = &self\.initial\.libraries'),
    'synthetic_leaf_program': re.compile(r'\b(?:LeafProgram|begin_kernel_leaf|rebuild_kernel_leaf)\b'),
    'replacement_order_error_text': re.compile(r'\b(?:ORDER_MARK|requested_order)\b'),
}

_CLOSED_GROUP_NODES = re.compile(
    r'\b(?:TapTargets|RemoveTargets|SacrificeForTappedReturn|TappedReturnPayment)\b'
)

# This inventory includes the event-bound comparison and commander test,
# which can also use predicates and quantification. SacrificeCreature was
# already folded into Payment::Sacrifice at the starting ref.
CLOSED_KIR_VOCABULARY = {
    'Cond': {'OpponentControlsMore', 'EventOpponentControlsMore',
             'ControllerCreatureTotalPower', 'ControlledSinceLastUpkeep',
             'ControlsOwnCommander'},
    'Payment': {'SacrificeCreature', 'DiscardArtifact'},
}


def closed_kir_vocabulary(enums):
    names = sorted(f'{enum}::{name}' for enum, closed in CLOSED_KIR_VOCABULARY.items()
                   for name in one_enum(enums, enum, optional=True) if name in closed)
    return {'count': len(names), 'names': names}


def direct_kernel_routes(dispatch):
    """Detect the direct form of the constructor/recognizer destroy route."""
    helpers = sorted(set(re.findall(
        r'\.\s*(optional_target_destroy|target_destroy)\s*\(\s*\)', dispatch)))
    return {'count': len(helpers), 'recognizers': helpers}


def closed_group_sites(sources):
    """Count source lines naming the closed target and payment routes."""
    sites = {
        f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
        for name, code in sources.items()
        if name.startswith(('contracts/src/', 'compiler/src/', 'core/src/'))
        for match in _CLOSED_GROUP_NODES.finditer(code)
    }
    return {'count': len(sites), 'sites': sorted(sites)}


def runtime_bridge_sites(crates, sources, strings):
    """List source and witness lines using inventoried runtime bridges."""
    sites = {family: set() for family in RUNTIME_BRIDGES}
    for crate in ('core', 'sim', 'witness'):
        for path in sorted((crates / crate).rglob('*.rs')):
            if path.relative_to(crates / crate).parts[0] not in ('src', 'tests'):
                continue
            name = path.relative_to(crates).as_posix()
            code = sources.get(name)
            if code is None:
                code, literals, _ = rust_source(path.read_text())
            else:
                literals = strings[name]
            for family, pattern in RUNTIME_BRIDGES.items():
                sites[family].update(f'{name}:{code.count(chr(10), 0, m.start()) + 1}'
                                     for m in pattern.finditer(code))
            sites['replacement_order_error_text'].update(
                f'{name}:{code.count(chr(10), 0, offset) + 1}'
                for offset, literal in literals
                if 'replacement order required: ' in literal or '{ORDER_MARK}' in literal
            )
            if name in ('core/src/engine/history.rs', 'core/tests/recovery/state_recovery/history/tests.rs'):
                sites['flat_commit_trace'].update(
                    f'{name}:{code.count(chr(10), 0, m.start()) + 1}'
                    for m in re.finditer(r'\bflat:\s*OnceLock|\.flat\b|\bfn as_slice\b|\.as_slice\(\)', code)
                )
            if name == 'core/src/engine/api/event_vocabulary.rs':
                sites['flat_commit_trace'].update(
                    f'{name}:{code.count(chr(10), 0, m.start()) + 1}'
                    for m in re.finditer(r'\b(?:Committed|ObjectLeftGame)\s*\{', code)
                )
    families = {family: {'count': len(lines), 'sites': sorted(lines)} for family, lines in sites.items()}
    return {'count': sum(row['count'] for row in families.values()), 'families': families}


def sampled_world_shortcuts(sources):
    """Track the inventoried loss of root facts during sample construction."""
    name = 'core/src/engine/search/world.rs'
    code = sources.get(name, '')
    pattern = re.compile(
        r'\b(?:attached_to|attachment_timestamp):\s*None\b'
        r'|\b(?:plus_one_counters|loyalty_counters):\s*Quantity::zero\('
        r'|\bcounters:\s*vec!\[\]'
        r'|\bcontrol_upkeeps:\s*\(row\.zone'
        r'|\brestricted_mana\s*=\s*row\.restricted_mana'
        r'|\.allocate_timestamp\(None\)'
        r'|\bRulesTxn::with_trace\(prepared, TraceMode::Off\)'
        r'(?![\s\S]*?(?:\.cast_history\s*=|\.install_history\(&mut self\.game, &self\.mapping\)\?))'
    )
    sites = sorted({f'{name}:{code.count(chr(10), 0, m.start()) + 1}'
                    for m in pattern.finditer(code)})
    return {'count': len(sites), 'sites': sites}


def library_continuation_block_copies(sources):
    """Count duplicate source blocks stored beside the resolving invocation."""
    owners = (
        ('actions.rs', 'enum ResolutionChoice', None),
        ('commander.rs', 'enum CommanderContinuation', {'Search', 'LookHand'}),
        ('seat_sample.rs', 'struct SearchSample', None),
    )
    names = []
    for file, declaration, library_variants in owners:
        code = sources.get(f'core/src/engine/{file}', '')
        start = code.find(declaration)
        if start < 0:
            continue
        contents = body(code, start)
        owner = declaration.split()[1]
        if declaration.startswith('struct'):
            if re.search(r'\bsource_block\s*:', contents):
                names.append(owner)
            continue
        for name, _, offset in variants(contents):
            if ((library_variants is None or name in library_variants)
                    and re.match(r'\w+\s*\{', contents[offset:])
                    and re.search(r'\bsource_block\s*:', body(contents, offset))):
                names.append(f'{owner}::{name}')
    return {'count': len(names), 'names': sorted(names)}


def runtime_private_library_continuation_sites(sources):
    """Count native library re-dispatch and its private frame branches."""
    routes = (
        r'\.\s*kernel_library\s*\('
        r'|\bResolutionChoice::(?:Search|SearchSplit|SearchEntry|ReorderLibraryTop|'
        r'LookChooseHand|LookOrderBottom|PartitionLibraryTop)\b'
        r'|\bCommanderContinuation::(?:Search|LookHand)\b|\bFrame::SampleSearch\b'
    )
    sites = []
    for name, code in sources.items():
        if not name.startswith('core/src/engine/'):
            continue
        pattern = routes
        if name == 'core/src/engine/kir/exec/library.rs':
            pattern += (r'|\bfn\s+library_verb\b|\.\s*library_verb\s*\('
                        r'|\bVerb::(?:ReorderLibraryTop|LookChooseHand|PartitionLibraryTop)\b')
        if name == 'core/src/engine/frame.rs':
            pattern += r'|\bSelf::SampleSearch\b'
        if name == 'core/src/engine/frame/model.rs':
            pattern += r'|(?m:^[ \t]*SampleSearch\s*\{)'
        if test_module := re.search(r'#\[cfg\(test\)\]\s*mod\s+\w+\s*\{', code):
            code = code[:test_module.start()]
        sites.extend(f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, code))
    return {'count': len(sites), 'sites': sorted(sites)}


def runtime_specialist_replacement_sites(sources):
    """Count specialist continuations, settlement calls and event routes."""
    routes = (
        r'\b(?:begin_damage|damage_effect_group|damage_effect_request|damage_effect_step|'
        r'commit_actual_damage|validate_damage_transaction|begin_kernel_damage|'
        r'finish_kernel_damage|validate_kernel_damage|complete_zone_change_group|'
        r'prepare_zone_change_batch|zone_change_group_step|validate_zone_change_group|'
        r'revalidate_zone_change_departure|zone_redirect|regeneration_members|'
        r'replace_destruction)\s*\('
        r'|\b(?:Frame|Self)::(?:DamageEffects|ZoneChangeGroup)\b'
        r'|\b(?:ProposedEvent|Self)::(?:ApplyDamageEffect|CommitDamage)\b'
        r'|\bstruct\s+DamageTransaction\b'
    )
    sites = set()
    for name, code in sources.items():
        if not name.startswith('core/src/engine/'):
            continue
        pattern = routes
        if name.endswith('/frame/model.rs'):
            pattern += r'|(?m:^[ \t]*(?:DamageEffects|ZoneChangeGroup)\s*\{)'
        if name.endswith('/api/event_vocabulary.rs'):
            pattern += r'|(?m:^[ \t]*(?:ApplyDamageEffect|CommitDamage)\s*\{)'
        if test_module := re.search(r'#\[cfg\(test\)\]\s*mod\s+\w+\s*\{', code):
            code = code[:test_module.start()]
        sites.update(f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, code))
    return {'count': len(sites), 'sites': sorted(sites)}


def worker_resume_ipc_sites(crates):
    """Count private Resume command/reply declarations and production uses."""
    server = crates.parent.parent / 'game-server'
    sites = set()
    for path in sorted((server / 'src').rglob('*.rs')):
        name = 'game-server/' + path.relative_to(server).as_posix()
        code, _, _ = rust_source(path.read_text())
        for tests in reversed(list(re.finditer(r'#\[cfg\(test\)\]\s*mod\s+\w+\s*\{', code))):
            opening = tests.end() - 1
            end = opening + len(body(code, opening)) + 2
            code = code[:tests.start()] + re.sub(r'[^\n]', ' ', code[tests.start():end]) + code[end:]

        def record(offset):
            sites.add(f'{name}:{code.count(chr(10), 0, offset) + 1}')

        for match in re.finditer(r'\b(?:WorkerCommand|WorkerReply)\s*::\s*Resume\b', code):
            record(match.start())
        for definition in re.finditer(r'\benum\s+(?:WorkerCommand|WorkerReply)\s*\{', code):
            opening = definition.end() - 1
            for member, _, offset in variants(body(code, opening)):
                if member == 'Resume':
                    record(opening + 1 + offset)
        for impl in re.finditer(r'\bimpl\s+(?:WorkerCommand|WorkerReply)\s*\{', code):
            opening = impl.end() - 1
            for match in re.finditer(r'\bSelf\s*::\s*Resume\b', body(code, opening)):
                record(opening + 1 + match.start())
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_wording_duplication(sources):
    root = 'compiler/src/compose/'
    patterns = {
        'activation_restrictions.rs': (
            r'\bfn (?:combinations|term_phrases|turn_fact)\s*\(',
            r'\bfn condition\s*\([^)]*\)\s*->\s*Result<\(Cond,\s*Vec<String>',
            r'\.ends_with\(\s*&format!\(',
        ),
        'events.rs': (r'\bfn turn_history\s*\(',),
    }
    sites = []
    for name, checks in patterns.items():
        path = root + name
        code = sources.get(path, '')
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for check in checks for match in re.finditer(check, code))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_step_table_sites(sources):
    patterns = {
        'compiler/src/compose.rs': (
            r'\bPart::Table\b', r'^\s*Table\(Vec<serde_json::Value>\),',
            r'\bsteps::(?:claims|lower)\b',
        ),
        'compiler/src/compose/steps.rs': (r'\bfn (?:predefined_tokens|claims|lower)\s*\(',),
    }
    sites = []
    for path, code in sorted(sources.items()):
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        owner = module_owner(path, patterns)
        if owner is None:
            continue
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for check in patterns[owner] for match in re.finditer(check, code, re.M))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_trigger_dispatch_sites(sources, strings):
    """Count the printed-trigger lowerings beside the one typed dispatcher.

    A function dispatches an event when it reads the trigger's tag (a typed
    `Trigger::` arm, the raw "trigger" key indexed or looked up, or the raw
    trigger's null check) and builds or returns an
    event pattern or triggered ability; it dispatches an intervening clause
    when it returns an `Intervening` (frozen trees), reads a `SourceCondition`
    arm, names `CondSite::Trigger`, or calls `condition::lower` with a trigger
    site (an `event_player: Some(..)` binding or a `Context::Triggered` "you").
    Only `events.rs::pattern` and `events.rs::intervening` own those choices,
    and a raw tag read inside an owner still counts: the owner reads typed AST.
    """
    owners = {('compiler/src/compose/events.rs', 'pattern'), ('compiler/src/compose/events.rs', 'intervening')}
    sites = []
    for path, code in sorted(sources.items()):
        if not path.startswith('compiler/src/') or path.endswith('tests.rs') or '/tests/' in path:
            continue
        functions = []
        for match in re.finditer(r'\bfn\s+(\w+)', code):
            opening, semicolon = code.find('{', match.end()), code.find(';', match.end())
            if opening < 0 or 0 <= semicolon < opening:
                continue
            functions.append((match.start(), opening + 1 + len(body(code, match.end())), match[1], opening))

        def innermost(offset):
            enclosing = [f for f in functions if f[0] <= offset <= f[1]]
            return max(enclosing, default=None)

        typed = [m.start() for m in re.finditer(r'\b(?:ast::)?Trigger::[A-Z]\w*\s*[({]', code)]
        if re.search(r'\buse\s+ast::Trigger\s+as\s+T\b', code):
            typed += [m.start() for m in re.finditer(r'\bT::[A-Z]\w*\s*\(', code)]
        raw = [offset for offset, literal in strings.get(path, ())
               if literal == '"trigger"' and re.search(r'(?:\[|\b(?:get|get_mut|remove|contains_key)\s*\(|\bnull_field\s*\([^(),]*,)\s*$',
                                                       code[max(0, offset - 32):offset])]
        conditions = [m.start() for m in re.finditer(r'\bSourceCondition::[A-Z]', code)]
        found = {}
        for offset in typed + raw:
            if function := innermost(offset):
                found.setdefault(function, set()).add('raw' if offset in raw else 'tag')
        for offset in conditions:
            if function := innermost(offset):
                found.setdefault(function, set()).add('intervening')
        for function in functions:
            text = code[function[0]:function[1]]
            if (re.search(r'->[^{]*\bIntervening\b', code[function[0]:function[3]])
                    or re.search(r'\bCondSite::Trigger\b', text)
                    or (re.search(r'\bcondition::lower\s*\(', text)
                        and re.search(r'\bevent_player:\s*Some\b|\bContext::Triggered\b', text))):
                found.setdefault(function, set()).add('intervening')
        for (start, end, name, opening), reads in found.items():
            builds = (re.search(r'\bEventPattern::', code[start:end])
                      or re.search(r'->[^{]*\b(?:EventPattern|TriggeredAbility)\b', code[start:opening]))
            owned = (path, name) in owners
            if ('intervening' in reads and not owned) or (builds and (('raw' in reads) or ('tag' in reads and not owned))):
                sites.append(f'{path}:{code.count(chr(10), 0, start) + 1} {name}')
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_declared_clause_sites(sources):
    owners = ('compiler/src/compose.rs', 'compiler/src/compose/steps.rs')
    sites = []
    for path, code in sorted(sources.items()):
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path) or module_owner(path, owners) is None:
            continue
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(r'\b(?:declared_sacrifice_result|declared_shuffle)\b', code))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_unproved_symbol_readings(sources, strings):
    """Count printed-symbol readings the block account admits unproved.

    The account admits three AST readings of a printed `{…}` symbol: a
    mana-symbol list, a tap cost and a fixed energy count. Each typed
    reading must reach the printed comparison through the span inventory,
    and its result must decide the block. Frozen baseline trees have the
    original `read_symbols` proof.
    """
    path = 'compiler/src/compose/block_account.rs'
    code = sources.get(path, '')
    literals = strings.get(path, ())

    def function(source, name):
        match = re.search(rf'\bfn {name}\s*\(', source)
        if match is None:
            return None
        opening = source.find('{', match.end())
        return opening, opening + 1 + len(body(source, match.end()))

    face = function(code, 'face_account')
    face_body = code[face[0]:face[1]] if face else ''
    # The comparison's result must decide the block: an `if let Err(..)` or a
    # `?` on the call, not a discarded value.
    comparison = r'\bif\s+let\s+Err\s*\(\s*\w+\s*\)\s*=\s*printed_symbols\s*\(|\bprinted_symbols\s*\([^;{}]*\)\s*\?'
    compared = re.search(comparison, face_body)
    visitor_path = 'oracle-ast/src/steps.rs'
    visitor = sources.get(visitor_path, '')
    if typed := re.search(r'\benum PrintedSymbol\b', visitor):
        reader = function(code, 'printed_symbols')
        read = code[reader[0]:reader[1]] if reader else ''
        inventory = sources.get('compiler/src/resolution/span_fields.rs', '')
        collected = (re.search(r'\bability\.visit_printed\s*\(', inventory)
                     and re.search(r'\bPrintedCarrier::Symbol\(symbol\)', inventory)
                     and re.search(r'\bresult\.symbols\.push\s*\(', inventory))
        attached = (re.search(r'\blet\s+(\w+)\s*=\s*SpanFields::new\(typed\)', face_body)
                    if compared else None)
        shared_inventory = attached and re.search(
            rf'\bprinted_symbols\(\s*&{attached[1]}\s*,', face_body[compared.start():])
        sites = []
        for reading, variant in [('symbols', 'Mana'), ('tap-self', 'Tap'), ('get-counters', 'Energy')]:
            carrier = rf'\bPrintedSymbol::{variant}\b'
            emitted = re.search(rf'\bPrintedCarrier::Symbol\({carrier}', visitor)
            if not (shared_inventory and collected and emitted and re.search(carrier, read)):
                offset = emitted.start() if emitted else typed.start()
                sites.append(f'{visitor_path}:{visitor.count(chr(10), 0, offset) + 1} {reading}')
        return {'count': len(sites), 'sites': sites}

    reader = function(code, 'read_symbols')
    sites = []
    for reading in ('"symbols"', '"tap-self"', '"get-counters"'):
        offsets = [offset for offset, literal in literals if literal == reading]
        if not offsets:
            continue
        proved = compared and reader is not None and any(reader[0] <= offset < reader[1] for offset in offsets)
        if not proved:
            sites.append(f'{path}:{code.count(chr(10), 0, offsets[0]) + 1} {reading.strip(chr(34))}')
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_resolution_readers(sources):
    """Inventory raw reader signatures and the payload they forward to trigger lowering."""
    compose = 'compiler/src/compose.rs'
    lowerer = 'compiler/src/compose/resolution_triggers.rs'
    patterns = {
        compose: (r'\bReflexive\s*\(\s*ManaCost\s*,\s*(?:serde_json::)?Value\b',),
        lowerer: (r'\bfn\s+\w+[^{]*?\bValue\b[^{]*\{',),
    }
    sites = []
    for path, code in sorted(sources.items()):
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        owner = module_owner(path, patterns)
        if owner is None:
            continue
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for check in patterns[owner] for match in re.finditer(check, code))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_account_resolution_sites(sources, strings):
    """Inventory archive reads, JSON shapes and printed string tables in the account."""
    owners = ('compiler/src/compose/block_account', 'compiler/src/resolution')
    literal_read = re.compile(r'(?:[\w)\]]\[|\.(?:get|get_mut|remove|contains_key|insert|has|str)\()\s*$')
    checks = {
        'dynamic field': r'\.(?:get|get_mut|remove|contains_key|has|str)\(\s*(?:key|field|part|tag)\s*\)',
        'pointer': r'\.pointer(?:_mut)?\s*\(',
        'JSON': r'\bjson!\s*\(|\bfrom_value\s*(?:::<[^;\n]+>)?\s*\(|\bValue::from\s*\(',
        'regex': r'\bRegex::new\s*\(',
        'registry': r'\bconst\s+\w+\s*:\s*&?\s*\[[^=;\n]*(?:&str|str\b)[^=\n]*\]\s*=\s*&?\s*\[',
        'archive shape': r'\b(?:archived|ast_is)\s*\(',
    }
    sites = []
    for path, code in sources.items():
        if not any(path == owner + '.rs' or path.startswith(owner + '/') for owner in owners):
            continue
        # This module serializes the Rust-owned account vocabulary.
        if path == 'compiler/src/resolution/vocabulary.rs':
            continue
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        if test_module := re.search(r'^#\[cfg\(test\)\]\s*mod\s+', code, re.M):
            code = code[:test_module.start()]
        reads = [(offset, 'literal field') for offset, _ in strings.get(path, ())
                 if offset < len(code) and literal_read.search(code[max(0, offset - 60):offset])]
        reads.extend((match.start(), label) for label, pattern in checks.items()
                     for match in re.finditer(pattern, code))
        sites.extend(f'{path}:{code.count(chr(10), 0, offset) + 1} {label}'
                     for offset, label in reads)
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_printed_clause_sites(sources, strings):
    """Count raw AST reads and re-encodings in printed-clause proof."""
    reader = 'compiler/src/compose/printed.rs'
    compose = 'compiler/src/compose.rs'
    literal = re.compile(r'(?:[\w)\]]\[|\.(?:get|get_mut|remove)\()\s*$')
    checks = {
        'Value': r'\bValue\b',
        'pointer': r'\.pointer(?:_mut)?\s*\(',
        'JSON': r'\b(?:json!|from_value|archived|to_value)\s*\(',
        'serialized carrier': r'\bability\.to_string\s*\(',
    }
    sites = []
    for path, source in sources.items():
        if path == reader or path.startswith(reader.removesuffix('.rs') + '/'):
            if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
                continue
            if tests := re.search(r'^#\[cfg\(test\)\]\s*mod\s+', source, re.M):
                source = source[:tests.start()]
            sites.extend(f'{path}:{source.count(chr(10), 0, offset) + 1} literal field'
                         for offset, _ in strings.get(path, ())
                         if offset < len(source) and literal.search(source[max(0, offset - 60):offset]))
            sites.extend(f'{path}:{source.count(chr(10), 0, match.start()) + 1} {kind}'
                         for kind, pattern in checks.items() for match in re.finditer(pattern, source))
        elif module_owner(path, (compose,)) == compose and not re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            raw_read = r'\b(?:numbers_printed|bind_evaluated_choosers)\s*\([^;\n]*\braw\.get\(\)|\bruns\(ast\.chars\(\)\)'
            sites.extend(f'{path}:{source.count(chr(10), 0, match.start()) + 1} serialized carrier'
                         for match in re.finditer(raw_read, source))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_library_look_sites(sources, strings):
    """Inventory raw-JSON lowering of private library looks.

    A site is a reference to the retired `private_look` module, a function in
    the compiler's lowering modules that takes a `serde_json` `Value` and names
    the `look-at` step, or an `archived(..)` re-encoding inside a function that
    lowers a typed `LookAt` step. The printed account and test modules are not
    lowering. Typed looks lower in `rules/verbs/look.rs`.
    """
    sites = []
    for path, code in sources.items():
        if not path.startswith('compiler/src/') or path.startswith('compiler/src/ingest/'):
            continue
        line = lambda offset: f'{path}:{code.count(chr(10), 0, offset) + 1}'
        sites.extend(line(match.start()) for match in re.finditer(r'\bprivate_look\b', code))
        lowering = path.startswith(('compiler/src/compose/', 'compiler/src/rules/')) and \
            not path.endswith('/block_account.rs') and not re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path)
        if not lowering:
            continue
        looks = [offset for offset, literal in strings.get(path, ()) if literal == '"look-at"']
        for match in re.finditer(r'\bfn\s+\w+\s*(?:<[^>{]*>)?\s*\(', code):
            opening = code.find('{', match.end())
            if opening < 0:
                continue
            signature = code[match.end():opening]
            inner = body(code, match.end())
            end = opening + 1 + len(inner)
            if re.search(r'\bValue\b', signature) and any(opening < offset < end for offset in looks):
                sites.append(line(match.start()))
            elif re.search(r'\bLookAt\b', inner):
                sites.extend(line(opening + 1 + call.start()) for call in re.finditer(r'\barchived\s*\(', inner))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}


def compiler_json_lowering_sites(sources):
    """Count JSON reads of earlier instructions and JSON operand literals."""
    base = 'compiler/src/rules/verbs'
    patterns = {
        f'{base}/antecedent.rs': r'\bserde_json::to_value\s*\(',
        f'{base}/discard.rs': r'\bjson!\s*\(',
        f'{base}/destroy.rs': r'\bjson!\s*\(',
    }
    sites = []
    for path, pattern in patterns.items():
        code = sources.get(path, '')
        tests = re.search(r'#\[cfg\(test\)\]', code)
        production = code[:tests.start()] if tests else code
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_library_shape_sites(sources):
    """Inventory raw AST shapes in the library and adjacent movement lowerers."""
    raw = re.compile(r'\barchived\b|\bast_is\s*\(|\bjson\s*!\s*[(\[{]')
    verbs = ('library', 'move_zone', 'look', 'card_result')
    sites = []
    for verb in verbs:
        path = f'compiler/src/rules/verbs/{verb}.rs'
        source = sources.get(path, '')
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', source)
        production = source[:tests.start()] if tests else source
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in raw.finditer(production))
    return {'count': len(sites), 'sites': sorted(sites)}


def module_owner(file, keys):
    """Return the key in `keys` whose Rust module contains `file`: the file itself,
    else the nearest parent module (`x.rs` or `x/mod.rs` owns `x/**`), else None."""
    if file in keys:
        return file
    parts = file.split('/')
    for depth in range(len(parts) - 1, 0, -1):
        parent = '/'.join(parts[:depth])
        for key in (f'{parent}.rs', f'{parent}/mod.rs'):
            if key in keys:
                return key
    return None


def compiler_raw_operand_retirement_sites(sources):
    """Count the archived operand reads and raw spend adapter in this slice."""
    json_files = ('rules/activations.rs', 'rules/procedures.rs', 'rules/verbs/tokens.rs')
    paths = ('compose.rs', 'compose/printed.rs', 'compose/turn_facts.rs', 'rules/verbs/mod.rs', *json_files)
    sites = []
    for path, source in sources.items():
        if not path.startswith('compiler/src/'):
            continue
        file = module_owner(path.removeprefix('compiler/src/'), paths)
        if file is None or 'test' in Path(path).name:
            continue
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', source)
        production = source[:tests.start()] if tests else source
        raw = r'\barchived\s*\(|\blower_spend_restriction\b'
        if file in json_files:
            raw += r'|\bjson\s*!\s*[(\[{]'
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(raw, production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_sentence_carrier_sites(sources):
    """Count the lowering mirror and raw sentence/mode carrier sites."""
    patterns = {
        'compose.rs': (r'\bmap\s*\(\s*archived\b'
                       r'|\beffects:\s*Vec\s*<\s*(?:serde_json::)?Value\s*>'),
        'compose/control.rs': (r'\bfn\s+(?:peel|shows_prefix|private_selection)'
                               r'\s*\(\s*effects:\s*&\[(?:serde_json::)?Value\]'),
        'compose/modal.rs': r'\b(?:Value|OptionBody|Declaration)\b|\bjson\s*!|\bserde_json::from_value\b',
        'compose/resolution_triggers.rs': r'\barchived\s*\(',
        'operands.rs': r'\bfn\s+lower_x_binding\s*\(\s*bindings:\s*&\[(?:serde_json::)?Value\]',
        'rules/verbs/mod.rs': r'\btyped\s*\(\s*binding\b',
    }
    mirror = r'\b(?:SentenceFields|decode_sentence|ingest::Sentence)\b|(?<!::)\bSentence\b'
    sites = []
    for path, source in sources.items():
        if not path.startswith('compiler/src/'):
            continue
        file = path.removeprefix('compiler/src/')
        if file.startswith('tests/') or 'test' in Path(file).name:
            continue
        code, _, _ = rust_source(source)
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', code)
        production = code[:tests.start()] if tests else code
        owner = module_owner(file, patterns)
        pattern = '|'.join((mirror, patterns[owner])) if owner else mirror
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_block_header_sites(sources, strings):
    """Count the block mirror and raw trigger, quote and activation headers."""
    patterns = {
        'compose.rs': (r'(?<!::)\b(?:Block|LoyaltyCost)\b|\b(?:as_i64|references_trigger_event)\s*\('
                       r'|\b(?:limit|condition|event|occurrence|raw):\s*(?:Option<|Box<|&)*(?:serde_json::)?Value\b'
                       r'|\bserde_json::(?:json!|to_value\(ability\.programs)'),
        'compose/events.rs': r'\b(?:raw|condition):\s*&(?:serde_json::)?Value\b',
        'compose/activation_restrictions.rs': r'\bOption<(?:serde_json::)?Value>',
        'rules/statics.rs': r'\bFn\(&(?:serde_json::)?Value\)|\braw_modifier\b',
    }
    sites = []
    for path, code in sources.items():
        if not path.startswith('compiler/src/'):
            continue
        file = path.removeprefix('compiler/src/')
        if file.startswith('tests/') or 'test' in Path(file).name:
            continue
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', code)
        production = code[:tests.start()] if tests else code
        pattern = r'\bSourceActivationRestriction\b'
        owner = module_owner(file, patterns)
        if owner:
            pattern += '|' + patterns[owner]
        offsets = [match.start() for match in re.finditer(pattern, production)]
        if owner == 'compose.rs':
            offsets.extend(offset for offset, value in strings.get(path, ())
                           if offset < len(production)
                           and value in ('"grouping"', '"occurrence"', '"during"')
                           and re.search(r'\.(?:get|remove)\(\s*$', code[:offset]))
        sites.extend(f'{path}:{code.count(chr(10), 0, offset) + 1}' for offset in offsets)
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_static_carrier_sites(sources):
    """Count the raw static handoff, group carrier, and exact JSON shapes."""
    patterns = {
        'compiler/src/compose.rs': r'\blower_static\s*\(\s*&effect\s*,\s*(?:lowering|raw(?:\.get\(\))?)\s*,',
        'compiler/src/rules/statics.rs': (
            r'\b(?:serde_json|raw_items)\b|\bjson\s*!|\braw\['
            r'|\btyped\s*::\s*<\s*ast::StaticEffect\s*>'
        ),
    }
    sites = []
    for path, code in sorted(sources.items()):
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        owner = module_owner(path, patterns)
        if owner is None:
            continue
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', code)
        production = code[:tests.start()] if tests else code
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(patterns[owner], production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_serialized_field_admission_sites(sources):
    """Count the archived effect/trigger field readers and their direct callers."""
    legacy = r'\b(?:StepRead|TriggerRead|unread_key)\b|\barchived\s*\(|\.\s*unread\s*\('
    sites = []
    for path, source in sources.items():
        if not path.startswith('compiler/src/') or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        code, _, _ = rust_source(source)
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', code)
        production = code[:tests.start()] if tests else code
        pattern = legacy + r'|\bfn\s+unread\s*\(' if path == 'compiler/src/ingest/mirror.rs' else legacy
        sites.extend(f'{path}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_r5_ingest_bridge_sites(sources, strings):
    """Count the R6/R7-to-R5 conversion, synthesized fields, and copied error."""
    sites = []
    for file in ('mod.rs', 'r6.rs', 'schema5.rs'):
        path = f'compiler/src/ingest/{file}'
        code = sources.get(path, '')
        tests = re.search(r'#\[cfg\(test\)\]', code)
        production = code[:tests.start()] if tests else code
        offsets = [match.start() for match in re.finditer(r'\binto_legacy\s*\(', production)]
        if file in ('r6.rs', 'schema5.rs'):
            synthetic = r'\b_(?:binding|resolution)(?:_sha256)?\s*:\s*serde::de::IgnoredAny\b'
            offsets.extend(match.start() for match in re.finditer(synthetic, production))
            offsets.extend(offset for offset, value in strings.get(path, [])
                           if offset < len(production) and value == '"unknown field `name`"')
        sites.extend(f'{path}:{production.count(chr(10), 0, offset) + 1}' for offset in offsets)
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_duplicate_archive_reader_sites(sources):
    """Count the old schema-5 re-decodes and overlapping integrity checks."""
    patterns = {
        'compiler/src/ingest/mod.rs': (
            r'\bSchema5Record::read\s*\(|\binto_card_record\s*\('
            r'|\bdecode\s*\(\s*(?:r\.source|face\.result)\.get\s*\('
            r'|\bsha256\s*\(\s*r\.source\.get\s*\('
        ),
        'compiler/src/ingest/r6.rs': (
            r'\binto_card_record\s*\(|\bdecode\s*\(\s*(?:r|row)\.source\.get\s*\('
            r'|\bdecode\s*\(\s*source\.get\s*\('
            r'|\bsha256\s*\(\s*(?:r\.)?source\.get\s*\('
        ),
        'compiler/src/ingest/printed/mod.rs': (
            r'\bstruct\s+Legacy(?:Result|Line)\b|\bdecode\s*\(\s*result\.get\s*\('
        ),
        'compiler/src/bulk.rs': (
            r'\bstruct\s+SourceBytes\b|\bsha256\s*\(\s*source_bytes\.source\.get\s*\('
        ),
        'compiler/src/coverage.rs': r'\bsingleton\.validate\s*\(',
        'contracts/src/bulk_catalog.rs': (
            r'\bvalidate_index\s*\(\s*&manifest\s*,\s*catalog\.catalog\s*\('
        ),
    }
    patterns['compiler/src/ingest/schema5.rs'] = patterns['compiler/src/ingest/r6.rs']
    sites = []
    for path, pattern in patterns.items():
        code = sources.get(path, '')
        test_module = re.search(r'#\[\s*cfg\(test\)\]', code)
        if test_module:
            code = code[:test_module.start()]
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, code))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_reveal_prefix_sites(sources, strings):
    """Inventory raw-JSON lowering of public library-prefix reveals.

    A site is a path into the retired `compose::revealed` module, a function in
    the compiler's lowering modules that takes a `serde_json` `Value` and names
    the `library-cards` reference, or an `archived(..)` re-encoding inside a
    function that lowers a typed `Reveal` of `LibraryCards` (a search's
    reveal of its found cards is not a prefix). The printed account and test
    modules are not lowering. Typed reveals lower in `rules/verbs/reveal.rs`.
    """
    sites = []
    for path, code in sources.items():
        if not path.startswith('compiler/src/') or path.startswith('compiler/src/ingest/'):
            continue
        line = lambda offset: f'{path}:{code.count(chr(10), 0, offset) + 1}'
        sites.extend(line(match.start()) for match in re.finditer(r'\bmod\s+revealed\b|\brevealed::', code))
        lowering = path.startswith(('compiler/src/compose/', 'compiler/src/rules/')) and \
            not path.endswith('/block_account.rs') and not re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path)
        if not lowering:
            continue
        prefixes = [offset for offset, literal in strings.get(path, ()) if literal == '"library-cards"']
        for match in re.finditer(r'\bfn\s+\w+\s*(?:<[^>{]*>)?\s*\(', code):
            opening = code.find('{', match.end())
            if opening < 0:
                continue
            signature = code[match.end():opening]
            inner = body(code, match.end())
            end = opening + 1 + len(inner)
            if re.search(r'\bValue\b', signature) and any(opening < offset < end for offset in prefixes):
                sites.append(line(match.start()))
            elif re.search(r'\bEffect::Reveal\b', inner) and re.search(r'\bLibraryCards\b', inner):
                sites.extend(line(opening + 1 + call.start()) for call in re.finditer(r'\barchived\s*\(', inner))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}


def compiler_raw_control_peel_sites(sources, strings):
    """Inventory control's raw field reads and the raw counted-step hooks.

    A field access is one site, even when several fields are read on the
    same line. Also count removal by a loop key from a literal list of
    fields. Typed fields, printed account checks, and tests are outside the
    control lowerer's raw route.
    """
    access = re.compile(r'(?:[\w)\]]\[|\.(?:get|get_mut|remove|contains_key|insert)\()\s*$')
    loop_remove = re.compile(r'\bfor\s+([a-zA-Z_]\w*)\s+in\s+\[[^\]]*\]\s*\{'
                             r'[^{}]*?(\.remove\(\s*\1\s*\))')
    sites = []
    for path, code in sorted(sources.items()):
        if (re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path)
                or module_owner(path, ('compiler/src/compose/control.rs',)) is None):
            continue
        end = re.search(r'#\[cfg\(test\)\]', code)
        production = code[:end.start()] if end else code
        sites.extend(f'{path}:{code.count(chr(10), 0, offset) + 1}'
                     for offset, _ in strings.get(path, ())
                     if offset < len(production) and access.search(code[max(0, offset - 60):offset]))
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start(2)) + 1}'
                     for match in loop_remove.finditer(production))
    for name, source in sources.items():
        if not name.startswith('compiler/src/') or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name):
            continue
        tests = re.search(r'#\[cfg\(test\)\]\s*mod\s+tests\b', source)
        if tests:
            source = source[:tests.start()]
        sites.extend(f'{name}:{source.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(r'\bcontrol::counted_(?:instruction|step)\b', source))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_source_proof_sites(sources, strings):
    """Inventory compose's raw source and face-AST reads.

    In `compose.rs`, `compose/keywords.rs` and `compose/control.rs`
    production code, one site is a string-key index into a JSON value, a raw
    `.shape` read, a raw text probe of a face's abilities, a JSON `.pointer(`,
    a `&Value` field, or a decode of a face's abilities beyond the account's
    own. The archive integrity checks (the `null_field` scan and
    `printed_lines`' line/aggregate equality) stay raw and are outside.
    """
    owners = ('compiler/src/compose.rs', 'compiler/src/compose/keywords.rs',
              'compiler/src/compose/control.rs')
    sites = []
    for path, code in sorted(sources.items()):
        if re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path) or module_owner(path, owners) is None:
            continue
        outside = []
        for gate in re.finditer(r'#\[cfg\(test\)\]', code):
            brace, semi = code.find('{', gate.end()), code.find(';', gate.end())
            if brace >= 0 and not 0 <= semi < brace:
                outside.append((gate.start(), brace + 1 + len(body(code, gate.end()))))
        checker = re.search(r'\bfn\s+printed_lines\s*\(', code)
        integrity = []
        if checker:
            integrity.append((checker.start(), code.index('{', checker.end()) + 1 + len(body(code, checker.end()))))
        counted = lambda offset, ranges=(): not any(a <= offset <= b for a, b in [*outside, *ranges])
        line = lambda offset: f'{path}:{code.count(chr(10), 0, offset) + 1}'
        access = re.compile(r'[\w)\]]\[\s*$')
        sites.extend(line(offset) for offset, _ in strings.get(path, ())
                     if counted(offset) and access.search(code[max(0, offset - 60):offset]))
        for pattern in (r'\.shape\b', r'\.abilities\.get\(\)\s*\.contains\(', r'\.pointer\(',
                        r":\s*&'a\s+(?:serde_json::)?Value\b"):
            sites.extend(line(match.start()) for match in re.finditer(pattern, code) if counted(match.start()))
        for match in re.finditer(r'\bdecode(?:::<[^>]*>+)?\(\s*\w+\.abilities\.get\(\)', code):
            if counted(match.start(), integrity) and 'null_field(' not in code[match.end():match.end() + 200]:
                sites.append(line(match.start()))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}


# Named boundaries where production compiler code may hold or convert JSON.
COMPILER_JSON_BOUNDARY_MODULES = (
    'compiler/src/ingest/',  # schema: archive intake and printed-evidence verification
    'compiler/src/resolution/vocabulary.rs',  # schema: resolution account wire spelling
    'compiler/src/catalog.rs',  # schema, hashing, frozen: catalog fixtures, archive pins, extraction
    'compiler/src/bulk.rs',  # schema: bulk catalog intake and output
)
COMPILER_JSON_BOUNDARY_FUNCTIONS = {
    # schema and hashing: manifest keys and inputs, archive header bytes, identities
    'compiler/src/compile.rs': {'check_keys', 'read', 'logical', 'check_header_bytes', 'IdentityReport',
                                'CompileManifest'},
    # schema: coverage records and their raw-row diagnostics
    'compiler/src/coverage.rs': {'fmt', 'reason_code', 'coverage_selected'},
    # input edit: the coverage blocker probe removes effects/modes elements from a read card
    'compiler/src/blocker_probe.rs': {'removable', 'walk', 'remove_pointer', 'rebuild'},
    # schema: the JSON string spelling of normalized names
    'compiler/src/normalization.rs': {'replace', 'literal_spelling'},
    # integrity: the archive null scan
    'compiler/src/operands.rs': {'null_field'},
}


def compiler_production_json_sites(sources, strings):
    """Inventory production compiler JSON values, macros and conversions.

    A site is a line of production compiler code naming `serde_json`,
    `json!` or `RawValue`, or a bare `Value` that a production `use
    serde_json` import names; `use` lines themselves are not sites. Test
    modules and the files they declare are outside, as are the named
    schema, hashing, frozen and integrity boundaries above (whole modules,
    or the functions and types named in each file) and compose's two
    archive integrity decodes (the null scan's and `printed_lines`').
    """
    def gated(code):
        ranges = []
        for gate in re.finditer(r'#\[cfg\(test\)\]', code):
            brace, semi = code.find('{', gate.end()), code.find(';', gate.end())
            if brace >= 0 and not 0 <= semi < brace:
                ranges.append((gate.start(), brace + 1 + len(body(code, gate.end()))))
            elif semi >= 0:
                ranges.append((gate.start(), semi))
        return ranges

    def children(name, test_only):
        here = Path(name)
        base = here.parent if here.name in ('mod.rs', 'lib.rs', 'main.rs') else here.with_suffix('')
        code = sources[name]
        gate = r'(?:#\[cfg\(test\)\]\s*)' + ('' if test_only else '?')
        for match in re.finditer(gate + r'(#\[path\s*=\s*)?[^;{}]*?\bmod\s+(\w+)\s*;', code):
            if match[1]:
                literal = next((text for offset, text in strings.get(name, ())
                                if match.start(1) < offset < match.end()), None)
                if literal:
                    yield (here.parent / literal.strip('"')).as_posix()
                continue
            for candidate in (base / f'{match[2]}.rs', base / match[2] / 'mod.rs'):
                if candidate.as_posix() in sources:
                    yield candidate.as_posix()

    compiler = sorted(name for name in sources if name.startswith('compiler/src/'))
    tests = {child for name in compiler for child in children(name, True)}
    pending = list(tests)
    while pending:
        for child in children(pending.pop(), False):
            if child not in tests:
                tests.add(child)
                pending.append(child)
    named = re.compile(r'\bserde_json\b|\bjson!|\bRawValue\b')
    imported = re.compile(r'\buse\s+serde_json::(?:Value\b|\{[^}]*\bValue\b)')
    bare = re.compile(r'(?<!::)\bValue\b')
    integrity = re.compile(r'let\s+\w+\s*:\s*(?:Vec<\s*)?serde_json::Value\s*>?\s*=\s*decode\(\s*\w+\.abilities\.get\(\)')
    sites = []
    for name in compiler:
        if name in tests or name.startswith(COMPILER_JSON_BOUNDARY_MODULES):
            continue
        code = sources[name]
        outside = gated(code)
        functions = []
        for match in re.finditer(r'\b(?:fn|struct|enum)\s+(\w+)', code):
            brace, semi = code.find('{', match.end()), code.find(';', match.end())
            if brace >= 0 and not 0 <= semi < brace:
                functions.append((match.start(), brace + 1 + len(body(code, match.end())), match[1]))
        allowed = COMPILER_JSON_BOUNDARY_FUNCTIONS.get(name, set())
        checker = next(((a, b) for a, b, fn in functions if fn == 'printed_lines'), None)

        def counted(offset):
            if any(a <= offset <= b for a, b in outside):
                return False
            start = code.rfind('\n', 0, offset) + 1
            if re.match(r'\s*(?:pub(?:\([^)]*\))?\s+)?use\b', code[start:]):
                return False
            enclosing = [fn for a, b, fn in functions if a <= offset <= b]
            if enclosing and enclosing[-1] in allowed:
                return False
            if name == 'compiler/src/compose.rs' and (decode := integrity.search(code, start, offset + 200)):
                if decode.start() <= offset and (checker and checker[0] <= offset <= checker[1]
                                                 or 'null_field(' in code[decode.end():decode.end() + 200]):
                    return False
            return True

        hits = [match.start() for match in named.finditer(code)]
        if any(not any(a <= match.start() <= b for a, b in outside) for match in imported.finditer(code)):
            hits += [match.start() for match in bare.finditer(code)]
        sites.extend(f'{name}:{code.count(chr(10), 0, offset) + 1}' for offset in hits if counted(offset))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}


def compiler_raw_restriction_sites(sources, strings):
    """Inventory activation restrictions' raw-shape readers and printed-word matcher.

    In the restriction and conditional-mana lowerers, one site is a raw field
    access by string key, a `json!` shape, a re-encoded typed node
    (`archived(`), or a printed word the Rust matcher reads. Tests are outside.
    """
    access = re.compile(r'(?:[\w)\]]\[|\.(?:get|get_mut|remove|contains_key|insert)\(|'
                        r'\bprinted\s*\.\s*\w+\(\s*(?:\.map_err\()?)\s*$')
    shapes = re.compile(r'\bjson!\s*\(|\barchived\s*\(|\bPrinted\s*\(')
    sites = []
    for path in ('compiler/src/compose/activation_restrictions.rs', 'compiler/src/compose/conditional_mana.rs'):
        code = sources.get(path, '')
        end = re.search(r'#\[cfg\(test\)\]', code)
        production = code[:end.start()] if end else code
        sites.extend(f'{path}:{code.count(chr(10), 0, offset) + 1}'
                     for offset, _ in strings.get(path, ())
                     if offset < len(production) and access.search(code[max(0, offset - 60):offset]))
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in shapes.finditer(production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_raw_trigger_sites(sources, strings):
    """Inventory the trigger lowerer's raw-shape readers.

    In `events.rs`, one site is a raw field access by string key, a `json!`
    shape, or a re-encoded typed node (`archived(`); the archived comparison
    adapter in `control.rs` and each caller of it are one site each. The
    typed decode boundary (`decode`) and tests are outside.
    """
    access = re.compile(r'(?:[\w)\]]\[|\.(?:get|get_mut|remove|contains_key|insert)\()\s*$')
    shapes = re.compile(r'\bjson!\s*\(|\barchived\s*\(')
    path = 'compiler/src/compose/events.rs'
    code = sources.get(path, '')
    end = re.search(r'#\[cfg\(test\)\]', code)
    production = code[:end.start()] if end else code
    line = lambda name, source, offset: f'{name}:{source.count(chr(10), 0, offset) + 1}'
    sites = [line(path, code, offset) for offset, _ in strings.get(path, ())
             if offset < len(production) and access.search(code[max(0, offset - 60):offset])]
    sites.extend(line(path, code, match.start()) for match in shapes.finditer(production))
    for control, adapter in sorted(sources.items()):
        if (re.search(r'(?:^|[/_])tests(?:\.rs$|/)', control)
                or module_owner(control, ('compiler/src/compose/control.rs',)) is None):
            continue
        sites.extend(line(control, adapter, match.start())
                     for match in re.finditer(r'\bfn\s+comparison\s*\(\s*\w+\s*:\s*&(?:serde_json::)?Value\b', adapter))
    for name, source in sources.items():
        if not name.startswith('compiler/src/') or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name):
            continue
        tests = re.search(r'#\[cfg\(test\)\]', source)
        source = source[:tests.start()] if tests else source
        sites.extend(line(name, source, match.start())
                     for match in re.finditer(r'\bcontrol::comparison\s*\(', source))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_trigger_mirror_sites(sources):
    """Inventory trigger operands re-encoded into the ingest mirror.

    Outside `ingest/` and tests, each mention of `narrow_trigger` (the
    helper and its callers) and of a trigger-operand mirror type
    (`TriggerObject`, `SourceDamageObject`, `SourceAttacker`,
    `SourceTypeFilter`) is one site, as is each `archived(` re-encoding in
    `rules/triggers.rs`.
    """
    names = re.compile(r'\bnarrow_trigger\b|\b(?:TriggerObject|SourceDamageObject|SourceAttacker|SourceTypeFilter)\b')
    sites = []
    for name, source in sources.items():
        if (not name.startswith('compiler/src/') or name.startswith('compiler/src/ingest/')
                or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name)):
            continue
        tests = re.search(r'#\[cfg\(test\)\]', source)
        production = source[:tests.start()] if tests else source
        pattern = names
        if name == 'compiler/src/rules/triggers.rs':
            pattern = re.compile(names.pattern + r'|\barchived\s*\(')
        sites.extend(f'{name}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in pattern.finditer(production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_step_mirror_sites(sources):
    """Inventory step operands re-encoded into the ingest mirror.

    Outside `ingest/` and tests, each mention of the step `narrow` helper
    (its definition and callers), of a step-operand mirror type
    (`SourceCounter`, `SourceDuration`, `SourceMana`, `CounterTarget`,
    `CounterFilter`, `AbilityKindFilter`) and each `typed::<ast::Duration>`
    decode of a mirrored duration is one site.
    """
    pattern = re.compile(r'\bnarrow\s*[(<]|\b(?:SourceCounter|SourceDuration|SourceMana|CounterTarget'
                         r'|CounterFilter|AbilityKindFilter)\b|\btyped::<ast::Duration>')
    sites = []
    for name, source in sources.items():
        if (not name.startswith('compiler/src/') or name.startswith('compiler/src/ingest/')
                or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name)):
            continue
        tests = re.search(r'#\[cfg\(test\)\]', source)
        production = source[:tests.start()] if tests else source
        sites.extend(f'{name}:{production.count(chr(10), 0, match.start()) + 1}'
                     for match in pattern.finditer(production))
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_cost_mirror_sites(sources):
    """Inventory activation costs read through the ingest mirror.

    Outside `ingest/` and tests, each mention of `SourceCost` is one site.
    In the cost tables (`compose/costs.rs`, `compose/costs/chosen.rs`) and in
    each cost-named function of `rules/activations.rs` (including
    `fixed_amount`), each raw JSON read is one site: a `json!` shape, a
    `from_value` or `typed(` decode, an `as_object` probe or a string-keyed index.
    """
    names = re.compile(r'\bSourceCost\b')
    raw = re.compile(r'\bjson!\s*[(\[{]|\bfrom_value\b|\btyped\s*\(|\bas_object(?:_mut)?\s*\(|\w\]?\[ +\]')
    item = re.compile(r'^(?:pub(?:\([^)]*\))? )?fn (\w+)', re.MULTILINE)
    tables = {'compiler/src/compose/costs.rs', 'compiler/src/compose/costs/chosen.rs'}
    sites = []
    for name, source in sources.items():
        if (not name.startswith('compiler/src/') or name.startswith('compiler/src/ingest/')
                or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name)):
            continue
        # A `#[cfg(test)] mod tests;` declaration is not an inline test module.
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', source)
        production = source[:tests.start()] if tests else source
        spans = []
        if name in tables:
            spans = [(0, len(production))]
        elif name == 'compiler/src/rules/activations.rs':
            starts = list(item.finditer(production))
            spans = [(match.start(), starts[i + 1].start() if i + 1 < len(starts) else len(production))
                     for i, match in enumerate(starts)
                     if 'cost' in match.group(1) or match.group(1) == 'fixed_amount']
        found = [match.start() for match in names.finditer(production)]
        found += [match.start() for start, end in spans for match in raw.finditer(production, start, end)]
        sites.extend(f'{name}:{production.count(chr(10), 0, offset) + 1}' for offset in found)
    return {'count': len(sites), 'sites': sorted(sites)}


def compiler_keyword_mirror_sites(sources):
    """Inventory keyword instances read through the ingest mirror.

    Outside `ingest/` and tests, each mention of `SourceKeyword`,
    `SourceProtectionQuality` or the ward block splitter `split_ward` is one
    site. In the keyword tables (`compose/keywords.rs`,
    `compose/printed_keywords.rs`), each raw AST read is one site: an
    `archived(` re-encoding, a `json!` shape, a `from_value`/`from_str`
    decode, an `as_object`/`as_array_mut`/`get_mut` probe or a string-keyed
    index. The printed card's Scryfall `source["keywords"]` list is card
    metadata, not the AST, and is not counted.
    """
    names = re.compile(r'\b(?:SourceKeyword|SourceProtectionQuality|split_ward)\b')
    raw = re.compile(r'\barchived\s*\(|\bjson!\s*[(\[{]|\bfrom_(?:value|str)\b'
                     r'|\bas_object(?:_mut)?\s*\(|\bas_array_mut\s*\(|\bget_mut\s*\('
                     r'|(?<!\bsource)(?:(?<=\w)|(?<=\w\]))\[ +\]')
    tables = {'compiler/src/compose/keywords.rs', 'compiler/src/compose/printed_keywords.rs'}
    sites = []
    for name, source in sources.items():
        if (not name.startswith('compiler/src/') or name.startswith('compiler/src/ingest/')
                or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', name)):
            continue
        tests = re.search(r'#\[cfg\(test\)\]\s*mod \w+\s*\{', source)
        production = source[:tests.start()] if tests else source
        found = [match.start() for match in names.finditer(production)]
        if name in tables:
            found += [match.start() for match in raw.finditer(production)]
        sites.extend(f'{name}:{production.count(chr(10), 0, offset) + 1}' for offset in sorted(set(found)))
    return {'count': len(sites), 'sites': sorted(sites)}


def closed_delayed_event_variants(enums):
    closed = {'NextEndStepAfterExile', 'TargetLeavesAfterExilingSource'}
    names = sorted(name for name in one_enum(enums, 'DelayedEvent', optional=True) if name in closed)
    return {'count': len(names), 'names': names}


def closed_object_sets(enums, sources):
    names = [f'ObjectSet::{name}' for name in one_enum(enums, 'ObjectSet', optional=True)]
    paths = r'\bfn\s+(lower_reviewed_set|matches_object_set)\b'
    names.extend(name for code in sources.values() for name in re.findall(paths, code))
    return {'count': len(names), 'names': sorted(names)}


def compiler_source_action_sites(sources):
    """Inventory the whole-card source-action authority.

    Draw, mill, gain-life, lose-life, discard and their linked count once had
    a second, whole-card lowering registered ahead of the block account and
    the shared typed step lowering. A site is a code reference to its
    `source_authority` registry or `source_action` module outside test
    modules. Those actions lower only through `rules/verbs/`.
    """
    sites = []
    for path, code in sources.items():
        if not path.startswith('compiler/src/') or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(r'\bsource_(?:authority|action)\b', code))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}

def compiler_source_search_sites(sources):
    """Inventory the whole-card grouped-search source authority.

    Library searches for cards with different names or for separate printed
    slots once had a second admission and lowering path: it parsed printed
    text in Rust, rebuilt the archive JSON it expected, and exempted the
    blocks it claimed from the block account. A site is a code reference to
    the `source_search` module, its source-choice trace (`record_source`,
    `SourceChoice`, `SourceSelection`) or the account's `source_blocks`
    exemption, outside test modules. Grouped searches lower only through
    `rules/verbs/library.rs`.
    """
    sites = []
    pattern = r'\bsource_search\b|\brecord_source\b|\bSource(?:Choice|Selection)\b|\bsource_blocks\b'
    for path, code in sources.items():
        if not path.startswith('compiler/src/') or re.search(r'(?:^|[/_])tests(?:\.rs$|/)', path):
            continue
        sites.extend(f'{path}:{code.count(chr(10), 0, match.start()) + 1}'
                     for match in re.finditer(pattern, code))
    sites = sorted(set(sites))
    return {'count': len(sites), 'sites': sites}

def split_destruction_route(sources):
    """Count the separate singleton executor and creature destruction proposal."""
    pattern = re.compile(r'\b(?:kernel_destroy_target|DestroyCreature)\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def dead_status_proposal_sites(sources):
    """Count the unproducible phase-out and life-freeze proposal sites."""
    pattern = re.compile(r'\b(?:PhaseOutControlled|PhaseOutTarget|FreezeLifeUntilNextTurn)\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def split_token_creation_route(sources):
    """Count separate proposal variants for recipe tokens and token copies."""
    pattern = re.compile(r'\b(?:CreateCreatureTokens|CreatePredefinedTokens|CreateTokenCopy)\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def split_tap_status_route(sources):
    """Count the separate singleton tap and untap executor and its callers."""
    pattern = re.compile(r'\bkernel_tap_one\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def dead_life_freeze_state_sites(sources):
    """Count the unproducible life lock and its capability."""
    pattern = re.compile(r'\b(?:life_frozen_until_next_turn|ControllerLifeFreezeV1)\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items()
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def split_entry_proposal_sites(sources):
    """Count the tapped and attached variants of battlefield movement."""
    pattern = re.compile(r'\b(?:EnterTapped|EnterAttached)\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def unselected_mana_payment_proposal_sites(sources):
    """Count the proposal that spends mana without a selected allocation."""
    pattern = re.compile(r'\bPayMana\b')
    sites = {f'{name}:{code.count(chr(10), 0, match.start()) + 1}'
             for name, code in sources.items() if name.startswith('core/src/')
             for match in pattern.finditer(code)}
    return {'count': len(sites), 'sites': sorted(sites)}


def dead_instruction_contracts(sources):
    operands = {'ActionRecipient', 'CascadeThreshold', 'CounterRecipient', 'EffectRecipient',
                'LibraryRemainder', 'LifeRecipient', 'ManaResolutionQuantity', 'PlayWindow',
                'SacrificeDamageAmount', 'TargetAmount', 'TargetAttribute'}
    recognizers = {'activated_source_keyword': 'keywords', 'impulse_play': 'candidate',
                   'resolution_mana': 'candidate'}
    names = [name for path, code in sources.items() if path.startswith('contracts/src/')
             for name in re.findall(r'\b(?:enum|struct|type)\s+(\w+)', code) if name in operands]
    names.extend(f'{module}::{function}' for module, function in recognizers.items()
                 if re.search(rf'\bfn\s+{function}\b', sources.get(f'contracts/src/{module}.rs', '')))
    return {'count': len(names), 'names': sorted(names)}


def retired_carriers(sources, file, declaration, owner, retired):
    code = sources.get(file, '')
    start = code.find(declaration)
    names = [] if start < 0 else sorted(
        f'{owner}::{name}' for name, _, _ in variants(body(code, start)) if name in retired)
    return {'count': len(names), 'names': names}


def guardrails(crates):
    crates = Path(crates)
    sources = {}
    literals = {}
    enums = defaultdict(list)
    mirror_sites = []
    unpermitted_builtins = []
    fingerprint = hashlib.sha256()
    enum_names = {'Cell', 'KeywordAbility', 'BuiltinId', 'Verb', 'DelayedEvent', 'ObjectSet', 'ManaSpendRestriction',
                  'ProposedEvent', 'EventOutcome', 'Facet', 'ZoneAction', 'Reason',
                  *SINGLE_PRODUCER_ENUMS, *CLOSED_KIR_VOCABULARY}
    for path in sorted(crates.glob('*/src/**/*.rs')):
        name = path.relative_to(crates).as_posix()
        raw = path.read_bytes()
        fingerprint.update(name.encode() + b'\0' + hashlib.sha256(raw).digest())
        code, strings, permits = rust_source(raw.decode())
        sources[name] = code
        literals[name] = strings
        for match in re.finditer(r'\benum\s+(\w+)', code):
            enum = match[1]
            if enum in KIR_VARIANT_ENUMS and not name.startswith('contracts/src/kir/'):
                continue
            if enum in enum_names or (name.startswith('core/src/engine/kir/') and enum.endswith('Stage')):
                opening = code.index('{', match.end()) + 1
                members = list(variants(body(code, match.end())))
                enums[enum].append((name, [member for member, _, _ in members]))
                if enum == 'BuiltinId':
                    unpermitted_builtins.extend(member for member, start, ident in members
                                                if not any(opening + start <= offset < opening + ident
                                                           for offset in permits))
        if name.startswith('compiler/src/'):
            mirror_sites.extend(f'{name}:{code.count(chr(10), 0, offset) + 1}'
                                for offset, literal in strings if 'shape outside the lowering mirror' in literal)

    declared_cells = one_enum(enums, 'Cell', optional=True)
    mana_restrictions = one_enum(enums, 'ManaSpendRestriction', optional=True)
    check_sources = '\n'.join(code for name, code in sources.items()
                              if name.startswith('contracts/src/kir/check/'))
    cell_references = set(re.findall(r'\bCell::(\w+)', check_sources))
    if cell_references - set(declared_cells):
        raise ValueError('found audited kernel cell references without declarations')
    cells = sorted(cell_references)

    kernel_path = 'core/src/engine/kir/mod.rs'
    kernel = sources.get(kernel_path)
    if kernel is None:
        raise ValueError(f'routing ladder source is missing: {kernel_path}')
    dispatch = re.search(r'\bfn execute_kernel\s*\(', kernel)
    if dispatch is None:
        raise ValueError(f'routing ladder dispatcher execute_kernel is missing in {kernel_path}')
    # Every `impl Instruction` block in the contracts crate declares recognizers.
    instruction_bodies = [
        body(code, match.start())
        for path, code in sorted(sources.items())
        if path.startswith('contracts/src/')
        for match in re.finditer(r'\bimpl Instruction\s*\{', code)
    ]
    if not instruction_bodies:
        raise ValueError('routing ladder recognizer declaration impl Instruction is missing in contracts/src/')

    routes = []
    # A pair is one distinct downstream executor reached directly by the
    # ladder that re-recognizes the forwarded Instruction, either through
    # a contract helper or by pattern matching the shape again.
    dispatch_body = body(kernel, dispatch.end())
    callees = set(re.findall(r'\bself\s*\.\s*(execute_\w+)\(', dispatch_body))
    recognizers = set(re.findall(r'\bfn (\w+)\(&self\)\s*->\s*(?:Option<|bool\b)',
                                 '\n'.join(instruction_bodies)))
    for name, code in sources.items():
        if not name.startswith('core/src/engine/'):
            continue
        specs = {match[1]: body(code, match.end())
                 for match in re.finditer(r'\bfn (\w+_spec)\s*\(', code)}
        for match in re.finditer(r'\bfn (execute_\w+)\s*\(', code):
            if match[1] not in callees:
                continue
            executor = body(code, match.end())
            signature = code[match.end():code.index('{', match.end())]
            # Some executors re-read a frame through a local shape
            # spec before invoking the same contract recognizer.
            spec_calls = set(re.findall(r'\bself\s*\.\s*(\w+_spec)\(', executor))
            inspected = executor + '\n' + '\n'.join(specs[spec] for spec in spec_calls & specs.keys())
            helpers = sorted(set(re.findall(r'\.(\w+)\(\)', inspected)) & recognizers)
            pattern = bool(re.search(r'\b(?:kernel!|Instruction::Kernel)', executor))
            # Set damage takes only a frame. Its local spec fetches the same
            # instruction from the frame and calls set_damage again.
            if (helpers or pattern) and ('Instruction' in signature or 'set_damage' in helpers):
                routes.append({'executor': match[1], 'source': name, 'helpers': helpers,
                               'matches_instruction_shape': pattern})

    # Track words from KeywordAbility and BuiltinId plus the explicit names
    # below, including named counters and procedures. Fight stays in the
    # full inventory as a rules verb outside this vocabulary.
    # DeathtouchWindowConsumed matches Deathtouch from KeywordAbility.
    # The E1 actuals migration must carry this scan over to canonical actuals
    # when it retires EventOutcome so the replacement variants stay visible.
    mechanics = set(one_enum(enums, 'KeywordAbility') + one_enum(enums, 'BuiltinId', optional=True))
    mechanics.update(('Cascade', 'Demonstrate', 'Hideaway', 'Proliferate',
                      'Dash', 'Dashed', 'Encore', 'Unearth', 'Myriad', 'Saga', 'Lore', 'Stun', 'Populate',
                      'Transform', 'Transformed', 'Scry', 'Scried', 'Surveil', 'Surveilled',
                      'Hybrid', 'Mulligan', 'Monarch', 'Initiative', 'Regenerate', 'Regenerated',
                      'Storm', 'Amass', 'LivingWeapon', 'ForMirrodin', 'JobSelect', 'Disturb'))
    groups = {}
    # Keep retired enums in the comparison so their historical rows can fall to zero.
    optional = {'DelayedEvent', 'ProposedEvent', 'EventOutcome', 'Facet', 'ZoneAction', 'Payment',
                'ReplacedEvent', 'EventChange', 'ReplacementUses'}
    for enum in (*KIR_VARIANT_ENUMS, 'DelayedEvent', 'ProposedEvent', 'EventOutcome', 'Facet',
                 'ZoneAction', 'Reason'):
        groups[enum] = one_enum(enums, enum, optional=enum in optional)
    groups['interpreter stages'] = [f'{name}::{enum}::{variant}'
                                    for enum, declarations in enums.items() if enum.endswith('Stage')
                                    for name, members in declarations for variant in members]

    def words(identifier):
        return ' '.join(re.findall(r'[A-Z][a-z]*|[a-z]+', identifier))

    mechanic_pattern = re.compile(r'\b(?:' + '|'.join(re.escape(words(m)) for m in sorted(mechanics)) + r')\b')

    names = {group: sorted(variant for variant in members if mechanic_pattern.search(words(variant.rsplit('::', 1)[-1])))
             for group, members in groups.items()}
    dead_effects = {'ProtectControllerUntilNextTurn', 'RemoveIndestructibleSet', 'ExileDamaged'}
    effect_carriers = retired_carriers(sources, 'core/src/engine/effects.rs',
                                      'enum ResolvedEffectKind', 'ResolvedEffectKind', dead_effects)
    visible_carriers = retired_carriers(sources, 'view/src/effects.rs',
                                       'visible_effects! {', 'VisibleEffect', dead_effects)
    quantity_modifications = one_enum(enums, 'QuantityModification', optional=True)
    single_producers = single_producer_kir_variants(
        sources, {**groups, 'QuantityModification': quantity_modifications})
    return {
        'source_sha256': fingerprint.hexdigest(),
        'kir_variants': kir_variant_inventory(sources),
        'kernel_cells': {'count': len(cells), 'names': cells, 'declared_total': len(declared_cells),
                         'declared_without_check_reference': sorted(set(declared_cells) - set(cells))},
        'undeclared_or_decomposable_builtins': {
            'count': len(unpermitted_builtins),
            'names': sorted(unpermitted_builtins),
        },
        'runtime_bridge_references': runtime_bridge_sites(crates, sources, literals),
        'library_continuation_block_copies': library_continuation_block_copies(sources),
        'runtime_private_library_continuation_sites': runtime_private_library_continuation_sites(sources),
        'runtime_specialist_replacement_sites': runtime_specialist_replacement_sites(sources),
        'worker_resume_ipc_sites': worker_resume_ipc_sites(crates),
        'compiler_wording_duplication': compiler_wording_duplication(sources),
        'compiler_step_table_sites': compiler_step_table_sites(sources),
        'compiler_trigger_dispatch_sites': compiler_trigger_dispatch_sites(sources, literals),
        'compiler_declared_clause_sites': compiler_declared_clause_sites(sources),
        'compiler_unproved_symbol_readings': compiler_unproved_symbol_readings(sources, literals),
        'compiler_raw_resolution_readers': compiler_raw_resolution_readers(sources),
        'compiler_raw_account_resolution_sites': compiler_raw_account_resolution_sites(sources, literals),
        'compiler_raw_printed_clause_sites': compiler_raw_printed_clause_sites(sources, literals),
        'compiler_raw_library_look_sites': compiler_raw_library_look_sites(sources, literals),
        'compiler_raw_library_shape_sites': compiler_raw_library_shape_sites(sources),
        'compiler_json_lowering_sites': compiler_json_lowering_sites(sources),
        'compiler_raw_operand_retirement_sites': compiler_raw_operand_retirement_sites(sources),
        'compiler_sentence_carrier_sites': compiler_sentence_carrier_sites(sources),
        'compiler_block_header_sites': compiler_block_header_sites(sources, literals),
        'compiler_raw_static_carrier_sites': compiler_raw_static_carrier_sites(sources),
        'compiler_serialized_field_admission_sites': compiler_serialized_field_admission_sites(sources),
        'compiler_r5_ingest_bridge_sites': compiler_r5_ingest_bridge_sites(sources, literals),
        'compiler_duplicate_archive_reader_sites': compiler_duplicate_archive_reader_sites(sources),
        'compiler_raw_reveal_prefix_sites': compiler_raw_reveal_prefix_sites(sources, literals),
        'compiler_raw_control_peel_sites': compiler_raw_control_peel_sites(sources, literals),
        'compiler_raw_restriction_sites': compiler_raw_restriction_sites(sources, literals),
        'compiler_raw_source_proof_sites': compiler_raw_source_proof_sites(sources, literals),
        'compiler_production_json_sites': compiler_production_json_sites(sources, literals),
        'compiler_raw_trigger_sites': compiler_raw_trigger_sites(sources, literals),
        'compiler_trigger_mirror_sites': compiler_trigger_mirror_sites(sources),
        'compiler_step_mirror_sites': compiler_step_mirror_sites(sources),
        'compiler_cost_mirror_sites': compiler_cost_mirror_sites(sources),
        'compiler_keyword_mirror_sites': compiler_keyword_mirror_sites(sources),
        'closed_delayed_event_variants': closed_delayed_event_variants(enums),
        'closed_object_sets': closed_object_sets(enums, sources),
        'split_destruction_route': split_destruction_route(sources),
        'compiler_source_action_sites': compiler_source_action_sites(sources),
        'compiler_source_search_sites': compiler_source_search_sites(sources),
        'dead_status_proposal_sites': dead_status_proposal_sites(sources),
        'split_token_creation_route': split_token_creation_route(sources),
        'split_tap_status_route': split_tap_status_route(sources),
        'dead_life_freeze_state_sites': dead_life_freeze_state_sites(sources),
        'split_entry_proposal_sites': split_entry_proposal_sites(sources),
        'unselected_mana_payment_proposal_sites': unselected_mana_payment_proposal_sites(sources),
        'dead_instruction_contracts': dead_instruction_contracts(sources),
        'dead_effect_carriers': {
            'count': effect_carriers['count'] + visible_carriers['count'],
            'names': effect_carriers['names'] + visible_carriers['names'],
        },
        'redundant_loss_trace_records': retired_carriers(
            sources, 'core/src/engine/api/event_vocabulary.rs', 'enum Event {', 'Event', {'PlayersLost'}),
        'sampled_world_shortcuts': sampled_world_shortcuts(sources),
        'closed_mana_restrictions': {'count': len(mana_restrictions), 'names': sorted(mana_restrictions)},
        'retired_cut_references': retired_cut_references(crates, sources, literals),
        'old_cut_whole_archive_sites': old_cut_whole_archive_sites(crates, sources),
        'closed_group_node_references': closed_group_sites(sources),
        'closed_kir_vocabulary': closed_kir_vocabulary(enums),
        'direct_kernel_routes': direct_kernel_routes(dispatch_body),
        'mirrored_shape_guards': {'count': len(mirror_sites), 'sites': mirror_sites},
        'routing_ladder_pairs': {'count': len(routes), 'pairs': sorted(routes, key=lambda row: row['executor'])},
        'mechanic_named_variants': {group: {'count': len(members), 'names': members,
                                           'all_variants': sorted(groups[group])}
                                    for group, members in names.items()},
        'single_producer_kir_variants': {'count': len(single_producers), 'sites': single_producers,
                                         'quantity_modifications': sorted(quantity_modifications)},
    }


if __name__ == '__main__':
    # Rust and binder guardrail counts for one tree. scripts/review_diff.py (a gate
    # phase) compares them with the merge base; every count must stay at or below base.
    # Usage: python3 -B scripts/rework_sweep_guardrails.py [locked-archive-name] > out.json
    import json
    import sys
    from pathlib import Path

    from inputs import current_archive, input_path

    archive = input_path(sys.argv[1]) if len(sys.argv) > 1 else current_archive()
    counts = {**guardrails(Path('packages/game-engine/crates')), **binder_guardrails(archive)}
    print(json.dumps(counts, indent=1, sort_keys=True, default=str))
