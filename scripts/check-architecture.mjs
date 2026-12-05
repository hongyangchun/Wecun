#!/usr/bin/env node
// Architecture guard. Fails when the code breaks an architecture rule, so the structure cannot
// drift back one unreviewed change at a time. Run with `npm run check:arch`.
//
// Each rule has a number (R1, R2, …), says what it protects, and its violations say what to do
// instead. Keep the rules cheap and textual: this is a tripwire, not a type checker.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../", import.meta.url));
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

// ── Shared lightweight source scanners (comments, attributes, use trees) ─────────────────────

/** Advance past a Rust string, raw string, or char literal starting at `index`; returns `index` if none. */
function skipRustLiteral(source, index) {
  const ch = source[index];
  if (ch === '"') {
    let i = index + 1;
    while (i < source.length) {
      if (source[i] === "\\") {
        i += 2;
        continue;
      }
      if (source[i] === '"') return i + 1;
      i++;
    }
    return source.length;
  }
  const prev = index > 0 ? source[index - 1] : "";
  if (!/[A-Za-z0-9_]/.test(prev)) {
    let cursor = index;
    if ((ch === "b" || ch === "c") && source[cursor + 1] === "r") cursor += 2;
    else if (ch === "r") cursor += 1;
    if (cursor > index) {
      let hashes = 0;
      while (source[cursor] === "#") {
        hashes++;
        cursor++;
      }
      if (source[cursor] === '"') {
        cursor++;
        const closing = '"' + "#".repeat(hashes);
        const end = source.indexOf(closing, cursor);
        return end === -1 ? source.length : end + closing.length;
      }
    }
  }
  if (ch === "'") {
    const match = source.slice(index).match(/^'(?:\\(?:u\{[0-9A-Fa-f_]+\}|x[0-9A-Fa-f]{2}|.)|[^'\\\n])'/);
    if (match) return index + match[0].length;
  }
  return index;
}

/** Strip Rust `//` and nested `/* ... *\/` comments while respecting string and char literals. */
function stripRustComments(source, { stripStrings = false } = {}) {
  let out = "";
  let i = 0;
  while (i < source.length) {
    if (source[i] === "/" && source[i + 1] === "/") {
      i += 2;
      while (i < source.length && source[i] !== "\n") i++;
      continue;
    }
    if (source[i] === "/" && source[i + 1] === "*") {
      let depth = 1;
      i += 2;
      out += " ";
      while (i < source.length && depth > 0) {
        if (source[i] === "/" && source[i + 1] === "*") {
          depth++;
          i += 2;
        } else if (source[i] === "*" && source[i + 1] === "/") {
          depth--;
          i += 2;
        } else {
          if (source[i] === "\n") out += "\n";
          i++;
        }
      }
      continue;
    }
    const literalEnd = skipRustLiteral(source, i);
    if (literalEnd > i) {
      out += stripStrings ? '""' : source.slice(i, literalEnd);
      i = literalEnd;
      continue;
    }
    out += source[i];
    i++;
  }
  return out;
}

/** Strip TypeScript `//` and `/* ... *\/` comments while respecting string and template literals. */
function stripTsComments(source) {
  let out = "";
  let i = 0;
  while (i < source.length) {
    const ch = source[i];
    if (ch === '"' || ch === "'" || ch === "`") {
      const quote = ch;
      out += ch;
      i++;
      while (i < source.length) {
        if (source[i] === "\\") {
          out += source.slice(i, i + 2);
          i += 2;
          continue;
        }
        out += source[i];
        if (source[i] === quote) {
          i++;
          break;
        }
        i++;
      }
      continue;
    }
    if (ch === "/" && source[i + 1] === "/") {
      i += 2;
      while (i < source.length && source[i] !== "\n") i++;
      continue;
    }
    if (ch === "/" && source[i + 1] === "*") {
      i += 2;
      out += " ";
      while (i < source.length && !(source[i] === "*" && source[i + 1] === "/")) {
        if (source[i] === "\n") out += "\n";
        i++;
      }
      i += 2;
      continue;
    }
    out += ch;
    i++;
  }
  return out;
}

/** Find matching closing delimiter starting at `openIdx` (where `source[openIdx] === open`), ignoring Rust literals. */
function findClosingDelimiter(source, openIdx, open, close) {
  let depth = 0;
  let i = openIdx;
  while (i < source.length) {
    const literalEnd = skipRustLiteral(source, i);
    if (literalEnd > i) {
      i = literalEnd;
      continue;
    }
    if (source[i] === open) depth++;
    else if (source[i] === close) {
      depth--;
      if (depth === 0) return i;
    }
    i++;
  }
  return -1;
}

