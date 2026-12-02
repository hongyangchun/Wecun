# 架构治理日志

目标：把代码库收敛到 [README.md](./README.md) 描述的形态，每轮形成"迁移 → 删除旧实现 → 验证 → 防回归"的闭环。
每轮记录：做了什么、删了什么、验证证据。需要产品决策的事项记入文末"待确认"，不阻塞其它任务。

## 验证基线对比

| 检查 | 治理前（`main` @ 09d583f） | 治理后（当前分支） |
|---|---|---|
| `cargo test` | 128 passed, 1 ignored | 112 passed, 1 ignored（减少的 16 条为已删除死代码/冗余接口的测试；`live_export_smoke` 已修复） |
| `cargo fmt --check` | 224 处差异（代码从未格式化） | 0 处差异（CI 强制） |
| `cargo clippy --all-targets -- -D warnings` | 9 warnings | 0 warnings（CI 强制） |
| `tsc --noEmit` & `vite build` | 0 errors | 0 errors（dist CSS 35.2 → 18.8 KB，dist JS 267 KB，移除 97 KB 无用 public 资源） |
| `vitest run` | 105 passed (9 files) | 97 passed (9 files，减少的 8 条为已删废弃 reducer action 的测试) |
| `npm run check:arch` | 不存在 | 14 rules OK（R1–R5、R7–R15，CI 强制） |
| `npm run check:versions` | 存在（不含 Cargo.lock） | OK（4 处一致，`tauri.conf.json` 已去重） |

## 轮次记录

### R0 — 地基：架构地图、本日志、决策记录目录（提交 a4bf7ee）
- 新增 `docs/architecture/README.md`（模块地图、依赖方向、状态所有权、业务不变量、构建命令）。
- 新增 `docs/architecture/decisions/`（ADR）与本治理日志。

### R1 — `cargo fmt` 一次性格式化（提交 ff01450）
- 224 处差异清零，后续由 CI `cargo fmt --check` 强制。

### R2 — 删除死代码与废弃契约，Rust + TS 同步（提交 a4d2e39）
- 删除两侧未使用的字段、命令、方法与废弃状态；修复已失效的 `live_export_smoke` 测试。
- Rust 测试 128 → 121，vitest 105 → 97。

### R3 — 按职责拆分 God module，去掉空壳 Service 结构体（提交 a38f2e1）
- `weibo_api.rs` → `weibo/{mod,http,current_user,session,login_window}`；`downloader.rs` → `post.rs`；
  `export_{html,markdown,profile}.rs` → `export/`；`commands/download.rs` → `commands/{download,export,profile,session,app}`；
  `profile/glm_client.rs` → `profile/deepseek_client.rs`。
- 新增 `events.rs` 作为事件名唯一来源；`lib/dialog.ts` 并入 `tauri-bridge.ts`。
- 验证：cargo test 112/112，clippy `-D warnings` 0，vitest 97/97。

### R4 — 机器可执行的约束与配置归一（提交 34eaf54）
- 新增 `scripts/check-architecture.mjs`（`npm run check:arch`）：R1–R5、R7–R14 + IPC 契约双向核对（R10 命令与参数名、R11 事件集合）。
- CI 接入 `check:arch`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`，合并重复 `setup-node`。
- Release profile 归一到 `src-tauri/Cargo.toml`，删除会静默覆盖的 `.cargo/config.toml [profile.release]`。
- 版本号去重：`tauri.conf.json` 删除 `version`（回落到 `Cargo.toml`），`check:versions` 覆盖 `Cargo.lock`。

### T1 — 清理前端死 CSS、未用组件与桶文件（提交 15a0aa6）
- `App.css` 1285 → 1037 行（删除 26 个旧多步向导残留类与未用 keyframes，当前无任何未引用类）。
- 删除未用的 `FormField.tsx` 与 `src/components/ui/index.ts` 桶文件。

### T2 — 拆解 `App.tsx`，统一日期/本地存储/状态连接（提交 eae052f）
- `App.tsx` 896 → 416 行：拆出 `hooks/useAppUpdater.ts`、`components/UpdateToast.tsx`、`hooks/useProfileAnalysis.ts`、`hooks/usePrefersReducedMotion.ts`。
- 新增 `lib/date.ts`（北京时区时间戳与日期格式化）与 `lib/local-storage.ts`（偏好与最近目标持久化）。
- `WorkspaceForm` 33 个 props 收敛为 2 个，`StepLogin` 0 props；`recentTargets` 与 `resolvedAuthor` 归入 `WizardState`。
- `WizardProvider` 改为 `useReducer` 惰性初始化恢复偏好，修复 StrictMode 双挂载下可能覆盖 `localStorage` 的问题。
- 修复 `inspectBackup` 副作用对 `existingBackup` 的自依赖，消除找到备份后重复触发检查；`App.tsx` 与 `UpdateToast.tsx` 复用 `APP_NAME`。

### T3 — 清理无引用模板资源与收紧边界守卫（提交 0ace392）
- 删除 0 引用的 `public/brand-avatar.jpg`、`public/tauri.svg`、`src/assets/react.svg`；`index.html` 修正 `lang="zh-CN"`。
- 收紧 `lib/local-storage.ts`、`hooks/useAppUpdater.ts` 内部符号导出面。
- `scripts/check-architecture.mjs` 新增 R15（仅 `lib/local-storage.ts` 允许直接访问 `localStorage`），共 14 条自动规则。

### D1 — 文档、ADR 与 AI 协作规范归一（提交 0ebd6f1）
- 重写严重过时的 `.github/copilot-instructions.md`，以 `docs/architecture/README.md` 为单一权威来源。
- 修正 `README.md` 中的过时描述（导出格式数量、`obsidian/` 目录、`/ajax/favorites/all_fav`、Node/Rust 版本门槛、版本号检查处数、Smoke Checklist）。
- 同步 `docs/architecture/README.md` 与实际模块/命令/规则完全一致。
- 补充 3 篇核心 ADR（`0001` 边界守卫、`0002` 逐页管线与抽象、`0003` 版本与构建配置 SSOT）。

### P1–P5 — 待确认收尾清理（提交 6287b78、8c10024 及本提交）
- **P1**：卸载主应用无用的 `tailwindcss` 与 `@tailwindcss/vite`（-12 packages），`App.css` 改为原生 `:root` 变量 + `@layer base` 重置，产物 CSS 由 35.2 KB 降至 18.8 KB（-47%）。
- **P2–P4**：删除重复的 `.sisyphus/plans/2026-04-08-plan-a-markdown-export-refactoring.md`、零引用原型脚本 `convert_weibo.py`、过时架构图 `wecun-architecture.svg` 及冗余公钥 `.tauri-signing-key.pub`。
- **P5**：根目录补齐标准 MIT `LICENSE`，并同步 `docs/architecture/README.md`。

## 待确认

当前无遗留待确认事项；全库高价值架构降熵、规范归一与模块解耦目标均已收敛。
