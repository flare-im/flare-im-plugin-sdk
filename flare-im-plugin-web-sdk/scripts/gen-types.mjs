#!/usr/bin/env node
// Generates src/types.gen.ts and dev-host/bridge-methods.gen.json from the JSON Schemas the
// protocol crate exports into ../schema (plugin_bridge.schema.json, plugin_web_bundle.schema.json).
// A deliberately small JSON-Schema-to-TypeScript emitter: it covers what schemars writes for the
// bridge (objects, arrays, enums, consts, oneOf/anyOf unions, nullable types, $defs references).
// `--check` fails when the committed output differs instead of writing it.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..");
const schemaDir = process.env.FLARE_PLUGIN_SCHEMA_DIR ?? join(root, "..", "schema");
const bridge = JSON.parse(readFileSync(join(schemaDir, "plugin_bridge.schema.json"), "utf8"));
const bundle = JSON.parse(readFileSync(join(schemaDir, "plugin_web_bundle.schema.json"), "utf8"));
const check = process.argv.includes("--check");

function write(path, content) {
  if (check) {
    let current;
    try {
      current = readFileSync(path, "utf8");
    } catch {
      current = undefined;
    }
    if (current !== content) {
      console.error(`generated output out of date: ${path}`);
      process.exitCode = 1;
    }
    return;
  }
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

const identifier = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
const key = (name) => (identifier.test(name) ? name : JSON.stringify(name));

function comment(text, indent = "") {
  if (!text) return "";
  const lines = text
    .replace(/\*\//g, "*\\/")
    // Rustdoc intra-doc links read as plain names in TypeScript.
    .replace(/\[`([^`]+)`\]/g, "`$1`")
    .split("\n");
  if (lines.length === 1) return `${indent}/** ${lines[0]} */\n`;
  return `${indent}/**\n${lines.map((l) => `${indent} *${l ? ` ${l}` : ""}`).join("\n")}\n${indent} */\n`;
}

/** The TypeScript type of a schema, inline. Named definitions are referenced, never inlined. */
function typeOf(schema, indent = "") {
  if (schema === true || schema === undefined) return "unknown";
  if (schema === false) return "never";
  if (schema.$ref) return schema.$ref.replace(/^#\/\$defs\//, "");
  if (schema.const !== undefined) return JSON.stringify(schema.const);
  if (schema.enum) return schema.enum.map((v) => JSON.stringify(v)).join(" | ");
  const union = schema.oneOf ?? schema.anyOf;
  if (union) return [...new Set(union.map((s) => typeOf(s, indent)))].join(" | ");
  const types = Array.isArray(schema.type) ? schema.type : schema.type ? [schema.type] : [];
  if (types.length === 0) {
    if (schema.properties) return objectType(schema, indent);
    return "unknown";
  }
  return types
    .map((t) => {
      switch (t) {
        case "string":
          return "string";
        case "integer":
        case "number":
          return "number";
        case "boolean":
          return "boolean";
        case "null":
          return "null";
        case "array": {
          const item = typeOf(schema.items, indent);
          return /[|&]/.test(item) ? `Array<${item}>` : `${item}[]`;
        }
        case "object":
          return objectType(schema, indent);
        default:
          throw new Error(`unsupported schema type ${t}`);
      }
    })
    .join(" | ");
}

function objectType(schema, indent) {
  const properties = schema.properties ?? {};
  const required = new Set(schema.required ?? []);
  const names = Object.keys(properties);
  const extra = schema.additionalProperties;
  if (names.length === 0) {
    if (extra === false) return "Record<string, never>";
    if (extra === undefined || extra === true) return "Record<string, unknown>";
    return `Record<string, ${typeOf(extra, indent)}>`;
  }
  const inner = `${indent}  `;
  const lines = names.map((name) => {
    const property = properties[name];
    const optional = required.has(name) ? "" : "?";
    return `${comment(property.description, inner)}${inner}${key(name)}${optional}: ${typeOf(property, inner)};`;
  });
  if (extra && extra !== false && extra !== true) {
    lines.push(`${inner}[key: string]: ${typeOf(extra, inner)};`);
  } else if (extra === true) {
    lines.push(`${inner}[key: string]: unknown;`);
  }
  return `{\n${lines.join("\n")}\n${indent}}`;
}

function declaration(name, schema) {
  const isObject =
    (schema.type === "object" || (!schema.type && schema.properties)) && schema.properties;
  if (isObject) {
    return `${comment(schema.description)}export interface ${name} ${objectType(schema, "")}\n`;
  }
  return `${comment(schema.description)}export type ${name} = ${typeOf(schema, "")};\n`;
}

const defs = new Map();
for (const [name, schema] of Object.entries(bridge.$defs)) defs.set(name, schema);
for (const [name, schema] of Object.entries(bundle.$defs ?? {})) {
  // Key order differs between the two files; the emitted type is what has to agree.
  if (defs.has(name) && typeOf(defs.get(name)) !== typeOf(schema)) {
    throw new Error(`${name} differs between the bridge and the bundle schema`);
  }
  defs.set(name, schema);
}

const { $defs: _bridgeDefs, ...envelopeRest } = bridge;
const envelope = Object.fromEntries(
  Object.entries(envelopeRest).filter(([k]) => !k.startsWith("x-") && k !== "$schema"),
);
const { $defs: _bundleDefs, $schema: _s, ...bundleManifest } = bundle;

const methods = bridge["x-flare-bridge-methods"];
const events = bridge["x-flare-bridge-events"];
const errorKeys = bridge["x-flare-bridge-error-keys"];
const version = bridge["x-flare-bridge-version"];
const maxBatchRequests = bridge.$defs.PluginBatchParams.properties.requests.maxItems;
for (const [name, method] of Object.entries(methods)) {
  for (const ref of [method.params, method.result]) {
    if (ref && !defs.has(ref)) throw new Error(`${name} names unknown type ${ref}`);
  }
}

const out = [];
out.push(
  "// GENERATED by scripts/gen-types.mjs from schema/plugin_bridge.schema.json and\n" +
    "// schema/plugin_web_bundle.schema.json. Do not edit by hand: change the protocol crate,\n" +
    "// regenerate the schemas, then run `npm run gen:types`.\n",
);
out.push("/* eslint-disable */\n");
out.push(`/** The bridge version this SDK speaks. */\nexport const BRIDGE_VERSION = ${version} as const;\n`);
out.push(`/** Maximum GETs in one batch. */\nexport const MAX_PLUGIN_BATCH_REQUESTS = ${maxBatchRequests} as const;\n`);
for (const name of [...defs.keys()].sort()) out.push(declaration(name, defs.get(name)));
out.push(declaration("BridgeEnvelope", { ...envelope, description: bridge.description }));
out.push(declaration("BundleManifest", bundleManifest));

const sortedMethods = Object.keys(methods).sort();
out.push("/** Every bridge method: its parameters and its result. */");
out.push(
  `export interface BridgeMethodMap {\n${sortedMethods
    .map((name) => {
      const m = methods[name];
      return `  ${JSON.stringify(name)}: { params: ${m.params ?? "Record<string, never>"}; result: ${m.result ?? "null"} };`;
    })
    .join("\n")}\n}\n`,
);
out.push("export type BridgeMethodName = keyof BridgeMethodMap;\n");
out.push(
  "/** What a method needs: a bridge permission, a granted capability (`capability`) or nothing. */\n" +
    "export type BridgeMethodNeed = BridgePermission | \"capability\" | null;\n",
);
out.push(
  "export interface BridgeMethodInfo {\n  readonly need: BridgeMethodNeed;\n  /** Counts against the concurrent operations limit. */\n  readonly operation: boolean;\n  /** The bridge version that added it. */\n  readonly since: number;\n}\n",
);
out.push(
  `export const BRIDGE_METHODS: { readonly [M in BridgeMethodName]: BridgeMethodInfo } = {\n${sortedMethods
    .map((name) => {
      const m = methods[name];
      return `  ${JSON.stringify(name)}: { need: ${JSON.stringify(m.permission)}, operation: ${m.operation}, since: ${m.since} },`;
    })
    .join("\n")}\n};\n`,
);
const sortedEvents = Object.keys(events).sort();
out.push("/** Every event topic and its payload. */");
out.push(
  `export interface BridgeEventMap {\n${sortedEvents
    .map((name) => `  ${JSON.stringify(name)}: ${events[name] ?? "Record<string, never>"};`)
    .join("\n")}\n}\n`,
);
out.push(`export const BRIDGE_EVENTS = ${JSON.stringify(sortedEvents)} as const;\n`);
const sortedErrors = Object.keys(errorKeys).sort();
out.push("/** The kit string key of each error code. */");
out.push(
  `export const BRIDGE_ERROR_KEYS: { readonly [C in BridgeErrorCode]: string } = {\n${sortedErrors
    .map((code) => `  ${code}: ${JSON.stringify(errorKeys[code])},`)
    .join("\n")}\n};\n`,
);

const native = defs.get("NativeCapability");
const nativeCapabilities = (native.oneOf ?? [native]).flatMap((variant) => variant.enum ?? [variant.const]);
if (!nativeCapabilities.every((name) => typeof name === "string")) {
  throw new Error("NativeCapability must contain only wire names");
}
write(join(root, "src", "types.gen.ts"), out.join("\n"));
write(
  join(root, "dev-host", "bridge-methods.gen.json"),
  `${JSON.stringify(
    {
      version,
      maxBatchRequests,
      nativeCapabilities,
      methods: Object.fromEntries(
        sortedMethods.map((name) => [
          name,
          { need: methods[name].permission, operation: methods[name].operation, since: methods[name].since },
        ]),
      ),
      events: sortedEvents,
      errorKeys: Object.fromEntries(sortedErrors.map((c) => [c, errorKeys[c]])),
    },
    null,
    2,
  )}\n`,
);
