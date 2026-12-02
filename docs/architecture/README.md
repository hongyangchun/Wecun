# 微存（Wecun）架构地图

这份文档是代码库的权威架构说明：模块职责、依赖方向、状态所有权、数据契约，以及由机器强制的规范。
新人或 Agent 动手前先读这里；规范的具体条文见 [decisions/](./decisions/)，治理进度与任务池见
[refactor-log.md](./refactor-log.md)。功能层面的设计文档在 `docs/superpowers/specs|plans/`，那里记录的是
"为什么做成这样"，本文记录"现在是什么样、必须保持什么"。

## 1. 产品一句话

跨平台桌面应用（Tauri 2）：用登录态把指定博主 / 自己收藏的微博分页抓下来，按"一页一处理"的顺序落成
可续传的本地备份，再从备份导出 HTML / Markdown，可选本地统计与 DeepSeek 画像。

## 2. 两个进程、一条边界

```
┌──────────────── WebView (React + TS)  ────────────────┐      ┌──────── Rust (Tauri) ────────┐
│ App.tsx (组合根)                                      │      │ commands/  IPC 层             │
│ state/wizard-*   全局 UI 状态 (useReducer + Context)  │ IPC  │ services/  业务逻辑           │
│ components/*     纯展示 + 局部状态                     │◄────►│ models/    数据契约           │
│ lib/tauri-bridge 唯一允许 import @tauri-apps/* 的模块 │事件  │ state.rs   运行期共享状态     │
└───────────────────────────────────────────────────────┘      │ error.rs   统一错误           │
                                                                  └──────────────────────────────┘
```

- **`src/lib/tauri-bridge.ts` 是前端与 Rust 之间的唯一通道。** 其它任何文件不得 import `@tauri-apps/*`。
- **`src/types/contracts.ts` 镜像 `src-tauri/src/models/`**：字段 snake_case 原样传输，枚举字面量必须与 serde
  rename 一致。两侧同时发布，不存在"新前端对旧后端"，所以不为旧构建保留兼容字段。
- **Tauri 事件名只定义在 `src-tauri/src/events.rs`**，前端在 `tauri-bridge.ts` 里监听同名常量。
- 以上三条由 `npm run check:arch`（`scripts/check-architecture.mjs`）强制，CI 执行。

## 3. Rust 模块（`src-tauri/src`）

依赖方向只能自上而下；同层之间按箭头所示。

```
lib.rs ── 注册插件、AppState、全部命令
main.rs ── 调 wecun_lib::run()

commands/            IPC 层：参数校验、错误转字符串、发事件。不含业务逻辑。
  download.rs          start_download / cancel_download
  export.rs            export_posts / inspect_backup
  profile.rs           analyze_profile / export_profile / set_ai_key / clear_ai_key
  session.rs           open_login_window / get_saved_session / get_current_user_info /
                       lookup_user_info / set_cookie / clear_saved_cookie
  app.rs               get_log_dir

services/            业务逻辑。
  pipeline.rs          下载主循环：逐页"抓取→展开长文→过滤→落盘→翻页"，断点续传，增量更新。
                       只依赖 `source::WeiboSource` 抽象，测试用脚本化假数据源。
  source.rs            `WeiboSource`（微博数据从哪来）与 `ProgressSink`（进度往哪报）两个 trait。
  cache.rs             备份目录的持久化：.weibo-cache/posts.json（帖子+检查点）与 backup.json（成品描述）。
  weibo/               微博接入（唯一会碰 AppHandle 的网络代码）
    mod.rs             WeiboApiClient：端点方法 + 实现 WeiboSource
    http.rs            节流、重试、状态分类（登录失效 / 风控拒绝 / 其它错误）、会话失效副作用
    current_user.rs    "我是谁"：三种策略识别当前登录账号
    session.rs         cookie.json 读写（SavedSession）、主页 HTML 里的 uid 提取
    login_window.rs    扫码登录窗口与注入脚本
  post.rs              纯函数：微博时间解析、长文判定、可见字数、图片扩展名、RawPost→WeiboPost、标签提取
  html.rs (utils/)     纯函数：微博 HTML → Markdown / 纯文本
  export/              纯函数：从备份生成文件（html / markdown / profile），共用 yaml 转义与"作者名"规则
  file_naming.rs       纯函数：文件名规则（导出文件、Obsidian 单篇、图片、去重）
  image_store.rs       图片并发下载（跳过已存在、重试、可取消）
  profile/             画像：local_analyzer（本地统计）、deepseek_client（AI）、ai_key（密钥文件）、models

models/              数据契约，不依赖 services/commands。对应前端 types/contracts.ts。
state.rs             AppState：会话 cookie 与 HTTP client、全局限速（1 次/秒）、取消、单下载槽位。
error.rs             AppError。
events.rs            事件名常量。
```

