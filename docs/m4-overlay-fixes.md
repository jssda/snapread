# M4 覆盖层问题修复记录

验证日期: 2026-12-23. 工作树: `hermes-dsh/overlay-fixes-9d8b` (分支 `hermes-dsh/overlay-fixes-9d8b`).
基线提交: `174eb35` (merge: builtin GTK4 overlay annotator).

本轮修复用户实测自研覆盖层 (`snapread-annotate`) 的 4 个问题:

1. 遮罩弹出慢 (约 2s), 连按 Print 会弹出两个遮罩层.
2. 截图中输入文字时 fcitx5 候选框不弹出.
3. 键位启动时失败被静默吞掉 (无终端).
4. 需要可验证的分阶段耗时与文档记录.

## A. 单实例锁

实现位于 `crates/snapread-annotate/src/lock.rs`:

- 锁文件: `$XDG_RUNTIME_DIR/snapread/overlay.lock`; 未设置 `XDG_RUNTIME_DIR` 时回退
  `$TMPDIR/snapread/overlay.lock`.
- 使用标准库 `File::try_lock()` (Unix 上为 `flock`) 非阻塞加锁; 获取失败返回
  `Ok(None)`, 不等待.
- `OverlayLock` 持有打开的文件描述符, 在 `Drop` 时 `unlock()`; 覆盖层返回前锁一直存活.
- CLI `snapread capture region|draw` 在默认 `annotate.backend=auto` 且 `order` 第一项为
  `builtin` (或显式 `backend=builtin`) 时, 在探测和抓图之前就尝试加锁; 已持锁则直接返回
  退出码 0, 不探测、不抓图、不弹窗、不写错误日志.
- 其他 `annotate.order` 组合在 `resolve_annotate` 确认选中 `builtin` 后、进入抓图前加锁.
- `snapread annotate <in> <out>` 的 builtin 分支同样在启动覆盖层前加锁, 已持锁退出码 0.
- 锁传入 `run_overlay_with_loader_locked`, 覆盖层退出 (确认/取消/出错) 后才释放;
  库入口 `run_overlay` / `run_overlay_with_loader` 也会自动加锁, 已持锁返回
  `OverlayAction::Canceled` (退出码 2).

测试与进程级验证:

- 单元测试 `lock::tests::lock_path_prefers_runtime_dir_and_falls_back_to_temp` 与
  `lock::tests::second_acquire_is_busy_until_first_lock_is_dropped`.
- 进程级验证: 用 Python `fcntl.flock` 预先锁住 `$XDG_RUNTIME_DIR/snapread/overlay.lock`,
  在临时 `XDG_RUNTIME_DIR`/`XDG_STATE_HOME` 下执行 `snapread capture region`:
  退出码 0, `cli.lock_busy: 0.1ms`, `cli.total: 0.6ms`, 未创建 `last-error.log`.

## B. 启动速度优化与分阶段计时

### 原因分析

基线流程在进入覆盖层前是串行的:

1. CLI 动态链接 GTK4/gtk4-layer-shell 等系统库, 进程启动本身有固定开销.
2. `cmd_capture` 像 `doctor` 一样无条件探测 dms/portal/grim/x11 四个抓图后端:
   dms 探测执行 `dms screenshot --help`, portal 探测执行 `gdbus introspect`.
3. `run_builtin_capture` 先同步执行 `dms screenshot full`, 再把文件交给 `run_overlay`.
4. `run_overlay` 在 GTK 初始化之前同步解码整屏 PNG, 之后才创建窗口并显示.
5. 全屏图解码完成后才第一次绘制; 用户在此之前看不到任何反馈.

### 采用的优化

- 抓图后端探测按需进行: `annotate` 流程中 `auto` 按 dms -> portal -> grim -> x11 顺序
  探测, 第一个可用即停止; 显式后端只探测该后端. 默认 Hyprland+DMS 环境不再执行
  portal 的 `gdbus introspect` (也不执行 grim/x11 的路径探测). `doctor` 仍保留全部候选探测.
- 并行执行抓图与 GTK 启动: `run_overlay_with_loader_locked` 在工作线程中运行
  loader (CLI 传入 `dms screenshot full` 抓图闭包) 并解码 PNG; 主线程同时执行
  `gtk::init`、安装 CSS、创建窗口和控件.
