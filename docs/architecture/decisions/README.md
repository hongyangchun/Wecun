# 架构决策记录（ADR）

每条决策一个文件，命名 `NNNN-kebab-title.md`，内容：背景 → 决定 → 后果 → 执行方式（哪种检查/测试保证它）。
只记录"为什么"以及会约束未来改动的取舍；"现在是什么样"在 [../README.md](../README.md)。

| 编号 | 标题 | 状态 |
|---|---|---|
| [0001](./0001-single-ipc-and-storage-boundaries.md) | 前端与运行时/存储的单一边界（IPC 与 localStorage） | 已实施 |
| [0002](./0002-page-at-a-time-pipeline-and-source-abstraction.md) | 逐页处理管线与 WeiboSource / ProgressSink 抽象 | 已实施 |
| [0003](./0003-single-source-for-version-and-release-profile.md) | 版本号与 Release Profile 的单一权威来源 | 已实施 |
