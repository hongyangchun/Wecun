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

（后续轮次见下，按时间顺序追加。）

## 待确认（需要产品 / 重大决策，暂不实施）

| # | 事项 | 背景 | 建议 |
|---|---|---|---|
| P1 | 移除 Tailwind（`tailwindcss`、`@tailwindcss/vite`） | 全仓没有一处 Tailwind 工具类；`@import "tailwindcss"` 只用来把 `@theme` 编译成 CSS 变量并附带 preflight 重置。移除后需用等价的 `:root {}` 变量 + 一段显式 reset 替代，渲染差异无法由单测覆盖，需要肉眼比对。 | 建议移除；在能截图比对的环境中做。 |
| P2 | `.sisyphus/plans/…` 与 `docs/superpowers/plans/…` 同一计划两份 | 两份内容不同（.sisyphus 版多一段已解决的"阻塞性问题说明"）。 | 保留 docs 版为权威，删除 .sisyphus 版。 |
| P3 | `convert_weibo.py` | 待调查（见 R-工具链）。 | 待定。 |