- 截图到位前先显示暗色全屏遮罩: 状态中的图片改为 `Option<ImageSurface>`; 无图时
  draw 回调填充深色 (`rgba(0.05,0.05,0.05,1.0)`) 全屏遮罩, 此时忽略选区/绘制点击;
  图片到达后替换为正常的压暗截图背景.
- PNG 解码移到后台线程, 并通过 `ImageSurface::take_data()` 得到 `ImageSurfaceDataOwned`
  (实现 `Send`), 主线程 `into_inner()` 还原 surface, 避免像素数据拷贝.
- 主线程用 5ms 的 `glib::timeout_add_local` 轮询后台 channel; 若截图在窗口显示前
  已完成/已失败, 直接走快速路径 (成功先装载图片再 present; 失败不显示窗口直接返回错误).
- 窗口初始 `default_size` 不再依赖已解码图片; 图片到达后再更新.

### 分阶段计时

设置 `SNAPREAD_TIMING=1` 时, 各阶段耗时写 stderr, 格式为
`[snapread-timing] <phase>: <n.n>ms`.

CLI 阶段:

- `cli.total`: 从 `main` 入口到退出
- `cli.lock_early` / `cli.lock` / `cli.lock_busy`: 单实例锁获取
- `cli.probes`: 抓图后端探测
- `cli.setup`: `cmd_capture` 入口到进入抓图/覆盖层前
- `cli.overlay_total`: 覆盖层调用总耗时

覆盖层阶段:

- `overlay.lock`, `overlay.gtk_init`, `overlay.css`, `overlay.window_build`,
  `overlay.present`
- `overlay.first_dark_frame`: 首次绘制暗色遮罩 (相对覆盖层入口)
- `worker.capture`, `worker.decode`, `worker.total`: 后台线程抓图与 PNG 解码
- `overlay.image_applied`: 后台图片装载到主线程状态 (相对覆盖层入口)
- `overlay.first_image_frame`: 首次绘制带截图的背景 (相对覆盖层入口)

### 实测数据 (优化前 vs 优化后)

测量环境: 本工作树, 2026-12-23, release 构建, 无交互 GUI 会话 (按约定不打开 GTK 窗口).
机器负载有波动, 因此同时给出中位数与范围. 基线二进制为修改前构建的
`target/tmp/snapread-baseline`; 优化后为 `target/release/snapread`.

| 阶段 | 优化前 | 优化后 | 说明 |
|---|---|---|---|
| 进程启动 (`snapread config path`, 动态链接 GTK) | 中位 49.5ms (42.0-143.0ms) | 中位 41.8ms (40.0-47.3ms) | 仅作启动基线参考, 两版无实质差异 |
| 抓图探测 (capture 流程) | dms 37.3ms + portal 59.9ms + 其他路径检查, 约 100ms | 只探测 dms, 实测 `cli.probes` 52.0ms | 默认 Hyprland+DMS 省去 portal `gdbus introspect` |
| `dms screenshot full` | 中位 176.0ms (168.4-229.0ms); 高负载时曾测到 345-625ms | 同左 (在后台线程执行) | 用户实测约 0.25s, 本机中位约 0.18s |
| 整屏 PNG 解码 (2560x1440, cairo `create_from_png`) | 中位 112ms (91.3-119.7ms), 在 GTK 初始化前同步执行 | 同左, 移到后台线程 | 用同一 cairo 函数的小型 C 基准测量 |
| 非 GUI 阶段串行合计 (启动 + 探测 + 抓图 + 解码) | 约 438ms (不含 GTK/窗口) | 关键路径只剩启动 + 探测 + `max(抓图+解码, GTK+建窗)` | 抓图与解码不再串行叠加在 GTK 启动之前 |
| 用户报告按下 Print 到遮罩可见 | 约 2000ms | 目标争取 < 600ms, 待图形会话人工实测 | 见下节"未验证项" |

补充说明:

- 优化后 `run_overlay` 会先显示暗色遮罩, 因此"遮罩可见"不再等待 `dms screenshot full`
  和 PNG 解码; 截图在后台线程完成后替换为正常压暗背景.
