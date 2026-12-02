# 架构治理日志

目标：把代码库收敛到 [README.md](./README.md) 描述的形态，每轮形成"迁移 → 删除旧实现 → 验证 → 防回归"的闭环。
每轮记录：做了什么、删了什么、验证证据。需要产品决策的事项记入文末"待确认"，不阻塞其它任务。

验证基线（治理前，`main` @ 09d583f）：

| 检查 | 结果 |
|---|---|
| `cargo test` | 128 passed, 1 ignored |
| `cargo fmt --check` | 224 处差异（代码从未格式化） |
| `cargo clippy --all-targets` | 9 warnings |
| `tsc --noEmit` | 0 errors |
| `vitest run` | 105 passed (9 files) |

## 轮次记录

### R0 — 地基：架构地图、本日志、决策记录目录
- 新增 `docs/architecture/README.md`（模块地图、依赖方向、状态所有权、业务不变量、构建命令）。
- 新增 `docs/architecture/decisions/`（ADR）。新增本文件。
- 架构地图描述的是**目标形态**；下面每一轮把代码向它推进，全部完成后地图与代码一致。

### R1 — `cargo fmt` 一次性格式化（224 处差异 → 0），之后由 CI `cargo fmt --check` 强制
### R2 — 删除死代码与废弃契约（Rust + TS 同步）
- 删了什么：见提交 a4d2e39 的清单。Rust 测试 128→121，vitest 105→97（减少的全是被删代码自己的测试）。
- 顺带修正：已失效的 `live_export_smoke`（读不存在的 cookie 文件、找错误的导出文件名）改为可用。
### R3 — 按职责拆分 God module，去掉空壳 Service 结构体（提交 a38f2e1）
- `weibo_api.rs` → `weibo/{mod,http,current_user,session,login_window}`；`downloader.rs` → `post.rs`；
  `export_{html,markdown,profile}.rs` → `export/`；`commands/download.rs` → `commands/{download,export,profile,session,app}`。
- 新增 `events.rs` 作为事件名唯一来源；`lib/dialog.ts` 并入 `tauri-bridge.ts`。
- 验证：cargo test 112/112，clippy -D warnings 0，vitest 97/97。
### R4 — 机器可执行的约束（提交见 ci）
- `npm run check:arch`：R1–R5、R7–R14 + IPC 契约双向核对（R10 命令与参数名、R11 事件集合）。首跑即抓到 3 处真实问题并已修复。
- CI：check:arch、cargo fmt --check、cargo clippy -D warnings；合并重复 setup-node。
- release profile：删除会静默覆盖 Cargo.toml 的 `.cargo/config.toml [profile.release]`，实际生效值移入 Cargo.toml（`--unit-graph` 验证一致）。
- 版本号：tauri.conf.json 不再写 version（回落到 Cargo.toml）；check:versions 增加 Cargo.lock。
- 教训：一次提交里 lib 测试未编译通过就提交了（`generate_context!` 每 crate 只能展开一次），已改为守卫脚本规则 R13 并在 amend 前完整验证。


## 待确认（需要产品 / 重大决策，暂不实施）

| # | 事项 | 背景 | 建议 |
|---|---|---|---|
| P1 | 移除 Tailwind（`tailwindcss`、`@tailwindcss/vite`） | 全仓没有一处 Tailwind 工具类；`@import "tailwindcss"` 只用来把 `@theme` 编译成 CSS 变量并附带 preflight 重置。移除后需用等价的 `:root {}` 变量 + 一段显式 reset 替代，渲染差异无法由单测覆盖，需要肉眼比对。 | 建议移除；在能截图比对的环境中做。 |
| P2 | `.sisyphus/plans/…` 与 `docs/superpowers/plans/…` 同一计划两份 | 两份内容不同（.sisyphus 版多一段已解决的"阻塞性问题说明"）。 | 保留 docs 版为权威，删除 .sisyphus 版。 |
| P3 | `convert_weibo.py` | 待调查（见 R-工具链）。 | 待定。 |
