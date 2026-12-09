# 微存 (Wecun)

一个跨平台的桌面应用，可以下载并导出为多种格式指定博主的全部微博内容。

## 功能特性

- 🔍 下载任意指定博主的原创微博/所有微博
- ⭐ 下载登录账号的收藏微博
- 🖼️ 可选是否包含图片
- 📅 可选全部微博或指定时间段内的微博
- 📄 导出为多种格式：HTML、Markdown（单文件）、Markdown（分文件 / Obsidian 兼容）
- 🔄 增量更新：保存目录里已有同一博主的备份时，只补上新发的微博
- 📊 画像分析：本地统计图表；可选的 AI 深度画像，需要在应用里填写 DeepSeek API Key
- 🪟 支持 Windows、macOS（Apple Silicon & Intel）和 Linux

## 快速开始

### 下载

前往 [Releases](../../releases) 页面下载对应平台的安装包：
- **macOS** (Apple Silicon & Intel): `.dmg` 文件
- **Windows**: `.exe` 安装包
- **Linux**: `.deb` 或 `.AppImage` 文件

### 使用说明

1. 打开应用
2. 在应用内登录微博
3. 选择下载来源：「博主主页」或「我的收藏」
   - **博主主页**：输入目标博主主页地址，例如 `https://www.weibo.com/u/2166767661`
   - **我的收藏**：无需输入，将下载当前登录账号的收藏微博
4. 选择下载选项（原创/全部、时间范围、是否含图片）
5. 选择保存目录并开始下载
6. 下载完成后选择导出格式（Markdown / HTML）并导出

> ⚠️ 如果登录失效，应用会提示重新登录。

## 从源码构建

### 前置条件

- Node.js 20+（建议 20.19+ 或 22.12+）
- Rust 1.88+
- macOS: Xcode Command Line Tools
- Windows: Visual Studio Build Tools
- Linux: `libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libappindicator3-dev`、`librsvg2-dev`、`patchelf`

### 构建步骤

```bash
# 安装依赖
npm install

# 开发模式
npm run tauri dev

# 构建安装包
npm run tauri build
```

构建产物位于 `src-tauri/target/release/bundle/` 目录下。

## 导出格式说明

| 格式 | 说明 |
|------|------|
| Markdown（单文件） | 所有微博合并在一个 `.md` 文件中（`{作者}_{类型}_{日期}.md`） |
| Markdown（分文件 / Obsidian 兼容） | 每条微博一个 `.md` 文件，带 YAML front matter，存放在 `obsidian/` 子目录并生成 `obsidian/index.md` |
| HTML（单文件） | 所有微博合并在一个 `.html` 文件中，可直接在浏览器中查看 |

## 发布流程

- **正式发版方式**：基于 `main` 分支创建并推送 `v*` 标签（如 `git tag v1.0.11 && git push origin v1.0.11`），或在 GitHub Actions 页面选择 **`main` 分支**手动触发 `Build Desktop App` 的 `workflow_dispatch`（非 `main` 分支手动触发会直接失败），才会执行三端（macOS universal / Windows / Linux）全量签名构建、完整产物装配校验（`Assemble release`）并发布 GitHub Release。
- 版本号的来源是 `package.json`（npm）和 `src-tauri/Cargo.toml`（Cargo / Tauri，`tauri.conf.json` 不单独写版本）；`package-lock.json` 与 `Cargo.lock` 由工具维护。每次发布前先升版本号（`npm version <x.y.z>` 后改 `Cargo.toml` 并更新 `Cargo.lock`），`npm run check:versions` 会检查四处是否一致；推送 `v*` 标签时 CI 还会校验标签与 `package.json` 版本一致。
- 版本号对应的 Release 已存在时，发版流程会直接失败，不会覆盖已发布的文件。
- **日常合并与 PR 校验**：推送到 `main`（非 tag）仅按变更路径执行测试（纯文档/LICENSE 变更会跳过重型任务），不会触发发版；Pull Request 会运行测试及 Windows/Linux 打包校验（跳过 macOS universal 以节省 CI 计费，落地页 `landing/` 仅在对应目录改动或正式发版时构建）。

## 测试与架构检查

### 前端与架构守卫

```bash
npm run check          # 版本号一致性 + 架构边界与 IPC 契约检查
npm run build          # TypeScript 类型检查 + 前端构建
npm test -- --run      # Vitest 单元测试与组件测试
```

### Rust 测试与代码规范

```bash
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### Smoke Checklist

- [ ] 应用可以正常启动
- [ ] 已登录状态下重新打开应用可自动恢复登录态，进入工作台并显示账号与「退出账号」
- [ ] 应用内登录状态可以成功保存并用于请求
- [ ] 输入有效微博主页地址后可以拉取用户信息
- [ ] 「仅原创 / 全部微博」筛选符合预期
- [ ] 指定时间范围下载结果正确
- [ ] 长微博可以导出完整正文
- [ ] Markdown 单文件导出成功
- [ ] Markdown 分文件（Obsidian）导出成功，包含 `obsidian/index.md`
- [ ] HTML 导出成功且可在浏览器中正常显示
- [ ] 下载缓存正确写入，重复导出无需重新下载
- [ ] 已有备份目录可被识别，支持增量更新与直接导出
- [ ] 勾选图片下载时 `images/` 目录生成成功
- [ ] 「打开目录」按钮可用
- [ ] 取消下载后任务能及时停止，并支持从断点继续
- [ ] 无效或过期登录状态会提示重新登录

## 技术栈

- **前端**: React + TypeScript + Vite
- **后端**: Rust (Tauri 2)
- **HTTP**: reqwest
- **打包**: Tauri Bundler

## 微博 API

本应用使用微博网页版 AJAX 接口，通过应用内登录后的会话进行身份验证。主要接口包括：
- `/ajax/profile/info` — 获取用户信息
- `/ajax/statuses/searchProfile` — 获取博主微博列表（分页）
- `/ajax/favorites/all_fav` — 获取收藏微博列表（分页）
- `/ajax/statuses/longtext` — 获取长微博全文

## 注意事项

- 请遵守微博的使用条款，不要频繁大量下载
- 应用内置 1秒/次 的请求频率限制
- 下载过程中可以随时取消
- 图片会下载到 `images/` 子目录

## License

MIT
