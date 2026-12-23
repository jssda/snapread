# M3 设置界面实现与验证记录

验证日期：2026-12-23。工作树：`hermes-dsh/settings-ui-a220`（分支 `hermes-dsh/settings-ui-a220`）。

## 背景

此前修改配置只能手工编辑 `~/.config/snapread/config.toml`，没有窗口化入口。本轮新增
GTK4 设置窗口、`snapread settings` 子命令与结果面板设置按钮，让 OCR、翻译、代理、抓图/标注、
面板等常用配置可以在窗口中查看和修改，同时保留全部未在界面暴露的字段。

## 实现

### 新 crate `snapread-settings`

- 加入 workspace（`crates/snapread-settings`），依赖 `snapread-core`、`gtk4`（workspace 的
  `gtk4 0.11.5`）与 `toml`。
- `run_settings(config_path, lang) -> Result<()>`：初始化 GTK，创建普通 toplevel 窗口
  （非 layer-shell，标题由 i18n 提供，中文为「snapread 设置」），默认尺寸 760x680，
  内容放在垂直 `ScrolledWindow` 中，阻塞运行 `glib::MainLoop`，关闭窗口后返回。
- `form.rs`（不依赖 GTK，可单测）：
  - `SettingsForm`：界面字段全部使用字符串/布尔保存，`timeout_ms` 也保存为文本以便提示输入错误；
    同时保留未暴露字段（`capture.annotate_mode`、`annotate.order`、`annotate.external_command`、
    `ocr.order`、`ocr.llm.timeout_ms`、`translate.google.timeout_ms`、
    `translate.llm.timeout_ms`），保存时原样写回。
  - `SettingsForm::from_config` / `to_config`：表单与 `Config` 双向转换；翻译 LLM 覆盖项
    留空或空白时转为 `None`（继承 OCR LLM），`proxy_mode` 下拉额外提供「继承 OCR LLM」选项。
  - 下拉选项与解析：OCR 引擎（auto/rapidocr_py/llm）、翻译引擎（inherit/google/llm）、
    12 种目标语言（code + label）、代理模式（system/direct/custom）、抓图后端
    （auto/dms/grim/portal/gnome/macos/win/x11）、标注后端
    （auto/host/external/builtin/none）、面板后端（auto/gtk-layer/gtk-window/none，
    兼容 `gtk_layer`/`gtk_window` 拼写，写回时沿用 core 的 snake_case 序列化）、
    自动复制模式（text/translation/both）。
  - `load_form_from_path`：复用 core 的 `config::load_from_path`（缺失文件返回默认值，
    非法配置返回错误）。
  - `save_form_to_path`：先 `to_config` 解析并调用 `Config::validate()` 校验（含目标语言与
    自定义代理必填等规则），校验失败直接返回错误、不写文件也不生成备份；通过后用
    `toml::to_string_pretty` 序列化，若目标文件已存在先备份为 `<path>.bak`，再写临时文件并
    rename 覆盖。
- `ui.rs`：
  - 分区：OCR（引擎、rapidocr_python/rapidocr_helper 路径、lang、timeout_ms）；
    OCR LLM（base_url、endpoint、model、api_key_env、proxy_mode、proxy）；
    翻译（engine、target_lang、Google proxy_mode/proxy、LLM 覆盖区，带「留空表示继承 OCR LLM」
    提示与输入框占位符、覆盖 proxy_mode 下拉）；抓图/标注（capture.backend、annotate.backend）；
    面板/其他（panel.backend、copy_mode、remember_position 开关、notify.enabled 开关、
    general.lang）。
  - 底部：配置文件路径显示、错误提示行、状态行、「重新加载」「保存」按钮。
  - 保存成功显示「已保存」并清除错误；失败显示「保存失败: 原因」且不写文件；
    重新加载成功后重新填充全部控件并显示「已重新加载」，读取失败显示原因且保留当前编辑内容。
  - 初始读取配置失败时使用默认表单并显示错误，窗口仍可打开；关闭窗口直接退出，不做未保存确认。
- 主题样式沿用面板的 `~/.config/gtk-4.0/dank-colors.css`（若存在）与少量内置 CSS。
- `Config` 在 core 中原本已派生 `Serialize`/`Deserialize`，本轮未修改其结构；仅在 core 的
  `i18n.rs` 增加设置界面与面板按钮的中英文文案。

### CLI

- `crates/snapread-cli/src/main.rs`：新增 `Settings` 子命令（无参数），在加载配置之前处理，
  调用 `snapread_settings::run_settings(&config_path, lang)`；语言优先取合法配置的
  `general.lang`，配置非法时回退环境语言，使损坏的配置也能打开设置窗口查看错误。
- `snapread doctor` 在配置文件路径行后新增提示，说明图形化设置 `snapread settings` 修改同一配置文件。

### 结果面板

- `crates/snapread-panel/src/ui.rs`：顶部控件行新增「设置」按钮，点击后用
  `std::env::current_exe()` 以 detached 方式启动 `settings` 子命令（stdin/stdout/stderr 重定向到
  null），不阻塞面板；启动失败在 stderr 打印提示。

## 测试与验证

在工作树内执行（设置 `TMPDIR` 到工作树可写目录以避开只读 scratch 路径）：

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`：169 个单元测试全部通过，0 个 doctest：
  - `snapread-adapters`：69
  - `snapread-annotate`：17
  - `snapread-cli`：6
  - `snapread-core`：49
  - `snapread-panel`：19（新增 1 个测试：设置按钮命令参数为 `settings`）
  - `snapread-settings`：9（新增表单与 Config 往返保留隐藏字段、字段编辑映射、翻译 LLM
    留空继承、非法表单拒绝、校验失败不写文件、保存备份与重新加载往返、缺失配置默认值、
    配置序列化往返、全部下拉选项映射）
- 新增测试均不初始化 GTK、不打开窗口、不访问真实网络。
- 非交互冒烟：`snapread --help` 列出 `settings` 子命令；`snapread config path` 与
  `snapread doctor` 输出配置文件路径及设置提示。

## 未验证 / 待人工验证

本环境遵循约定未运行交互式 GUI 程序，以下视觉与交互效果需要在真实图形会话中确认：

- `snapread settings` 打开普通 toplevel 窗口（非 layer-shell），标题、760x680 尺寸与滚动区域是否正常。
- 结果面板顶部「设置」按钮点击后是否弹出独立设置窗口且面板不阻塞；重复点击是否可打开多个窗口。
- 各分区控件、下拉选项、开关与占位符（尤其翻译 LLM 覆盖区「留空继承 OCR LLM」）的实际显示与可读性。
- 修改若干字段保存后 `config.toml` 内容是否正确、旧文件是否生成 `.bak`、未暴露字段是否保留；
  `snapread config validate` 是否通过。
- 非法输入（如 timeout 非数字、custom 代理留空、目标语言非法）保存时错误提示行是否显示且文件未被改写。
- 「重新加载」在外部修改配置文件后的刷新效果，以及读取损坏配置时的错误提示。
- 保存成功「已保存」提示与重新加载「已重新加载」提示的显示。
- 关闭窗口后进程退出行为；未保存修改不做确认（按需求简化）。
- 面板「设置」按钮在无显示环境或可执行文件启动失败时的 stderr 提示。
