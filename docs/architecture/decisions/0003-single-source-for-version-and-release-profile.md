# 0003 — 版本号与 Release Profile 的单一权威来源

- **状态**：已实施

## 背景

重构前存在两类隐蔽的配置分裂：
1. Release 构建配置同时写在 `src-tauri/Cargo.toml`（`opt-level = "s"`, `lto = true`）与 `src-tauri/.cargo/config.toml`（`opt-level = "z"`, `lto = "thin"`, `panic = "abort"`）。由于 Cargo 会在从 `src-tauri/` 启动时让 `.cargo/config.toml` 覆盖 `Cargo.toml`，实际生效值取决于运行目录，`Cargo.toml` 中的值成为误导性的死配置。
2. 应用版本号分散在 `package.json`、`package-lock.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 与 `src-tauri/tauri.conf.json` 五处，手工改漏会导致构建产物与发布脚本失配。

## 决定

1. **Release Profile 唯一来源为 `src-tauri/Cargo.toml`**：删除 `src-tauri/.cargo/config.toml` 中的 `[profile.release]`，将实际生效的优化选项（`opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`）统一写入 `Cargo.toml`。
2. **`src-tauri/tauri.conf.json` 不再声明 `version`**：Tauri 自动回落读取 `Cargo.toml` 的版本号，减少一处手工同步点；版本号只由 `package.json` 与 `Cargo.toml` 声明，连同两个 lockfile 由脚本强校验一致。

## 后果

- 无论从仓库根目录还是 `src-tauri/` 启动 Cargo，release 构建行为完全一致。
- 发布前只需同步 `package.json` 与 `Cargo.toml`（及对应 lockfile），缺一不可通过检查。

## 执行方式

- `scripts/check-architecture.mjs`：规则 R13（禁止 `tauri.conf.json` 写 `version`）、R14（禁止 `.cargo/` 覆盖 `[profile.*]`）。
- `scripts/release.mjs check-versions`（`npm run check:versions`）及 CI 门禁。
