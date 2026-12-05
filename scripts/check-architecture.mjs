#!/usr/bin/env node
// Architecture guard. Fails when the code breaks an architecture rule, so the structure cannot
// drift back one unreviewed change at a time. Run with `npm run check:arch`.
//
// Each rule has a number (R1, R2, …), says what it protects, and its violations say what to do
// instead. Keep the rules cheap and textual: this is a tripwire, not a type checker.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = new URL("../", import.meta.url).pathname;
const RUST = join(ROOT, "src-tauri/src");
const TS = join(ROOT, "src");

function walk(dir, filter = () => true) {
  return readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) return walk(path, filter);
    return filter(path) ? [path] : [];
  });
}
const rel = (path) => relative(ROOT, path);
const rustFiles = (sub = "") => walk(join(RUST, sub), (p) => p.endsWith(".rs"));
const tsFiles = (sub = "") => walk(join(TS, sub), (p) => /\.(ts|tsx)$/.test(p) && !p.includes("__tests__"));
const read = (path) => readFileSync(path, "utf8");

/** The rules. `check` returns a list of violation strings. */
const rules = [];
const rule = (id, description, check) => rules.push({ id, description, check });

// ── Rust: dependency direction ───────────────────────────────────────────────────────────────

const FOUNDATION = ["models", "error.rs", "state.rs", "events.rs"].map((p) => join(RUST, p));

rule("R1", "models/, error.rs, state.rs, events.rs import nothing from services/ or commands/", () => {
  const files = FOUNDATION.flatMap((p) => (statSync(p).isDirectory() ? rustFiles(rel(p).slice("src-tauri/src/".length)) : [p]));
  return files
    .map((file) => [file, [...read(file).matchAll(/\bcrate::(services|commands)\b/g)]])
    .filter(([, hits]) => hits.length)
    .map(([file]) => `${rel(file)} reaches up into services/ or commands/`);
});

rule("R2", "services/ never imports commands/", () =>
  rustFiles("services")
    .filter((file) => /\bcrate::commands\b/.test(read(file)))
    .map((file) => `${rel(file)} imports crate::commands`),
);

/** The services that legitimately hold an AppHandle: the download walk (progress events), the
 * Weibo access (pacing and session in AppState), and the AI key file (app data dir). */
const SERVICES_WITH_TAURI = new Set([
  "pipeline.rs",
  "profile/ai_key.rs",
  "profile/mod.rs",
  "weibo/current_user.rs",
  "weibo/http.rs",
  "weibo/login_window.rs",
  "weibo/mod.rs",
  "weibo/session.rs",
]);

rule("R3", "services/ touch tauri:: only where an AppHandle is genuinely needed", () =>
  rustFiles("services")
    .filter((file) => /\btauri::/.test(read(file)))
    .filter((file) => !SERVICES_WITH_TAURI.has(relative(join(RUST, "services"), file)))
    .map((file) => `${rel(file)} references tauri::; keep business logic free of the window runtime`),
);

