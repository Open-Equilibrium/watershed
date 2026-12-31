#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { mkdtempDisposableSync, writeFileSync } from "node:fs";
import { registerHooks, stripTypeScriptTypes } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { lockLines } from "./locked-download.mjs";

const SHAPE = Symbol("shape");
const file = new URL("../meta-harness/t3-fields.json", import.meta.url);
const ANY = "?";
const shapeOf = schema => {
  const shape = schema?.[SHAPE] ?? ANY;
  return typeof shape === "function" ? shape() : shape;
};
const schema = (shape, own = {}) => new Proxy(class {}, {
  get: (target, name) => {
    if (name === SHAPE) return shape;
    if (name === "prototype") return target.prototype;
    if (name in own) return own[name];
    if (name === "make") return value => value;
    if (name === "pipe") return (...steps) => steps.reduce((self, step) => step(self), schema(shape, own));
    return () => schema(shape, own);
  },
  apply: (_, __, [given]) => given?.[SHAPE] ? given : schema(shape, own),
});
const other = new Proxy(class {}, {
  get: (target, name) => ({ [SHAPE]: undefined, prototype: target.prototype, [Symbol.toPrimitive]: () => "" })[name]
    ?? (name === SHAPE ? undefined : other),
  apply: () => other,
});
const struct = fields => schema({ fields }, { ast: { propertySignatures: Object.entries(fields).map(([name, field]) => ({ name, type: field.ast })) }, fields, mapFields: change => struct(change(fields)) });
const union = members => schema({ union: members }, { members });
const words = (...literals) => schema({ words: literals }, { ast: { literal: literals[0] }, literal: literals[0], literals });
const same = inner => inner;
const known = {
  Struct: struct,
  TaggedStruct: (tag, fields) => struct({ _tag: words(tag), ...fields }),
  StructWithRest: same,
  Union: union,
  Literal: words,
  Literals: literals => words(...literals),
  Array: items => schema({ items }),
  NonEmptyArray: items => schema({ items }),
  Option: value => struct({ _tag: words("None", "Some"), value }),
  Record: (_, values) => schema({ values }),
  suspend: inner => schema(() => shapeOf(inner())),
  decodeTo: target => self => shapeOf(self) === ANY && target?.[SHAPE] ? target : self,
  ...Object.fromEntries(["optional", "optionalKey", "NullOr", "UndefinedOr", "mutable", "toType", "toCodecJson"]
    .map(name => [name, same])),
  ...Object.fromEntries(["String", "NonEmptyString", "TemplateLiteral", "DateTimeUtc", "DateTimeUtcFromString",
    "RedactedFromValue", "fromJsonString"].map(name => [name, schema("string")])),
  ...Object.fromEntries(["Number", "Int", "Uint", "Finite", "DurationFromMillis"].map(name => [name, schema("number")])),
  Boolean: schema("boolean"),
};
const requests = {};
const described = (tag, { payload, success } = {}) => {
  requests[tag] = { sent: payload?.[SHAPE] ? payload : struct(payload ?? {}), answer: success };
  return other;
};
const effects = {
  Schema: new Proxy(known, { get: (all, name) => all[name] ?? schema(ANY) }),
  Struct: {
    omit: names => fields => Object.fromEntries(Object.entries(fields).filter(([name]) => !names.includes(name))),
    pick: names => fields => Object.fromEntries(names.map(name => [name, fields[name]])),
    assign: more => fields => ({ ...fields, ...more }),
    map: change => fields => Object.fromEntries(Object.entries(fields).map(([name, field]) => [name, change(field)])),
    mapPick: (names, change) => fields =>
      ({ ...fields, ...Object.fromEntries(names.map(name => [name, change(fields[name])])) }),
  },
  SchemaAST: {
    toEncoded: same,
    isObjects: ast => ast.propertySignatures?.length >= 0,
    isLiteral: ast => "literal" in ast,
  },
  Rpc: { make: described },
  HttpApiEndpoint: new Proxy({}, { get: () => (_, path, parts) => described(path, parts) }),
};
globalThis.t3Effect = name => effects[name] ?? other;
registerHooks({
  load: (url, context, next) => url.endsWith(".ts")
    ? {
      format: "module",
      shortCircuit: true,
      source: stripTypeScriptTypes(next(url, { ...context, format: "module" }).source.toString())
        .replace(/^import \* as (\w+) from "effect\/(?:[\w-]+\/)*(\w+)";/gm, "const $1 = t3Effect(\"$2\");")
        .replace(/^import \{ (\w+) \} from "effect";/gm, "const $1 = t3Effect(\"$1\");"),
    }
    : next(url, context),
});

const seen = new Map();
const shared = [];
const plain = part => {
  const shape = shapeOf(part);
  if (typeof shape === "string") return shape;
  if (shape.words) {
    const [first, ...more] = shape.words;
    return typeof first !== "string" || more.length ? typeof first : `=${first}`;
  }
  if (shape.items) return { "[]": plain(shape.items) };
  if (shape.values) return { "{}": plain(shape.values) };
  if (shape.union) return shape.union.map(plain);
  if (!seen.has(shape.fields)) {
    seen.set(shape.fields, shared.push(null) - 1);
    shared[seen.get(shape.fields)] = Object.fromEntries(
      Object.entries(shape.fields).map(([name, field]) => [name, plain(field)]));
  }
  return seen.get(shape.fields);
};

const lock = new Map(lockLines(new URL("../meta-harness/t3.lock", import.meta.url)));
const [version, commit] = [lock.get("version"), lock.get("source")];
using folder = mkdtempDisposableSync(join(tmpdir(), "t3-source-"));
const git = (...args) => execFileSync("git", ["-C", folder.path, ...args], { encoding: "utf8" }).trim();
git("init", "--quiet");
git("fetch", "--quiet", "--depth=1", "https://github.com/pingdotgg/t3code", `refs/tags/v${version}`);
const tagged = git("rev-parse", "FETCH_HEAD^{commit}");
if (tagged !== commit) throw new Error(`T3 ${version} is commit ${tagged}, but t3.lock pins source ${commit}`);
git("checkout", "--quiet", commit, "--", "packages/contracts/src");
for (const module of ["rpc", "environmentHttp"]) {
  await import(pathToFileURL(join(folder.path, `packages/contracts/src/${module}.ts`)));
}
const lines = (all, line) => all.map(line).join(",\n");
writeFileSync(file, `{"version": "${version}", "source": "${commit}", "requests": {
${lines(Object.entries(requests).sort(), ([tag, { sent, answer }]) =>
    `"${tag}": ${JSON.stringify({ sent: plain(sent), answer: plain(answer) })}`)}
}, "shared": [
${lines(shared, fields => JSON.stringify(fields))}
]}
`);
