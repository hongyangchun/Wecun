# Copilot instructions for Wecun

- Write all user-facing UI copy, progress messages, and error text in Simplified Chinese.
- Treat exported filenames and directories (`{author}_{type}_{date}.md|html`, `obsidian/{date}-{title}.md`, `obsidian/index.md`, `images/{date}_{mblogid}.{ext}`, `{author}_画像分析.md`) as user data contracts. Do not rename them when refactoring or updating tests.
- Keep `src/lib/validation.ts#canUpdateBackup` and `src-tauri/src/services/pipeline.rs#update_allowed` semantically identical.
