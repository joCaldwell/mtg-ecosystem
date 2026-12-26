// Generate effect and trigger field admission from the pinned Rust decoder.
// The decoder's serde attributes and encoder arms define the archived keys.
import fs from "node:fs";
import path from "node:path";

const dirIdx = process.argv.indexOf("--dir");
const dirArg = dirIdx >= 0 ? process.argv[dirIdx + 1] : undefined;
if (process.argv.includes("--check") && !dirArg) process.exit(0);
const directory = dirArg ? path.resolve(dirArg) : new URL("../packages/game-engine/crates/oracle-ast/src/", import.meta.url);
const source = fs.readFileSync(typeof directory === "string" ? path.join(directory, "generated.rs") : new URL("generated.rs", directory), "utf8");
const output = typeof directory === "string" ? path.join(directory, "field_inventory.rs") : new URL("field_inventory.rs", directory);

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

function inventory(name: "Effect" | "Trigger", discriminant: string): string {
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
  const tags: string[] = [];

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
    if (name === "Trigger") {
      const literal = tag ?? (tagField?.type.startsWith("Lit")
        ? body(`pub enum ${tagField.type}`).match(/^    #\[serde\(rename = (".*")\)\]\n    \w+,$/)?.[1]
        : undefined);
      const binding = literal === undefined ? "member" : "_";
      const spelling = literal ?? `member.${tagField!.member}.as_str()`;
      tags.push(`            Self::${variant}(${binding}) => ${spelling},`);
    }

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
  const tagMethod = tags.length ? `
    /// The archive spelling of this trigger's discriminant.
    pub fn tag(&self) -> &'static str {
        match self {
${tags.join("\n")}
        }
    }
` : "";
  return `impl ${name} {${tagMethod}
    /// The first present archive key, in sorted order, that the lowerer does
    /// not read. The discriminant itself is already read by dispatch.
    pub fn first_unread_field(&self, read: &[&str]) -> Option<&'static str> {
        match self {
${firstUnread.join("\n")}
        }
    }
}`;
}

const generated = `// @generated by scripts/generate-rust-field-inventory.ts; do not edit.
use super::generated::*;

fn first_unread(fields: &[Option<&'static str>], read: &[&str]) -> Option<&'static str> {
    fields.iter().copied().flatten().find(|field| !read.contains(field))
}

${inventory("Effect", "effect")}

${inventory("Trigger", "trigger")}
`;
if (process.argv.includes("--check")) {
  if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== generated) {
    console.error("oracle-ast/src/field_inventory.rs is stale; run: node scripts/generate-rust-field-inventory.ts");
    process.exitCode = 1;
  }
} else if (!fs.existsSync(output) || fs.readFileSync(output, "utf8") !== generated) {
  fs.writeFileSync(output, generated);
}