rule("R4", "#[tauri::command] lives only in commands/", () =>
  rustFiles()
    .filter((file) => !rel(file).includes("/src/commands/"))
    .filter((file) => /#\[tauri::command\]/.test(read(file)))
    .map((file) => `${rel(file)} declares a Tauri command outside commands/`),
);

rule("R5", 'events are named by the constants in events.rs, never by an emit("literal")', () =>
  rustFiles()
    .flatMap((file) => [...read(file).matchAll(/\.emit\(\s*"([^"]+)"/g)].map((m) => `${rel(file)}: emit("${m[1]}")`)),
);

rule("R12", "Weibo endpoint paths live only in services/weibo/", () =>
  rustFiles()
    .filter((file) => !rel(file).includes("/src/services/weibo/"))
    .filter((file) => /["`]\/ajax\/|weibo\.com\/u\//.test(read(file)) && !rel(file).endsWith("services/post.rs"))
    .map((file) => `${rel(file)} hard-codes a Weibo endpoint`),
);

rule("R16", "export stays offline: no reqwest, weibo client, or image downloads in export code", () => {
  const files = [...rustFiles("services/export"), join(RUST, "commands/export.rs")];
  return files
    .filter((file) => /\breqwest\b|\bservices::weibo\b|\bservices::image_store\b/.test(read(file)))
    .map((file) => `${rel(file)} imports network code; export must read only from crate::services::cache`);
});

rule("R18", "every Weibo HTTP call goes through services/weibo/http.rs so throttling and error classification are shared", () =>
  rustFiles("services/weibo")
    .filter((file) => !file.endsWith("/services/weibo/http.rs"))
    .filter((file) => /\breqwest\b|\bget_client\s*\(/.test(read(file)))
    .map((file) => `${rel(file)} bypasses WeiboHttp; send Weibo requests through services/weibo/http.rs`),
);

// ── TypeScript: boundaries ───────────────────────────────────────────────────────────────────

rule("R7", "only src/lib/tauri-bridge.ts imports @tauri-apps/*", () =>
  tsFiles()
    .filter((file) => !file.endsWith("/lib/tauri-bridge.ts"))
    .filter((file) => /from\s+"@tauri-apps\//.test(read(file)))
    .map((file) => `${rel(file)} imports @tauri-apps directly; go through lib/tauri-bridge.ts`),
);

rule("R8", "src/types/contracts.ts is types only", () => {
  const file = join(TS, "types/contracts.ts");
  return /^import\s/m.test(read(file)) ? [`${rel(file)} must not import anything`] : [];
});

rule("R9", "the reducer stays pure: no bridge, no React", () => {
  const file = join(TS, "state/wizard-reducer.ts");
  const bad = [...read(file).matchAll(/from\s+"([^"]+)"/g)].map((m) => m[1]).filter((spec) => /tauri-bridge|react/.test(spec));
  return bad.map((spec) => `${rel(file)} imports ${spec}`);
});

rule("R15", "only src/lib/local-storage.ts accesses localStorage directly", () =>
  tsFiles()
    .filter((file) => !file.endsWith("/lib/local-storage.ts"))
    .filter((file) => /\blocalStorage\s*\./.test(read(file)))
    .map((file) => `${rel(file)} accesses localStorage directly; go through lib/local-storage.ts`),
);

// ── The IPC contract, checked from both sides ────────────────────────────────────────────────

function camel(name) {
  return name.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
}

/** Command names and argument names as the Rust side declares them. */
function rustCommands() {
  const commands = new Map();
  for (const file of rustFiles("commands")) {
    const source = read(file);
    const pattern = /#\[tauri::command\]\s+pub\s+(?:async\s+)?fn\s+(\w+)\s*\(([^)]*)\)/g;
    for (const [, name, params] of source.matchAll(pattern)) {
      // `app: tauri::AppHandle` and `state: State<'_, AppState>` are injected by Tauri, not passed by the window.
      const explicit = params.replace(/\b(app|state)\s*:\s*(tauri::AppHandle(?:<[^>]*>)?|State<[^>]*>)/g, "");
      const args = explicit
        .split(",")
        .map((param) => param.trim())
        .filter(Boolean)
        .map((param) => camel(param.split(":")[0].trim()));
      commands.set(name, args);
    }
  }
  return commands;
}

/** Command names and argument names as the window invokes them. */
function tsCommands() {
  const commands = new Map();
  const source = read(join(TS, "lib/tauri-bridge.ts"));
  const pattern = /invoke(?:<[^>]*>)?\(\s*"(\w+)"\s*(?:,\s*\{([^}]*)\})?\s*\)/g;
  for (const [, name, args] of source.matchAll(pattern)) {
    const keys = (args ?? "")
      .split(",")
      .map((arg) => arg.trim())
      .filter(Boolean)
      .map((arg) => arg.split(":")[0].trim());
    commands.set(name, keys);
  }
  return commands;
}

rule("R10", "every command the window invokes exists with the same name and arguments in commands/", () => {
  const rust = rustCommands();
  const ts = tsCommands();
  const violations = [];
  const registered = new Set(
    [...read(join(RUST, "lib.rs")).matchAll(/^\s*(?:commands::)?(\w+),\s*$/gm)].map((m) => m[1]),
  );
  for (const [name, args] of ts) {
    const expected = rust.get(name);
    if (!expected) violations.push(`tauri-bridge invokes "${name}", which no #[tauri::command] defines`);
    else if (expected.join() !== args.join()) {
      violations.push(`"${name}" is invoked with {${args.join(", ")}} but declared with (${expected.join(", ")})`);
    }
    if (!registered.has(name)) violations.push(`"${name}" is not listed in lib.rs generate_handler!`);
  }
  for (const name of rust.keys()) {
    if (!ts.has(name)) violations.push(`command "${name}" exists but the window never invokes it`);
    if (!registered.has(name)) violations.push(`"${name}" is not listed in lib.rs generate_handler!`);
  }
  return violations;
});

rule("R11", "the events the window listens for are exactly the constants in events.rs", () => {
  const rustEvents = new Set(
    [...read(join(RUST, "events.rs")).matchAll(/pub const \w+: &str = "([^"]+)"/g)].map((m) => m[1]),
  );
  const tsEvents = new Set(
    [...read(join(TS, "lib/tauri-bridge.ts")).matchAll(/\blisten(?:<[^>]*>)?\(\s*"([^"]+)"/g)].map((m) => m[1]),
  );
  const violations = [];
  for (const name of tsEvents) if (!rustEvents.has(name)) violations.push(`the window listens for "${name}", which the backend never sends`);
  for (const name of rustEvents) if (!tsEvents.has(name)) violations.push(`the backend sends "${name}", which the window never listens for`);
  return violations;
});

function applySerdeRenameAll(variant, renameAll) {
  if (!renameAll) return variant;
  const words = variant.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase().split(" ");
  if (renameAll === "kebab-case") return words.join("-");
  if (renameAll === "snake_case") return words.join("_");
  if (renameAll === "camelCase") return words[0] + words.slice(1).map((w) => w[0].toUpperCase() + w.slice(1)).join("");
  return variant;
}

function rustEnumWireValues(file, enumName) {
  const source = read(file);
  const match = source.match(
    new RegExp(`((?:#\\[[^\\]]+\\]\\s*)*)pub\\s+enum\\s+${enumName}\\s*\\{([^}]*)\\}`),
  );
  if (!match) return null;
  const [, attrs, body] = match;
  const renameAll = attrs.match(/rename_all\s*=\s*"([^"]+)"/)?.[1] ?? null;
  const values = [];
  let pendingRename = null;
  for (const rawLine of body.split("\n")) {
    const line = rawLine.replace(/\/\/.*$/, "").trim();
    if (!line) continue;
    const rename = line.match(/^#\[serde\(rename\s*=\s*"([^"]+)"\)\]/);
    if (rename) {
      pendingRename = rename[1];
      continue;
    }
    if (line.startsWith("#[")) continue;
    const variant = line.match(/^(\w+)\s*,?$/);
    if (variant) {
      values.push(pendingRename ?? applySerdeRenameAll(variant[1], renameAll));
      pendingRename = null;
    }
  }
  return values;
}

function tsUnionValues(typeName) {
  const source = read(join(TS, "types/contracts.ts"));
  const match = source.match(new RegExp(`export\\s+type\\s+${typeName}\\s*=([\\s\\S]*?);`));
  if (!match) return null;
  return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

rule("R17", "shared wire enum literals in contracts.ts match Rust serde renames", () => {
  const pairs = [
    ["PostFilter", join(RUST, "models/request.rs")],
    ["SourceType", join(RUST, "models/request.rs")],
    ["ExportFormat", join(RUST, "models/request.rs")],
    ["ProgressPhase", join(RUST, "models/progress.rs")],
  ];
  const violations = [];
  for (const [name, rustFile] of pairs) {
    const rustVals = rustEnumWireValues(rustFile, name);
    const tsVals = tsUnionValues(name);
    if (!rustVals) {
      violations.push(`${rel(rustFile)} is missing pub enum ${name}`);
      continue;
    }
    if (!tsVals) {
      violations.push(`src/types/contracts.ts is missing export type ${name}`);
      continue;
    }
    const rustSorted = [...rustVals].sort().join(", ");
    const tsSorted = [...tsVals].sort().join(", ");
    if (rustSorted !== tsSorted) {
      violations.push(
        `${name} wire mismatch: ${rel(rustFile)} has [${rustSorted}] but src/types/contracts.ts has [${tsSorted}]; align serde rename and TS union`,
      );
    }
  }
  return violations;
});

// ── The wire carries no compatibility layer ────────────────────────────────────────────────

/** Request fields that already carried a serde default when R19 was written. Never add a name. */
const LEGACY_WIRE_DEFAULTS = new Set(["DownloadRequest.min_text_length", "DownloadRequest.fresh"]);

/** Attributes that let a request field be missing or spelled another way. */
const WIRE_SHIM = /\b(default|alias|deserialize_with|serialize_with|skip_serializing_if|skip_deserializing)\b/;

/** Fields of the `pub struct`s in a file, as [struct, field, serde attributes]. */
function rustStructFields(file) {
  const fields = [];
  const source = read(file);
  for (const [, name, body] of source.matchAll(/pub\s+struct\s+(\w+)\s*\{([^}]*)\}/g)) {
    let attrs = [];
    for (const rawLine of body.split("\n")) {
      const line = rawLine.trim();
      if (line.startsWith("//")) continue;
      if (line.startsWith("#[")) {
        attrs.push(line);
        continue;
      }
      const field = line.match(/^pub\s+(\w+)\s*:/);
      if (field) {
        fields.push([name, field[1], attrs.filter((attr) => attr.includes("serde("))]);
      }
      attrs = [];
    }
  }
  return fields;
}

/** Fields of an interface in contracts.ts, as [field, optional], or null when it is missing. */
function tsInterfaceFields(name) {
  const source = read(join(TS, "types/contracts.ts"));
  const match = source.match(new RegExp(`export\\s+interface\\s+${name}\\s*\\{([\\s\\S]*?)\\n\\}`));
  if (!match) return null;
  return [...match[1].matchAll(/^\s*(\w+)(\?)?\s*:/gm)].map((m) => [m[1], Boolean(m[2])]);
}

rule("R19", "a window request carries no compatibility layer: the window and the backend ship in one binary", () => {
  const violations = [];
  const rustFile = join(RUST, "models/request.rs");
  for (const [structName, field, attrs] of rustStructFields(rustFile)) {
    for (const attr of attrs) {
      if (WIRE_SHIM.test(attr) && !LEGACY_WIRE_DEFAULTS.has(`${structName}.${field}`)) {
        violations.push(
          `${rel(rustFile)}: ${structName}.${field} carries ${attr}. The window and the backend ship in one ` +
            "binary, so a request field is required on both sides: delete the attribute and send the field " +
            "from src/types/contracts.ts.",
        );
      }
    }
  }
  for (const name of ["DownloadRequest", "ExportRequest"]) {
    const fields = tsInterfaceFields(name);
    if (!fields) {
      violations.push(`src/types/contracts.ts is missing export interface ${name}`);
      continue;
    }
    for (const [field, optional] of fields) {
      if (optional) {
        violations.push(
          `src/types/contracts.ts: ${name}.${field} is optional. The window always sends it, so make it required.`,
        );
      }
    }
  }
  return violations;
});

// ── Version and release settings have one source each ─────────────────────────────────────

rule("R13", "tauri.conf.json sets no version: the app reports Cargo.toml's (see npm run check:versions)", () => {
  const conf = JSON.parse(read(join(ROOT, "src-tauri/tauri.conf.json")));
  return "version" in conf ? ["src-tauri/tauri.conf.json sets \"version\"; delete it so Cargo.toml is the source"] : [];
});

rule("R14", "no [profile] tables in .cargo/config.toml: they silently override Cargo.toml", () => {
  const dir = join(ROOT, "src-tauri/.cargo");
  if (!statSync(dir, { throwIfNoEntry: false })) return [];
  return readdirSync(dir)
    .filter((f) => /^\s*\[profile\./m.test(read(join(dir, f))))
    .map((f) => `src-tauri/.cargo/${f} overrides the release profile`);
});

// ── Run ─────────────────────────────────────────────────────────────────────────────────────

let failed = 0;
for (const { id, description, check } of rules) {
  const violations = check();
  if (violations.length === 0) continue;
  failed += violations.length;
  console.error(`✗ ${id} — ${description}`);
  for (const violation of violations) console.error(`    ${violation}`);
}
if (failed > 0) {
  console.error(`\n${failed} architecture violation(s). Each line above says what to change.`);
  process.exitCode = 1;
} else {
  console.log(`Architecture OK (${rules.length} rules).`);
}