- 在失败路径上验证过计时日志: 用无效 `WAYLAND_DISPLAY` 执行 `snapread capture region`
  时输出 `cli.lock_early: 0.1ms`, `cli.probes: 52.0ms`, `cli.setup: 52.5ms`,
  `cli.overlay_total: 70.9ms`, `cli.total: 138.0ms`, 并正确写入 `last-error.log`.
- GTK 初始化、窗口构建、present 与首次绘制帧的实际耗时依赖真实 Hyprland 会话, 本轮
  按约定未运行交互式 GUI, 未取得实测值; 需要人工设置 `SNAPREAD_TIMING=1` 后确认
  `overlay.gtk_init` / `overlay.window_build` / `overlay.present` /
  `overlay.first_dark_frame` 是否满足 < 600ms 目标.

## C. IME 文字输入方案

### 原因调查

- Hyprland 上 layer-shell 表面与 text-input-v3/fcitx5 的组合存在已知问题
  (参考 hyprwm/Hyprland discussion #13881, #15827): layer-shell 表面上的输入法上下文
  容易无法激活或候选框不显示.
- 覆盖层原先使用 `Layer::Overlay`; fcitx5 候选窗本身是 layer-shell 的 Overlay 层,
  同层窗口可能被我们的全屏覆盖层盖住.
- 原先 `GtkEntry` 作为覆盖层 `Overlay` 容器的子控件直接放在 layer-shell 窗口内,
  同样受 layer-shell IME 问题影响.

### 采用的方案 (组合)

1. 覆盖层默认层从 `Layer::Overlay` 降为 `Layer::Top`, 保证 fcitx5 候选窗所在的
   `Overlay` 层始终在覆盖层之上.
2. 文字输入改为普通 xdg toplevel 小窗 (非 layer-shell, 无边框, 不可缩放, 默认宽 320)
   内的 `GtkEntry`; 该窗口在点击文字工具时按需创建, 每次提交/退出编辑后销毁, 不增加
   启动阶段的窗口创建开销.
3. 编辑期间把覆盖层临时降到 `Layer::Bottom` 并设置 `KeyboardMode::None`, 让普通
   toplevel 输入窗显示在覆盖层之上并接收键盘焦点/IME; 提交或退出编辑后恢复
   `Layer::Top` + `KeyboardMode::Exclusive`, 调用 `window.present()` 并让绘图区重新
   获得焦点. gtk4-layer-shell 文档说明 layer 可在运行时切换 (旧版协议下会 remap).
4. 输入窗行为:
   - `Enter` / `Esc`: 提交当前文字并退出编辑 (再次按覆盖层的 `Esc` 才取消覆盖层).
   - `Ctrl+E`: 先提交文字, 再确认 OCR+翻译.
   - `Ctrl+O`: 先提交文字, 再确认仅 OCR.
   - 输入窗关闭请求: 提交当前文字并退出编辑.
   - 点击覆盖层其他区域: 先提交当前文字, 再处理该次点击.
5. 文字标注位置: 仍由点击处经 `ViewTransform::view_to_image` 映射到原图像素坐标,
   提交时作为 `Shape::text` 插入 `AnnotationState`, 随选区裁剪一起合成导出.

### 已知限制与未验证项

- Wayland 的 xdg_toplevel 协议不提供客户端设置全局位置的能力; 因此普通输入小窗的
  屏幕位置由 Hyprland 决定 (通常在光标附近/居中), 无法严格"定位到点击处附近".
  文字标注本身在原图中的落点由点击坐标精确计算.
- 覆盖层在编辑期间切换到 `Layer::Bottom` + `KeyboardMode::None` 再恢复, 以及普通
  toplevel 与 layer-shell 的焦点交接, 需要真实 Hyprland 会话验证; 若合成器在切换层时
  remap 导致闪烁或焦点未回到覆盖层, 需要进一步调整.
- fcitx5 候选窗是否正常显示、中文输入、候选框位置与覆盖层/输入小窗的叠放关系,
  需在真实 Hyprland + fcitx5 会话人工验证.
- 未在 GNOME/X11 回退路径 (普通全屏窗口 + 普通输入窗) 下验证输入窗叠放与焦点.

## D. 面板模式失败可见

- 面板模式判定: `snapread capture ...` 且未使用 `--json`、`--no-panel`、
  `SNAPREAD_NO_PANEL` (即键位默认启动方式).
- 失败时:
  1. 写 `$XDG_STATE_HOME/snapread/last-error.log` (默认
     `~/.local/state/snapread/last-error.log`), 内容为 UTC 时间戳 + 错误文本, 覆盖为
     最近一次错误; 写入失败只打印 stderr, 不影响退出码.
  2. 调用 `notify-send "snapread" <错误>`; `notify-send` 不存在、启动失败或返回非 0
     均忽略.
- 覆盖的错误来源: 配置加载失败、抓图/覆盖层/GTK 初始化失败、结果面板初始化失败、
  面板后台任务失败 (OCR/翻译/非法引擎/非法目标语言, 记录最后错误)、面板 fallback
  翻译失败、非面板路径翻译失败.
- 不写日志的情况: 正常成功、用户取消 (`Canceled`, 退出码 2)、非面板模式
  (`--json` / `--no-panel` / `SNAPREAD_NO_PANEL`).
- 单元测试覆盖 UTC 时间戳格式化、日志文件写入与缺失 `notify-send` 忽略; 无效
  `WAYLAND_DISPLAY` 的进程级验证确认 `last-error.log` 写入了时间戳和
  `GTK 初始化失败` 错误, 且 `notify-send` 在无效 D-Bus 地址下静默失败.

## E. 测试与验证

在沙箱环境执行 (测试时设置 `TMPDIR=$PWD/target/tmp` 以避开只读临时目录):

- `cargo fmt --check`: 通过.
- `cargo clippy --all-targets -- -D warnings`: 通过.
- `cargo test`: 151 个单元测试全部通过, 无 doctest:
  - `snapread-core`: 49
  - `snapread-adapters`: 69
  - `snapread-annotate`: 17 (新增单实例锁 2, 计时开关 1, 后台解码数据移交 1,
    分数缩放/letterbox 点击映射 1)
  - `snapread-panel`: 10
  - `snapread-cli`: 6 (新增默认 builtin 提前加锁判定、UTC 时间戳、错误日志与
    notify 忽略 3)
- `cargo build --release`: 成功.

新增非 GUI 测试覆盖:

- 锁路径在 `XDG_RUNTIME_DIR`/临时目录间的回退.
- 同进程内第二次 `flock` 返回 busy, 释放后可再次获取.
- 计时环境变量真值解析.
- `load_png_transfer` 数据所有权移交后像素不变.
- 分数缩放与 letterbox 下点击坐标到图像坐标映射.
- 默认/显式 annotate 配置下 builtin 提前加锁判定.
- UTC 时间戳格式、错误日志写入、缺失 notify-send 被忽略.

## 未验证 / 待人工验证

本环境遵循约定未运行交互式 GUI, 以下需在真实 Hyprland/DMS 图形会话确认:

- 连续按两次 Print 只弹一个遮罩, 第二次进程快速退出 0.
- 按下 Print 到暗色遮罩可见的实际耗时; `SNAPREAD_TIMING=1` 下各 GUI 阶段耗时是否
  达到 < 600ms 目标.
- 截图到达后遮罩从纯暗色切换为压暗截图, 选区/绘制是否正常.
- 普通 xdg toplevel 输入小窗是否在覆盖层之上、是否获得键盘焦点、位置是否可接受.
- fcitx5 中文输入与候选框是否可见且不被覆盖层/输入窗遮挡; `Ctrl+E`/`Ctrl+O`/
  `Enter`/`Esc` 提交与确认行为; 提交后文字标注是否落在点击位置.
- 覆盖层从 `Layer::Top` 临时切到 `Layer::Bottom` 再恢复时是否有闪烁/焦点问题.
- `snapread annotate <in> <out>` builtin 分支的锁与输入行为.
- 真实 `notify-send` 通知外观 (仅验证了命令调用与缺失忽略).
- 覆盖层在抓图尚未完成时被 Esc 取消的情况下, 后台抓图线程/子进程与临时目录清理
  的竞态 (当前线程为 detached, 取消后不等待抓图线程结束).
- 多显示器/HiDPI 下输入小窗与文字标注位置.
