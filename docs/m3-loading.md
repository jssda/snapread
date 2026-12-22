# M3 面板加载态实现与验证记录

验证日期：2026-12-22。工作树：`hermes-dsh/loading-state-4892`（分支 `hermes-dsh/loading-state-4892`）。

## 背景

此前 `snapread capture region` 在抓图（含标注）完成后先同步执行 OCR 与翻译，全部完成后才弹出结果面板；
OCR/翻译耗时数秒期间用户没有任何可见反馈。本轮改为抓图完成后立即显示带 spinner 的 loading 面板，
OCR/翻译在后台线程执行，完成后通过主线程定时器轮询更新控件。

## 实现

### core（无平台/GUI 依赖）

新增 `crates/snapread-core/src/panel.rs`：

- `PanelStage { Ocr, Translate }`、`PanelPhase { Recognizing, Translating, Idle, Failed }`。
- `PanelUpdate` 事件：`Started { stage }`、`OcrReady { original }`、`TranslationReady { translation }`、
  `Failed { stage, error }`。
- `PanelViewState`：纯状态机，维护 `original`、`translation`、`phase`、`error`、`failed_stage`。
  - `from_model`：空模型进入 `Recognizing`，有错误进入 `Failed`，否则 `Idle`。
  - `begin_job`：重跑开始时按计划进入 `Recognizing` 或 `Translating`，清空旧译文与错误。
  - `apply`：`OcrReady` 立即写入原文并进入 `Translating`；`TranslationReady` 写入译文进入 `Idle`；
    `Failed` 保留已有原文、清空译文、记录错误与失败阶段。
  - 查询方法：`is_busy`、`controls_enabled`、`can_copy_original`、`can_copy_translation`、
    `status_key`、`translation_placeholder_key`。
- `RerunPlan { TranslateOnly, OcrAndTranslate }` 与 `decide_rerun_plan` / `plan_for_request`：
  已有原文且 OCR 引擎未变化时只重跑翻译；OCR 引擎变化或原文为空时重跑 OCR+翻译。
- `PanelJob`：后台任务描述（计划、图片路径、可选已有原文、OCR/翻译引擎、目标语言）。
- `PanelWorker` trait 与 `ThreadPanelWorker`：`start` 使用 `std::thread::spawn` 启动后台任务；
  发送端用 `Mutex<PanelUpdateSender>` 包装以满足 `Send + Sync`。
- `PanelJobRunner` 回调 trait 与 `PanelUpdateSender`：由 CLI 实现具体 OCR/翻译执行，在后台线程内
  按阶段发送 `PanelUpdate`。
- `traits.rs` 的 `Panel` trait 新增 `show_live(model, image, updates, worker)`，默认实现回退到 `show`。
- `pipeline.rs` 抽出 `run_capture`（抓图 + 可选标注），`run_pipeline` 复用它，行为不变。
- `i18n.rs`：`panel.loading` 改为「正在识别文字…」/「Recognizing text…」，
  新增 `panel.translating`「正在翻译…」/「Translating…」。

### CLI

`crates/snapread-cli/src/main.rs`：

- 仅在启用面板（非 `--json`、非 `--no-panel`、面板后端解析结果非 `none`）时走异步面板路径：
  先解析 OCR/翻译选择并执行 `run_capture`，然后构造 loading 态的 `PanelModel`，创建 channel 与
  `ThreadPanelWorker`，启动初始 `OcrAndTranslate` 任务，再调用 `panel.show_live`。
- `CliPanelJobRunner` 实现 `PanelJobRunner`：
  - `TranslateOnly`：发送 `Started { Translate }`，仅调用翻译引擎，成功后发送 `TranslationReady`，
    失败发送 `Failed { Translate, error }`。
  - `OcrAndTranslate`：发送 `Started { Ocr }`，OCR 成功后立即发送 `OcrReady` 再发送
    `Started { Translate }`，翻译完成后发送 `TranslationReady`；OCR/翻译失败分别发送对应阶段
    `Failed`。LLM inherit 单请求合并模式仍保留，成功后依次发送 `OcrReady`、`Started { Translate }`、
    `TranslationReady`。
  - 共享 `Arc<AtomicBool>` 记录最终是否失败，面板关闭后沿用原有退出码语义（失败 1，成功 0）。
