// Client decision coverage: every qualified wire shape has a web control and an
// answer. Reads qualified generated SDK contracts and pinned public evidence;
// never invokes Cargo, installs, fetches or changes pins.
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
import { schemaSha256 } from '../../game-server/sdk/scripts/protocol-schema.mjs';
const client = new URL('../', import.meta.url);
const sdk = new URL('../../game-server/sdk/', import.meta.url);
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
const readJSON = async (url) => JSON.parse(await readFile(url, 'utf8'));
const schemaBytes = await readFile(new URL('generated/protocol.schema.json', sdk));
if (schemaSha256(schemaBytes) !== schemaSha256(await readFile(new URL('schema/protocol.schema.json', sdk))))
  throw new Error('Inventory requires the tracked protocol export');
const generation = await readFile(new URL('generated/generation.json', sdk));
const build = await readJSON(new URL('dist/build.json', sdk));
if (
  hash(generation) !== build.generation_sha256 ||
  build.schema_sha256 !== schemaSha256(schemaBytes) ||
  JSON.parse(generation).bootstrap_schema_sha256 !== schemaSha256(await readFile(new URL('schema/bootstrap.schema.json', sdk)))
)
  throw new Error('Inventory SDK generation/build qualification mismatch');
for (const file of build.files)
  if (hash(await readFile(new URL(`dist/${file.path}`, sdk))) !== file.sha256)
    throw new Error('Inventory SDK artifact changed');
for (const source of build.sources)
  if (hash(await readFile(new URL(source.path, sdk))) !== source.sha256)
    throw new Error('Inventory SDK source changed');
const schema = JSON.parse(schemaBytes);
const openingProvenancePath = 'fixtures/foundations-opening/provenance.json';
const openingProvenanceBytes = await readFile(new URL(openingProvenancePath, client));
const provenance = JSON.parse(openingProvenanceBytes);
for (const file of provenance.files)
  if (hash(await readFile(new URL(`fixtures/foundations-opening/${file.path}`, client))) !== file.sha256)
    throw new Error('Inventory fixture provenance mismatch');
const controls = await readFile(new URL('web/src/decisions/controls.ts', client), 'utf8');
const ast = ts.createSourceFile('controls.ts', controls, ts.ScriptTarget.Latest, true);
function variants(definitions, name, tag) {
  return definitions[name].oneOf.map(row=>row.properties[tag].const).sort();
}
const defs = schema.$defs;
const shapes = variants(defs, 'Shape', 'shape');
const answers = variants(defs, 'Answer', 'answer');
for (const fn of ['decisionSurface', 'answerFor']) {
  const declaration = ast.statements.find((node) => ts.isFunctionDeclaration(node) && node.name?.text === fn);
  const dispatch = declaration?.body.statements.find((node) => ts.isSwitchStatement(node));
  const cases = dispatch?.caseBlock.clauses.map((clause) => clause.expression?.text).sort();
  if (JSON.stringify(cases) !== JSON.stringify(shapes)) throw Error('Incomplete shape dispatch in ' + fn);
}
// Cancel and Back are offered alongside a shape, never as shapes of their own.
// A combat declaration is answered with picks, one list per creature.
const answeredWith = { combat_distribute: 'distribute', declare: 'pick' };
const expectedAnswers = ['back', 'cancel', ...new Set(shapes.map(shape => answeredWith[shape] ?? shape))].sort();
if (JSON.stringify(expectedAnswers) !== JSON.stringify(answers)) throw Error('Shape and answer families differ');
console.log('Qualified inventory: ' + shapes.length + ' shapes, ' + answers.length + ' answers');