/** Advance past a variant payload/discriminant or struct field type until the next top-level `,` (or end). */
function skipToTopLevelComma(text, start) {
  let i = start;
  let angleDepth = 0;
  let parenDepth = 0;
  let bracketDepth = 0;
  let braceDepth = 0;
  while (i < text.length) {
    const literalEnd = skipRustLiteral(text, i);
    if (literalEnd > i) {
      i = literalEnd;
      continue;
    }
    const ch = text[i];
    if (ch === "," && angleDepth === 0 && parenDepth === 0 && bracketDepth === 0 && braceDepth === 0) {
      return i + 1;
    }
    if (ch === "(") parenDepth++;
    else if (ch === ")" && parenDepth > 0) parenDepth--;
    else if (ch === "[") bracketDepth++;
    else if (ch === "]" && bracketDepth > 0) bracketDepth--;
    else if (ch === "{") braceDepth++;
    else if (ch === "}" && braceDepth > 0) braceDepth--;
    else if (ch === "<") angleDepth++;
    else if (ch === ">" && angleDepth > 0) {
      const prev = i > 0 ? text[i - 1] : "";
      if (prev !== "-" && prev !== "=") angleDepth--;
    }
    i++;
  }
  return i;
}

/** Return the contiguous run of `#[...]` attributes immediately preceding `targetIndex` in comment-stripped Rust source. */
function findPrecedingAttributes(cleanSource, targetIndex) {
  let i = 0;
  let attrs = [];
  while (i < targetIndex) {
    if (/\s/.test(cleanSource[i])) {
      i++;
      continue;
    }
    if (cleanSource[i] === "#" && cleanSource[i + 1] === "[") {
      const end = findClosingDelimiter(cleanSource, i + 1, "[", "]");
      if (end === -1 || end >= targetIndex) break;
      attrs.push(cleanSource.slice(i, end + 1));
      i = end + 1;
      continue;
    }
    attrs = [];
    const literalEnd = skipRustLiteral(cleanSource, i);
    i = literalEnd > i ? literalEnd : i + 1;
  }
  return attrs;
}

/** Extract the inner argument string of a `#[serde(...)]` attribute, or null for non-serde attributes. */
function extractSerdeArgs(attr) {
  const match = attr.match(/^#\[\s*serde\s*\(([\s\S]*)\)\s*\]$/);
  return match ? match[1] : null;
}

/** Extract a top-level `key = "..."` string value from inside a `serde(...)` argument list. */
function extractSerdeStringArg(args, key) {
  let i = 0;
  let parenDepth = 0;
  while (i < args.length) {
    const literalEnd = skipRustLiteral(args, i);
    if (literalEnd > i) {
      i = literalEnd;
      continue;
    }
    const ch = args[i];
    if (ch === "(") {
      parenDepth++;
      i++;
      continue;
    }
    if (ch === ")" && parenDepth > 0) {
      parenDepth--;
      i++;
      continue;
    }
    if (parenDepth === 0 && /[A-Za-z_]/.test(ch)) {
      const ident = args.slice(i).match(/^[A-Za-z_]\w*/)[0];
      i += ident.length;
      if (ident === key) {
        const rest = args.slice(i).match(/^\s*=\s*"((?:\\.|[^"\\])*)"/);
        if (rest) return rest[1];
      }
      continue;
    }
    i++;
  }
  return null;
}

