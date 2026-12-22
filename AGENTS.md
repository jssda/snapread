# AGENTS.md — snapread 约定

- 方案与决策以 `docs/plan.md` 为准。
- Rust workspace；core（`snapread-core`）不得依赖任何平台 API 或 GUI 库。
- 平台差异只放在 `snapread-adapters/*`；trait 定义在 core。
- 不要复制 Satty（MPL-2.0）或 DMS（内嵌 QML）的代码；只参考交互设计。
- 外部交互只用：命令行 + 文件/JSON、HTTP。不要 import/link 宿主私有 API。
- 单元测试不得访问真实网络（LLM/Google 用本地 mock HTTP server 或 trait stub）。
- 提交前：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`。
- 配置文件：`~/.config/snapread/config.toml`；状态：`~/.local/state/snapread/state.json`。
- CLI 退出码：0 成功，2 用户取消，1 失败。
- OCR 输入：标注后图（若标注了）否则原图；OCR JSON 契约见 `docs/plan.md`。
- 不要修改主检出以外的东西；不要 sudo；不要运行交互式 GUI 程序（DMS 覆盖层/GTK 窗口）。
