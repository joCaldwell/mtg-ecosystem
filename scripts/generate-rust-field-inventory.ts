// Generate effect and event field admission from the pinned Rust decoder.
// The decoder's serde attributes and encoder arms define the archived keys.
import fs from "node:fs";

const directory = new URL("../packages/game-engine/crates/oracle-ast/src/", import.meta.url);
const source = fs.readFileSync(new URL("generated.rs", directory), "utf8");
const output = new URL("field_inventory.rs", directory);

interface Field {
  key: string;
  member: string;
  type: string;
  optional: boolean;
}

function body(header: string): string {
  const block = source.match(new RegExp(`^${header} \\{\\n([\\s\\S]*?)^\\}`, "m"));
  if (!block) throw new Error(`missing ${header}`);
  return block[1].trimEnd();
}

function fields(payload: string): Field[] {
  const result: Field[] = [];
  let rename: string | undefined;
  let optional = false;
  for (const line of body(`pub struct ${payload}`).split("\n").filter(Boolean)) {
    const renamed = line.match(/^    #\[serde\(rename = (".*")\)\]$/);
    if (renamed) {
      rename = JSON.parse(renamed[1]) as string;
    } else if (line === '    #[serde(skip_serializing_if = "Option::is_none")]') {
      optional = true;
    } else {
      const field = line.match(/^    pub (\S+): (.+),$/);
      if (!field || (optional && !field[2].startsWith("Option<")))
        throw new Error(`${payload}: unrecognized field ${line}`);
      result.push({ key: rename ?? field[1].replace(/^r#/, ""), member: field[1], type: field[2], optional });
      rename = undefined;
      optional = false;
    }
  }
  return result;
}

function inventory(name: "Effect", discriminant: string): string {
  const members = body(`pub enum ${name}`).split("\n").map(line => {
    const member = line.match(/^    (\w+)\(Box<(\w+)>\),$/);
    if (!member) throw new Error(`${name}: unrecognized variant ${line}`);
    return { variant: member[1], payload: member[2] };
  });
  const encoder = body(`impl ${name}`);
  const encoded = [...encoder.matchAll(/^            \w+::(\w+)\(member\) => (.+),$/gm)];
  if (encoded.length !== members.length) throw new Error(`${name}: unexpected encoder shape`);
  const encodings = new Map(encoded.map(([, variant, expression]) => [variant, expression]));
  const firstUnread: string[] = [];

  for (const { variant, payload } of members) {
    const expression = encodings.get(variant);
    const inserted = new Map<string, string>();
    if (expression !== "serde_json::to_value(member).map_err(|e| e.to_string())") {
      const literalTags = expression?.match(/^tagged_value\(member, &\[(.+)\]\)$/)?.[1];
      if (!literalTags) throw new Error(`${name}::${variant}: unrecognized encoder`);
      const tuples = [...literalTags.matchAll(/\(("(?:[^"\\]|\\.)*"), ("(?:[^"\\]|\\.)*")\)/g)];
      if (tuples.map(([tuple]) => tuple).join(", ") !== literalTags)
        throw new Error(`${name}::${variant}: unrecognized inserted fields ${literalTags}`);
      for (const [, key, value] of tuples) {
        inserted.set(JSON.parse(key), JSON.parse(value));
      }
    }

    const payloadFields = fields(payload);
    const tag = inserted.get(discriminant);
    const tagField = payloadFields.find(field => field.key === discriminant && !field.optional);
    if (tag === undefined && !tagField)
      throw new Error(`${name}::${variant}: missing required ${discriminant}`);
    const present = new Map(payloadFields.filter(field => field.key !== discriminant).map(field => [
      field.key,
      field.optional ? `member.${field.member}.is_some().then_some(${JSON.stringify(field.key)})` : `Some(${JSON.stringify(field.key)})`,
    ]));
    for (const key of inserted.keys()) {
      if (key !== discriminant) present.set(key, `Some(${JSON.stringify(key)})`);
    }
    const names = [...present.keys()].sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
    if (!names.length) {
      firstUnread.push(`            Self::${variant}(_) => None,`);
      continue;
    }
    const binding = names.some(key => present.get(key)!.startsWith("member.")) ? "member" : "_";
    firstUnread.push(`            Self::${variant}(${binding}) => first_unread(&[\n` +
      names.map(key => `                ${present.get(key)},`).join("\n") + "\n            ], read),");
  }
  return `impl ${name} {
    /// The first present archive key, in sorted order, that the lowerer does
    /// not read. The discriminant itself is already read by dispatch.
    pub fn first_unread_field(&self, read: &[&str]) -> Option<&'static str> {
        match self {
${firstUnread.join("\n")}
        }
    }
}`;
}

// An event's lowerer takes each printed field out as it reads it.
function happened(): string {
  const members = fields("Happened").filter(field => field.key !== "act");
  if (members.some(field => !field.optional)) throw new Error("Happened: a field besides its act is required");
  const target = (type: string) => type.replace(/^Option<(.+)>$/, "$1").replace(/^Box<(.+)>$/, "$1").replace(/^Vec<(.+)>$/, "[$1]");
  return `/// The printed fields of an event, each taken out as its lowerer reads it.
#[derive(Clone, Copy)]
pub struct HappenedFields<'a> {
${members.map(field => `    pub ${field.member}: Option<&'a ${target(field.type)}>,`).join("\n")}
}

impl Happened {
    pub fn fields(&self) -> HappenedFields<'_> {
        HappenedFields {
${members.map(field => `            ${field.member}: self.${field.member}${/^Option<(Box|Vec)</.test(field.type) ? ".as_deref()" : ".as_ref()"},`).join("\n")}
        }
    }
}

impl HappenedFields<'_> {
    /// The fields no one took, by their names here.
    pub fn left(&self) -> impl Iterator<Item = &'static str> {
        [
${members.map(field => `            self.${field.member}.is_some().then_some("${field.member}"),`).join("\n")}
        ].into_iter().flatten()
    }
}`;
}

const generated = `// @generated by scripts/generate-rust-field-inventory.ts; do not edit.
use super::{generated::*, True};

fn first_unread(fields: &[Option<&'static str>], read: &[&str]) -> Option<&'static str> {
    fields.iter().copied().flatten().find(|field| !read.contains(field))
}

${inventory("Effect", "effect")}

${happened()}
`;
if (process.argv.includes("--check")) {
  if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== generated) {
    console.error("oracle-ast/src/field_inventory.rs is stale; run: node scripts/generate-rust-field-inventory.ts");
    process.exitCode = 1;
  }
} else {
  fs.writeFileSync(output, generated);
}