机器强制的规则（`check:arch`）：

| 规则 | 说明 |
|---|---|
| R1 | `models/`、`error.rs`、`state.rs`、`events.rs` 不得 import `crate::services` 或 `crate::commands` |
| R2 | `services/` 不得 import `crate::commands` |
| R3 | 纯模块（post、html、file_naming、export/*、profile/local_analyzer、profile/models、source、models/*）不得出现 `tauri::` |
| R4 | `#[tauri::command]` 只能出现在 `commands/` |
| R5 | `emit("…")` 不得使用字符串字面量，必须用 `events::` 常量 |
| R6 | `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 零告警（CI 强制） |
| R12 | 微博接口路径只允许出现在 `services/weibo/`（不含 `services/post.rs` 的帖子外链构造） |
| R13 | `src-tauri/tauri.conf.json` 不得写 `version`，版本号由 `Cargo.toml` 唯一提供 |
| R14 | `src-tauri/.cargo/` 不得包含 `[profile.*]` 表，避免静默覆盖 `Cargo.toml` |

## 4. 前端模块（`src`）

```
App.tsx                 组合根：挂 Provider、装配组件、键盘快捷键
state/wizard-reducer.ts 纯 reducer：全部 UI 状态转移（可单测，不碰 bridge）
state/wizard-context.tsx Provider：订阅后端事件、启动时恢复会话与偏好、持久化表单设置
hooks/                  有副作用的可复用逻辑（useAppUpdater、useProfileAnalysis、usePrefersReducedMotion）
components/             展示组件；需要全局状态时直接 useWizard()，不经 App 转发 props
  ui/                   设计系统原语（BarChart、LogPanel、ProgressRing、SegmentedControl），无桶文件
lib/tauri-bridge.ts     唯一的 Tauri 边界：invoke 封装、事件监听、目录选择、更新器
lib/validation.ts       纯函数：UID 提取、表单校验、FormValues→DownloadRequest、能否增量更新
lib/outcome.ts          纯函数：DownloadOutcome → 用户可读的问题列表
lib/local-storage.ts    纯函数：表单设置、最近目标 的读写
lib/date.ts             纯函数：YYYY-MM-DD 与北京时区时间戳
lib/app-config.ts       品牌与捐赠配置
types/contracts.ts      IPC 契约镜像 + 前端联合类型（SourceType 等）
App.css                 设计系统（:root 令牌 + @layer base 重置 + 组件类，不依赖 Tailwind）
```

前端规则：

| 规则 | 说明 |
|---|---|
| R7 | 只有 `lib/tauri-bridge.ts` 可以 import `@tauri-apps/*` |
| R8 | `types/contracts.ts` 只能包含类型，不得 import 应用内其它模块 |
| R9 | `state/wizard-reducer.ts` 不得 import bridge 或 React |
| R10 | `invoke("<cmd>")` 的命令集合必须与 `lib.rs` 的 `generate_handler!` 完全一致；参数名（camelCase↔snake_case）必须一致 |
| R11 | 前端 `listen("<event>")` 的事件集合必须与 `events.rs` 常量一致 |
| R15 | 只有 `lib/local-storage.ts` 可以直接访问 `localStorage` |

## 5. 状态所有权地图

| 状态 | 唯一所有者 | 持久化位置 | 说明 |
|---|---|---|---|
| 会话 cookie、HTTP client、最近设置 cookie 的时间 | Rust `AppState` | `cookie.json`（app data dir，SavedSession{cookie,uid,screen_name}） | 前端只镜像 `isLoggedIn/username/currentUid` 用于展示 |
| 全局限速、取消标志、单下载槽位 | Rust `AppState` | — | 所有微博请求共用 1 次/秒节拍 |
| 备份（帖子 + 检查点 + 成品描述） | Rust `services/cache.rs` | `<输出目录>/.weibo-cache/posts.json` + `backup.json` | 前端只通过 `inspect_backup` 读 `BackupMeta` |
| 导出文件、图片 | Rust `services/export/*`、`image_store.rs` | `<输出目录>/` | 文件名规则只在 `file_naming.rs` |
| DeepSeek 密钥 | Rust `services/profile/ai_key.rs` | `ai-key`（app data dir，0600） | 前端只拿到"是否已配置" |
| UI 状态（登录态镜像、表单、处理进度、日志） | TS `WizardState`（reducer） | — | 单一 reducer，组件通过 context 读写 |
| 表单设置（筛选、时间范围类型、目录） | TS `lib/local-storage.ts` | localStorage `weibo-dl-settings` | |
| 最近备份目标 | TS `lib/local-storage.ts` | localStorage `wecun-recent-targets` | |
| 应用更新 | TS `hooks/useAppUpdater.ts` | — | |

## 6. 关键业务不变量（改代码前必须知道）

这些是历史上用事故换来的约束，对应测试在括号里。

1. **逐页处理是契约**：抓一页 → 展开长文 → 过滤 → 落盘 → 才翻下一页。整账号先攒内存再处理会导致中断续传丢帖。
   （`pipeline.rs` 测试 `resuming_after_a_stop_saves_every_post` 等）
2. **检查点 `schema == 2` 才可续传**；旧版本记录的是"最后抓到的页"而非"最后处理完的页"。（`checkpoints_from_older_versions_are_not_resumed`）
3. **续传匹配键**：uid、source_type、filter、起止时间、min_text_length、ignore_deleted 全部相同才续传；否则清掉旧检查点重来。
4. **增量更新规则**（Rust `update_allowed` 与 TS `canUpdateBackup` 必须一致）：内容规则相同，且起始时间不早于旧备份，才允许"只补新微博"。
5. **403/418/429 是风控拒绝，不是登录失效**；只有 401、`retcode=6102`、带 `wbBotDetector` 的 HTML 壳才登出。（`session_restore.rs`、`weibo_api` 测试）
6. **收藏没有时间范围、没有总量**：进度不显示百分比；`uid` 记为登录账号，避免串号续传。
7. **导出只读备份，不联网**：`export_posts` 只读 `.weibo-cache`。
8. **长度过滤只在博主模式、且在展开长文之后**生效。
9. **文件名/目录名是用户数据契约**：`{作者}_{类型}_{日期}.md|html`、`obsidian/{日期}-{标题≤10字}.md` + `index.md`、
   `images/{日期}_{mblogid}.{ext}`、`{作者}_画像分析.md`。改名等于让用户已有目录失效。
10. **所有微博请求（含查博主、识别当前用户）共用同一节拍**，避免用户在下载中输入链接时插队触发风控。

## 7. 构建与验证

```bash
npm ci && npm run build            # tsc + vite build
npm test -- --run                  # vitest
npm run check:arch                 # 架构与契约检查（R1–R5、R7–R15，共 14 条）
npm run check:versions             # 版本号一致（package.json / package-lock / Cargo.toml / Cargo.lock）
cd src-tauri && cargo test         # Rust 单元 + 集成测试（live_export_smoke 默认 ignore）
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings
```

版本号的唯一来源：`package.json`（npm）与 `src-tauri/Cargo.toml`（Cargo）——两个生态各自的清单，缺一不可；
`tauri.conf.json` 不写 `version`，Tauri 回落到 `Cargo.toml`。`package-lock.json`、`Cargo.lock` 由工具维护但必须一致。

## 8. 发布

推送到 `main` 即发布：`.github/workflows/build.yml` 先跑测试与 `check:arch`，再三平台构建，
`scripts/release.mjs prepare` 在 PR 上演练拼装 Release，在 main 上真正发布。详见
`docs/superpowers/specs/2026-11-25-release-pipeline-design.md`。
