# Copilot Instructions for Wecun

权威架构说明（模块地图、依赖方向、状态所有权、业务不变量与机器强制规则）维护在 [docs/architecture/README.md](../docs/architecture/README.md)。改动跨模块代码前请先阅读该文档。

## Build, test, and verification commands

### Frontend & architecture checks

- `npm ci` — install Node dependencies
- `npm run dev` — run the Vite frontend only
- `npm run build` — TypeScript check (`tsc`) + production frontend build (`vite build`)
- `npm test -- --run` — run Vitest unit & component tests
- `npm run check:arch` — run machine-enforced architecture & IPC contract checks (`scripts/check-architecture.mjs`, rules R1–R5, R7–R15)
- `npm run check:versions` — verify version consistency across `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`
- `npm run check` — run `check:versions` + `check:arch`
- `npm run tauri dev` / `npm run tauri build` — run or bundle the desktop app

### Rust checks & tests

- `cd src-tauri && cargo fmt --check` — formatting check (enforced in CI)
- `cd src-tauri && cargo clippy --all-targets -- -D warnings` — lint check (zero warnings enforced in CI)
- `cd src-tauri && cargo test` — run Rust unit & integration tests (`live_export_smoke` is `#[ignore]`d by default)

## Architecture summary

Wecun is a **Tauri 2 desktop app** with a **React + TypeScript** frontend and a **Rust backend**.

### Frontend (`src/`)

- Two-screen flow: `StepLogin` (QR login) → `WorkspaceForm` (single-page workbench), with `StepProcessing` and `ProfilePanel` overlays and `UpdateToast`.
- `src/state/wizard-reducer.ts` holds pure UI state transitions; `src/state/wizard-context.tsx` wires backend events, session restoration, and `localStorage` preferences.
- `src/App.tsx` is the composition root (mounts `WizardProvider`, coordinates download/export callbacks, global shortcuts). Components read/dispatch state via `useWizard()` rather than prop drilling.
- `src/hooks/` contains reusable stateful side-effect hooks (`useAppUpdater`, `useProfileAnalysis`, `usePrefersReducedMotion`).
- `src/lib/tauri-bridge.ts` is the **only** file allowed to import `@tauri-apps/*` (enforced by R7).
- `src/lib/local-storage.ts` is the **only** file allowed to access `localStorage` directly (enforced by R15).
- `src/types/contracts.ts` is types-only (R8) and mirrors Rust wire types.

### Backend (`src-tauri/src/`)

- `lib.rs` registers plugins, `AppState`, panic hook, and all Tauri commands.
- `commands/` (`download`, `export`, `profile`, `session`, `app`) is the thin IPC layer — argument validation, error formatting, event emission. `#[tauri::command]` lives only here (R4).
- `services/` holds business logic (cannot import `commands/`, R2):
  - `pipeline.rs` + `source.rs`: page-at-a-time download, resume (`schema == 2`), and incremental update over `WeiboSource` / `ProgressSink` traits.
  - `weibo/` (`mod`, `http`, `current_user`, `session`, `login_window`): sole Weibo API layer (R12); all requests share `AppState`'s 1 req/s throttle.
  - `cache.rs`: `.weibo-cache/posts.json` (posts + checkpoint) and `backup.json` (`BackupMeta`).
  - `post.rs`, `utils/html.rs`, `file_naming.rs`: pure domain & formatting functions.
  - `export/` (`mod`, `html`, `markdown`, `profile`): pure offline exporters.
  - `image_store.rs`: concurrent image download with resume-skip and retry.
  - `profile/` (`mod`, `local_analyzer`, `deepseek_client`, `ai_key`, `models`): local stats + optional DeepSeek AI analysis.
- `models/`, `state.rs`, `error.rs`, `events.rs` are foundational modules (cannot import `services/` or `commands/`, R1).

## Key conventions

- **IPC contract sync (R10, R11):** Every `invoke("<cmd>", { ... })` in `src/lib/tauri-bridge.ts` must match a registered `#[tauri::command]` in `commands/` (name + camelCase↔snake_case parameter names). Every event emitted in Rust must use a constant from `events.rs` (R5) and match `listen(...)` in `tauri-bridge.ts`.
- **Wire formats:** `ExportFormat` serializes as `"html"`, `"md-single"`, `"md-obsidian"`. Request/cache fields use `snake_case`; profile analysis result fields use `camelCase` (`#[serde(rename_all = "camelCase")]`).
- **Session state:** `AppState` owns the active cookie and HTTP client; persisted as `cookie.json` (`SavedSession`) in the app data directory. HTTP 403/418/429 are rate-limit/risk-control errors, **not** auth invalidation.
- **Offline export & file naming contract:** `export_posts` never accesses the network. Output filenames (`{author}_{type}_{date}.md|html`, `obsidian/{date}-{title}.md` + `obsidian/index.md` referencing `../images/...`, `images/{date}_{mblogid}.{ext}`, `{author}_画像分析.md`) are user data contracts. HTML export sanitizes content via `ammonia`.
- **Text normalization & filtering:** Long-text expansion happens before normalization and length filtering; short-post filtering uses `count_visible_chars()` in `services/post.rs` (profile mode only).
- **Single sources of truth:** App version is set in `package.json` and `src-tauri/Cargo.toml` only (`tauri.conf.json` must not set `version`, R13). Release profile lives only in `src-tauri/Cargo.toml` (no `[profile.*]` in `.cargo/config.toml`, R14).
- **UI copy:** User-facing copy, progress messages, and error text are in **Simplified Chinese**.
