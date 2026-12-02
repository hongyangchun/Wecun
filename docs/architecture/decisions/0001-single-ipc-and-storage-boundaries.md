# 0001 — 前端与运行时/存储的单一边界（IPC 与 localStorage）

- **状态**：已实施

## 背景

重构前，`@tauri-apps/*` 导入散落在 `lib/tauri-bridge.ts` 与 `lib/dialog.ts`；`localStorage` 读写分散在 `App.tsx` 与 `wizard-context.tsx`；Rust 侧事件名直接写字符串字面量，且存在多个注册了却无前端调用的 Tauri 命令（`has_saved_cookie`、`load_saved_cookie_cmd`、`get_ai_key_status`、`get_saved_cookie`）。每当改动一端契约时，另一端容易静默漂移。

## 决定

1. **`src/lib/tauri-bridge.ts` 是前端唯一的 Tauri 边界**：其它文件不得 import `@tauri-apps/*`（合并 `lib/dialog.ts`）。
2. **`src-tauri/src/events.rs` 是事件名的唯一来源**：Rust 侧禁止 `emit("字面量")`，前端 `listen(...)` 的集合必须与 `events.rs` 常量双向一致。
3. **命令契约双向封闭**：`tauri-bridge.ts` 的每次 `invoke` 必须与 `commands/` 中的 `#[tauri::command]` 及 `lib.rs` 的 `generate_handler!` 在名称与参数名（camelCase ↔ snake_case）上完全匹配，不允许存在无前端调用的孤儿命令。
4. **`src/lib/local-storage.ts` 是浏览器本地存储的唯一边界**：所有偏好与最近目标的读写、容错和上限裁剪集中于此，由 `WizardProvider` 在 `useReducer` 惰性初始化阶段同步恢复，避免 React StrictMode 双挂载覆盖已保存偏好。

## 后果

- 前端单测只需 mock `lib/tauri-bridge.ts`，无需 mock 多个 Tauri 插件包。
- 新增或重命名任何命令、参数或事件时，两端任一侧遗漏都会在提交前被拦截。

## 执行方式

- `scripts/check-architecture.mjs`（`npm run check:arch`）：规则 R4、R5、R7、R8、R9、R10、R11、R15。
- `.github/workflows/build.yml` 在每次 PR 与 push 上运行 `npm run check:arch`。
