# 0002 — 逐页处理管线与 WeiboSource / ProgressSink 抽象

- **状态**：已实施

## 背景

微博拉取过程可能持续数十分钟并随时遭遇网络抖动、风控（403/418/429）或用户取消。早期先全量抓取再统一展开长文与落盘的模式在中断后会丢失全部进度；且网络逻辑与管线逻辑耦合在单一 `weibo_api.rs` / `downloader.rs` 中，难以在无网络环境下覆盖续传与增量更新的边界条件。

## 决定

1. **逐页闭环契约**：`services/pipeline.rs` 严格按「抓一页 → 展开长文 → 过滤 → 落盘检查点（`schema == 2`）→ 翻下一页」执行；导出器（`services/export/*`）只读 `.weibo-cache/posts.json`，永不联网。
2. **数据源与进度抽象**：`services/source.rs` 定义 `WeiboSource` 与 `ProgressSink` 两个 trait，`pipeline.rs` 只依赖这两个抽象；真实请求与节流（`AppState` 全局 1 次/秒）集中在 `services/weibo/`。
3. **前后端共享规则对齐**：是否允许增量更新由 Rust `update_allowed` 与 TS `canUpdateBackup` 按同一语义判定（内容筛选一致且起始时间不早于已有备份）。

## 后果

- 全部断点续传、增量更新、长文失败与中断恢复场景均可用脚本化假数据源进行毫秒级确定性单测（无需真实 Cookie 与网络）。
- `services/weibo/` 是唯一允许包含微博 AJAX 端点路径与触发风控/登出状态分类的模块。

## 执行方式

- `scripts/check-architecture.mjs`：规则 R1、R2、R3、R12。
- `src-tauri/src/services/pipeline.rs` 内置单测与 `src/__tests__/can-update-backup.test.ts`、`src/__tests__/app-resume.test.tsx`。