- 自动面板后端在 `show_live` 出错时仍保留原有 fallback：打印警告并用已抓取的图片同步执行
  OCR+翻译、输出与 M1 相同的 stdout。
- `--json` 与 `--no-panel` 路径保持原同步流水线，输出格式与字段不变；输出打印逻辑抽为
  `print_capture_output` 供非面板路径与面板 fallback 复用。

### GTK 面板

`crates/snapread-panel/src/ui.rs`：

- 新增 `LivePanel { image, updates, worker }`；`GtkPanel::show_live` 进入实时模式。
- 主线程用 `glib::timeout_add_local(40ms)` 轮询 `mpsc::Receiver<PanelUpdate>`，在主线程应用状态并
  刷新控件；窗口关闭时移除定时器 source。后台线程只发送 channel 消息，不直接调用 GTK。
- 控件刷新 `render_panel`：
  - `Recognizing`：错误条区域显示 spinner + 「正在识别文字…」，原文/译文区按状态显示。
  - `Translating`：显示 spinner + 「正在翻译…」，原文区显示已识别的原文，译文区显示
    「正在翻译…」占位。
  - `Idle`：隐藏状态条，显示原文与译文。
  - `Failed`：状态条显示「错误: 原因」并显示重试按钮，保留原文，清空译文。
  - 加载期间（`Recognizing`/`Translating`）禁用 OCR/翻译引擎下拉、目标语言下拉、重新识别按钮、
    复制原文/复制译文按钮；非加载期间按当前内容是否为空启用复制按钮。
- 下拉选择变化（`connect_selected_notify`）、重新识别按钮、重试按钮都走同一触发逻辑：
  先立即调用 `begin_job` 渲染 loading 态，再调用 `worker.start(job)` 启动后台任务。
  下拉变化会自动触发重跑；若仅目标语言或翻译引擎变化且已有原文，只重跑翻译。
- 应用更新时维护 `PanelModel` 的当前字段：仅在 `OcrReady` 时把当前 OCR 引擎更新为产生原文的引擎，
  仅在 `TranslationReady` 时更新当前翻译引擎与目标语言。这样 OCR 重跑失败后保留旧原文时，
  重试仍会因下拉 OCR 引擎与当前原文对应引擎不同而重跑 OCR+翻译。
- 复制按钮改为从共享的当前状态读取原文/译文（不再使用初始 model 快照），空数据时禁用。
- 静态 `show` 路径仍保留原有行为（重跑返回 `PanelOutcome::Rerun`）。

## 测试与验证

在沙箱环境执行（工作树内 `target/cargo-home` 与 `target/tmp`）：

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：128 个单元测试全部通过，无 doctest 失败：
  - `snapread-adapters`：69
  - `snapread-core`：47（新增 5 个面板测试：加载状态转换、失败保留原文、重跑开始状态、
    下拉重跑决策、后台线程更新顺序）
  - `snapread-panel`：10
  - `snapread-cli`：2（新增 `CliPanelJobRunner` 无网络失败路径测试）
- 新增测试均不访问真实网络，也不初始化 GTK 或打开窗口。

## 未验证 / 待人工验证

本环境遵循约定未运行交互式 GUI 程序，以下视觉与交互效果需要人工在真实图形会话中确认：

- 抓图界面关闭后 loading 面板是否立即出现，spinner 与「正在识别文字…」/「正在翻译…」是否可见。
- OCR 完成后原文是否立刻出现、译文区是否显示「正在翻译…」，翻译完成后是否更新为译文。
- 加载期间复制按钮、三个下拉与重新识别按钮的禁用视觉状态。
- 失败时错误条文案、保留原文、重试按钮与重试 loading 态的实际表现。
- 下拉自动触发重跑、仅改语言/翻译引擎时只重跑翻译的实际耗时与交互；重新识别按钮触发重跑。
- 面板关闭时后台线程仍在运行的情况下进程退出是否干净（当前为 detached thread，发送失败忽略）。
- 复制按钮在加载态禁用后，非加载态恢复启用的实际交互。
- LLM inherit 单请求合并模式下 OCR 与翻译同时返回，可能直接跳到最终结果，不会停留显示
  「正在翻译…」占位；这是单请求合并的固有限制，未做人工视觉验证。
- `--json` 与 `--no-panel` 的真实抓图冒烟未在本轮重新运行，仅确认代码路径与输出打印逻辑保持不变，
  且单元测试通过。