function splitTopLevelCommas(text) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}") depth--;
    else if (text[i] === "," && depth === 0) {
      parts.push(text.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(text.slice(start));
  return parts;
}

/** Recursively expand a Rust `use` tree into full `::`-separated paths (aliases stripped). */
function expandUseTree(tree, prefix = "") {
  const paths = [];
  for (const rawItem of splitTopLevelCommas(tree)) {
    const item = rawItem.trim();
    if (!item) continue;
    const openIdx = item.indexOf("{");
    if (openIdx !== -1) {
      const closeIdx = item.lastIndexOf("}");
      if (closeIdx <= openIdx) continue;
      const head = item.slice(0, openIdx).replace(/\s+/g, "").replace(/:+$/, "");
      const nextPrefix = prefix ? (head ? `${prefix}::${head}` : prefix) : head;
      paths.push(...expandUseTree(item.slice(openIdx + 1, closeIdx), nextPrefix));
      continue;
    }
    const clean = item.replace(/\bas\s+\w+\s*$/, "").replace(/\s+/g, "");
    if (!clean) continue;
    if (clean === "self") {
      if (prefix) paths.push(prefix);
    } else {
      paths.push(prefix ? `${prefix}::${clean}` : clean);
    }
  }
  return paths;
}

/** Expand every `use ...;` statement in comment/string-stripped Rust source into full paths. */
function expandRustUsePaths(strippedSource) {
  const paths = [];
  for (const [, tree] of strippedSource.matchAll(/\buse\s+([A-Za-z0-9_#:{},\s*]+);/g)) {
    paths.push(...expandUseTree(tree));
  }
  return paths;
}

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

const EXPORT_FORBIDDEN_PATH = /\breqwest\b|\b(?:services|super)::(?:weibo|image_store)\b/;

/** True when an export-side Rust file imports or references reqwest, services::weibo, or services::image_store. */
function hasExportNetworkViolation(source) {
  const stripped = stripRustComments(source, { stripStrings: true });
  if (EXPORT_FORBIDDEN_PATH.test(stripped)) return true;
  return expandRustUsePaths(stripped).some((path) => EXPORT_FORBIDDEN_PATH.test(path));
}

rule("R16", "export stays offline: no reqwest, weibo client, or image downloads in export code", () => {
  const files = [...rustFiles("services/export"), join(RUST, "commands/export.rs")];
  return files
    .filter((file) => hasExportNetworkViolation(read(file)))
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
  if (renameAll === "lowercase") return words.join("");
  if (renameAll === "UPPERCASE") return words.join("").toUpperCase();
  if (renameAll === "SCREAMING_SNAKE_CASE") return words.join("_").toUpperCase();
  if (renameAll === "SCREAMING-KEBAB-CASE") return words.join("-").toUpperCase();
  return variant;
}

function rustEnumWireValuesFromSource(source, enumName) {
  const clean = stripRustComments(source);
  const declRe = new RegExp(`\\bpub\\s+enum\\s+${enumName}\\b\\s*(?:<[^>]*>\\s*)?\\{`);
  const match = declRe.exec(clean);
  if (!match) return null;
  const openBrace = match.index + match[0].length - 1;
  const closeBrace = findClosingDelimiter(clean, openBrace, "{", "}");
  if (closeBrace === -1) return null;

  let renameAll = null;
  for (const attr of findPrecedingAttributes(clean, match.index)) {
    const args = extractSerdeArgs(attr);
    if (!args) continue;
    const found = extractSerdeStringArg(args, "rename_all");
    if (found !== null) renameAll = found;
  }

  const body = clean.slice(openBrace + 1, closeBrace);
  const values = [];
  let pendingRename = null;
  let i = 0;
  while (i < body.length) {
    if (/[\s,]/.test(body[i])) {
      i++;
      continue;
    }
    if (body[i] === "#" && body[i + 1] === "[") {
      const end = findClosingDelimiter(body, i + 1, "[", "]");
      if (end === -1) break;
      const args = extractSerdeArgs(body.slice(i, end + 1));
      if (args) {
        const found = extractSerdeStringArg(args, "rename");
        if (found !== null) pendingRename = found;
      }
      i = end + 1;
      continue;
    }
    const variantMatch = body.slice(i).match(/^([A-Za-z_]\w*)/);
    if (!variantMatch) {
      i++;
      continue;
    }
    values.push(pendingRename ?? applySerdeRenameAll(variantMatch[1], renameAll));
    pendingRename = null;
    i += variantMatch[0].length;
    i = skipToTopLevelComma(body, i);
  }
  return values;
}

function rustEnumWireValues(file, enumName) {
  return rustEnumWireValuesFromSource(read(file), enumName);
}

function tsUnionValuesFromSource(source, typeName) {
  const clean = stripTsComments(source);
  const match = clean.match(new RegExp(`export\\s+type\\s+${typeName}\\s*=([\\s\\S]*?);`));
  if (!match) return null;
  return [...match[1].matchAll(/"([^"\\]*(?:\\.[^"\\]*)*)"|'([^'\\]*(?:\\.[^'\\]*)*)'/g)].map(
    (m) => m[1] ?? m[2],
  );
}

function tsUnionValues(typeName) {
  return tsUnionValuesFromSource(read(join(TS, "types/contracts.ts")), typeName);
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

/** Struct-level serde attribute that lets every missing field silently fall back to Default::default(). */
const STRUCT_WIRE_SHIM = /\bdefault\b/;

/** Parse `pub struct`s in Rust source, returning struct-level and field-level `#[serde(...)]` attributes. */
function rustStructsFromSource(source) {
  const clean = stripRustComments(source);
  const structs = [];
  for (const match of clean.matchAll(/\bpub\s+struct\s+(\w+)\s*(?:<[^>]*>\s*)?\{/g)) {
    const name = match[1];
    const openBrace = match.index + match[0].length - 1;
    const closeBrace = findClosingDelimiter(clean, openBrace, "{", "}");
    if (closeBrace === -1) continue;

    const serdeAttrs = findPrecedingAttributes(clean, match.index).filter((attr) => extractSerdeArgs(attr) !== null);
    const body = clean.slice(openBrace + 1, closeBrace);
    const fields = [];
    let pendingAttrs = [];
    let i = 0;
    while (i < body.length) {
      if (/[\s,]/.test(body[i])) {
        i++;
        continue;
      }
      if (body[i] === "#" && body[i + 1] === "[") {
        const end = findClosingDelimiter(body, i + 1, "[", "]");
        if (end === -1) break;
        pendingAttrs.push(body.slice(i, end + 1));
        i = end + 1;
        continue;
      }
      const fieldMatch = body.slice(i).match(/^(?:pub(?:\s*\([^)]*\))?\s+)?(\w+)\s*:/);
      if (fieldMatch) {
        fields.push({
          name: fieldMatch[1],
          serdeAttrs: pendingAttrs.filter((attr) => extractSerdeArgs(attr) !== null),
        });
        pendingAttrs = [];
        i += fieldMatch[0].length;
        i = skipToTopLevelComma(body, i);
        continue;
      }
      pendingAttrs = [];
      i = skipToTopLevelComma(body, i);
    }
    structs.push({ name, serdeAttrs, fields });
  }
  return structs;
}

/** Check Rust request structs for disallowed struct-level or field-level serde compatibility shims. */
function findR19RustViolations(source, fileLabel = "src-tauri/src/models/request.rs") {
  const violations = [];
  for (const { name: structName, serdeAttrs, fields } of rustStructsFromSource(source)) {
    for (const attr of serdeAttrs) {
      const args = stripRustComments(extractSerdeArgs(attr), { stripStrings: true });
      if (STRUCT_WIRE_SHIM.test(args)) {
        const compactAttr = attr.replace(/\s+/g, " ");
        violations.push(
          `${fileLabel}: ${structName} carries struct-level ${compactAttr}. The window and the backend ship in one ` +
            "binary, so every request field must be explicit: delete the attribute and send all fields " +
            "from src/types/contracts.ts.",
        );
      }
    }
    for (const { name: field, serdeAttrs: fieldAttrs } of fields) {
      for (const attr of fieldAttrs) {
        const args = stripRustComments(extractSerdeArgs(attr), { stripStrings: true });
        if (WIRE_SHIM.test(args) && !LEGACY_WIRE_DEFAULTS.has(`${structName}.${field}`)) {
          const compactAttr = attr.replace(/\s+/g, " ");
          violations.push(
            `${fileLabel}: ${structName}.${field} carries ${compactAttr}. The window and the backend ship in one ` +
              "binary, so a request field is required on both sides: delete the attribute and send the field " +
              "from src/types/contracts.ts.",
          );
        }
      }
    }
  }
  return violations;
}

/** Fields of an interface in contracts.ts, as [field, optional], or null when it is missing. */
function tsInterfaceFields(name) {
  const source = read(join(TS, "types/contracts.ts"));
  const match = source.match(new RegExp(`export\\s+interface\\s+${name}\\s*\\{([\\s\\S]*?)\\n\\}`));
  if (!match) return null;
  return [...match[1].matchAll(/^\s*(\w+)(\?)?\s*:/gm)].map((m) => [m[1], Boolean(m[2])]);
}

rule("R19", "a window request carries no compatibility layer: the window and the backend ship in one binary", () => {
  const rustFile = join(RUST, "models/request.rs");
  const violations = findR19RustViolations(read(rustFile), rel(rustFile));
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

function runAllRules() {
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
}

export {
  stripRustComments,
  stripTsComments,
  expandRustUsePaths,
  hasExportNetworkViolation,
  rustEnumWireValuesFromSource,
  tsUnionValuesFromSource,
  rustStructsFromSource,
  findR19RustViolations,
};

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  runAllRules();
}
