# Sleeve 路线图与架构边界

本文固化 Sleeve 客户端的完整路线（M0A / M0B / M1 / M2 / M3 / M4）、架构边界、环境与验收标准。后续里程碑按本文推进，改动路线时先改本文。

- 产品：**Sleeve**（中文副名「封套」），标语「安静地播放自己的唱片。」
- Sleeve 是 Sonust 音乐服务的客户端。Sonust 是服务端，不在本仓库、不作为本仓库的修改对象。
- 设计基准：Sonust 交互原型（唯一版本，只读参考，不在本仓库复制第二份设计稿）。
- 设计语言：唱片封套。深色默认、浅色模式；封面 3 pt 圆角、发丝线、无卡片；主界面绝不显示技术信息——原始文件直连、FLAC 码率、缓冲秒数、协议错误码、服务器地址都不出现在主界面上。

## 1. 里程碑

### M0A — 仓库创建 + nsh 全 Rust Android 可运行竖切（本次）

交付：

1. 公开仓库 `pingfury108/sonust-sleeve`，`main` 分支，MIT OR Apache-2.0。
2. Cargo workspace：`crates/sleeve-core`（纯 Rust 领域模型 + 播放队列 reducer）、`crates/sleeve-ui`（nsh 全 Rust UI）。
3. `nsh.json`：应用 id `top.pingfury.sleeve`、name `Sleeve`、version `0.1.0`、build `1`、`rust` 指向 `crates/sleeve-ui`、`root` 为 `App`、`theme` 为 `theme.json`、`appearance` 为 `dark`。
4. `theme.json`：Sleeve 明暗 token（`#0E0F11` / `#F2F2F0` / `#F0A63C` 等）。
5. 竖切 UI（mock 数据，不连 Sonust、不需要凭据）：
   - App 外壳：听 / 曲库 / 搜索 / 下载 四个底部导航，选中态正确；迷你播放器在播放过之后出现。
   - 听：标题、正在播放 / 继续播放 hero、最近播放、最近添加。
   - 曲库：10,000 条 mock 曲目的虚拟化列表（验证 nsh `List` 的回收与滚动），以及专辑 / 艺人分组。
6. 真实构建与设备验证：在构建机上用 nsh 0.11.1 构建 Android，安装并启动到已连接的设备，截屏存证。

验收标准：

- `cargo check --workspace`、`cargo test --workspace` 通过。
- `nsh package --target android --run`（或 `nsh run --target android`）成功安装并启动到设备；`adb devices` 可见设备，`docs/evidence/` 有真实截图；若失败，保留完整可复现步骤与原始错误摘要。
- 仓库无密钥、无 token、无私有路径、无构建产物；不引入 TSX。

### M0B — 真正的后台播放

- Android Media3（ExoPlayer）播放服务 + `MediaSession`：后台播放、通知、锁屏 / 耳机控制。
- nsh Rust UI 与 Android 播放服务的桥接（nsh 的 `#[native_module]` 模块函数 ↔ JNI；nsh 0.11.1 已带 `media_session`、`audio_player` 等跨平台 API，Android 侧的 Media3 接入方式在此里程碑实测确定）。
- 队列 reducer（`sleeve-core`）成为播放状态的唯一来源：`sleeve-core` 的 `Advance` 结果驱动播放器，播放器事件回写队列。
- 正在播放页与迷你播放器的进度、暂停 / 继续 / 上一首 / 下一首、随机与循环从占位变成真实行为。
- 验收：息屏后继续播放；通知与锁屏控制生效；拔掉耳机按系统预期暂停；队列行为与 `sleeve-core` 的单元测试一致。

### M1 — Sonust 接入与曲库

- `crates/sleeve-sonust`：Sonust HTTP 客户端（认证、曲库分页、封面、流地址），类型化错误；凭据存 `crates/sleeve-store`（Android Keystore），不进仓库、不进日志、不上主界面。
- 曲库页接真实分页（`List` 的 `on_load_more`），专辑详情、艺人、歌单、搜索。
- 正在播放页、歌词、队列页、下载页、设置页落地。
- 验收：登录后浏览真实曲库；断网 / 凭据失效时主界面只给一句话的静默提示（状态条），不显示协议错误码与服务器地址。

### M2 — 完整播放体验

- 歌词（逐行、翻译）、播放队列编辑、下载与离线、音质/输出设置（在设置页，不在主界面）。
- 通知与锁屏完善，播放中断恢复。

### M3 — 打磨

- 转场、手势（迷你播放器上滑打开正在播放）、大屏与折叠屏布局、无障碍。
- 启动时间与滚动性能的量化，参照 nsh 的性能文档。

### M4 — 发布

- 版本与更新通道、签名（release keystore 不入库）、`nsh package --target android` 产物分发。
- 崩溃上报（符号从 `.nsh/rust/android-rust-release/symbols/` 收集），隐私说明。

## 2. 架构边界

| 位置 | 职责 | 约束 |
|---|---|---|
| `crates/sleeve-core` | 领域模型（Track / Album / Artist）、播放队列 reducer、mock 曲库生成 | 纯 Rust。**不依赖 nsh**，不 import `nsh_core` / `nsh_base`；不做 I/O，不做 UI；`cargo test` 可独立跑 |
| `crates/sleeve-ui` | 主题 token 词汇、图标、组件库、页面、应用状态 | 只依赖 `nsh-core` / `nsh-base` / `sleeve-core`。不写业务规则（队列规则全在 core），不直接读网络 |
| `theme.json` + `nsh.json` | 设计 token 与应用清单 | token 值只在 `theme.json` 一处；代码里不出现裸色值 |
| `crates/sleeve-sonust`（M1） | Sonust API 客户端 | 只依赖 `sleeve-core` 的模型，不依赖 nsh |
| `crates/sleeve-store`（M1） | 凭据与本地缓存 | 凭据只走系统安全存储 |

已确立的边界（M0A 已遵守，后续不得破坏）：

1. **业务与 UI 分离**：`sleeve-core` 不含任何 `nsh` 依赖；队列的暂停 / 上一首 / 下一首 / 随机 / 循环 / 边界 / 不可播放跳过全在 core，并有单元测试。
2. **主题 token 独立于业务**：`crates/sleeve-ui/src/theme.rs` 只做「设计用词 → theme token」的映射（`hair`、`faint`、`s1`、`s2`…），业务代码与组件都不写 `#RRGGBB`。
3. **UI 组件库独立于业务**：`widgets.rs` 不知道 Sonust、不知道队列；页面（`pages.rs`）不知道颜色字面量。
4. **不做第二个设计版本**：原型是只读参考，本仓库不复制它、不生成 v2。
5. **主界面不显示技术信息**：无协议错误码、无服务器地址、无码率 / 缓冲秒数。

## 3. 环境

| 项 | 值 |
|---|---|
| nsh CLI | **0.11.1**（本地 macOS 与 Linux 构建机固定同一版本） |
| nsh crates | `nsh-core 0.11.1`、`nsh-base 0.11.1`（跟随 CLI 版本） |
| Rust | 构建机 1.99.1；nsh 要求 ≥ 1.97，edition 2024 |
| Android | SDK platforms;android-36、build-tools、platform-tools；NDK 25 / 26；`ANDROID_HOME` 指向 SDK |
| JDK | 21（`nsh package` 用 SDK build-tools 打 APK，不经 Gradle） |
| 设备 | `adb devices` 可见，`nsh run --target android` 默认第一台，多台时用 `ANDROID_SERIAL` 或 `--device` |

nsh 的安装与固定：

```sh
NSH_VERSION=v0.11.1 curl -fsSL https://nsh.dev/install.sh | sh
```

## 4. M0A 实测记录（nsh 0.11.1 的事实）

写代码时以安装版本的源码 / 文档为准，以下几点是 0.11.1 的真实 API，与早期版本的印象不同，记录在此避免重复踩坑：

- **主题**：`nsh.json` 的 `"theme"` 接受 shadcn 的 `cssVars` 文件（`{ "cssVars": { "theme": {...}, "light": {...}, "dark": {...} } }`）。自定义 token（如 `track`、`faint`、`art-a`）通过 `theme().color("faint")` 取，返回 `Option<AdaptiveColor>`；代码里统一在 `theme.rs` 里兜底。
- **颜色类型**：`.bg()` / `.text_color()` 收的是 `IntoReactive<AdaptiveColor>`，**不是** `Color`；`nsh_core::Color` 没有 `From<AdaptiveColor>`。
- **样式方法**：Tailwind 命名的类型化 setter（`.px_4()`、`.rounded(px(3.0))`、`.gap_2p5()`…），`.font_weight()` 是**静态**参数（`FontWeight`），要按状态换字重需用 `.style_when(cond, |s| s.font_weight(..))`。
- **虚拟化列表**：`list(count, |at| row)`，`at.index()` 在绑定里读，单元格会被复用——所有随行变化的内容必须是绑定（闭包），不能是构建时读一次的值。
- **SVG 图标**：`svg(ImageSrc::svg_markup(...))`，`currentColor` 跟随元素的文字颜色；标记来自 `nsh_core::element::ImageSrc`（不在 prelude 里）。
- **响应式分支**：`when(cond, || ...)` 返回 `If`，条件为假时内容被销毁，为真时重建。页面与分组切换用它（这也是切页会重置滚动位置的原因）。
- **信号与运行时**：`signal()` 需要引擎线程上的响应式图；纯 `cargo test` 里用 `nsh_core::element::Runtime::default().enter()` 进入（`sleeve-ui` 的测试就是这么做的）。
- **列表信号的等值比较**：队列持有上万条曲目，用 `signal_with(.., SignalEquals::Never)`，避免每次写入都做一次 O(n) 比较。
- **外观**：`nsh.json` 的 `"appearance": "dark"` 让深色成为默认（设计基准是深色优先），浅色 token 仍在 `theme.json` 里，跟随系统时生效。

M0A 已知的取舍（不是 bug，记在这里）：

- 迷你播放器只有播放 / 暂停与下一首两个控件，与设计稿一致；上一首与随机 / 循环的入口在 M0B 的正在播放页。
- hero 的时间显示 `0:00 / 4:09`，进度轨道为空：M0A 没有播放时钟（M0B 接入播放服务后才有真实进度）。
- 切页会重置滚动位置（`when` 分支销毁内容）；如需保留，M2 用 `nav_stack` 或常驻页面 + 显隐。
- 页面右上角的设置按钮只是视觉占位：设置页在 M1。
- 应用未做自定义图标与启动图（M4 发布前处理）。

## 5. 验收与证据

- 单元测试：`cargo test --workspace`（`sleeve-core` 26 项覆盖队列 reducer 与 mock 曲库，`sleeve-ui` 5 项覆盖状态与时长格式）。
- Android：`nsh package --target android --run` 在构建机上执行；设备截图与命令输出记录在 `docs/evidence/`。
- 仓库卫生：`git status` 干净；`.nsh/`、`target/`、APK 不入库；无密钥、无 token、无私有路径。

## 6. 风险

| 风险 | 影响 | 应对 |
|---|---|---|
| nsh 版本漂移（CLI 与 crates 不匹配） | 构建失败或运行时行为不一致 | 两端固定 0.11.1；升级时同时改 `nsh.json` 相关配置、`Cargo.toml` 版本与本文 |
| M0B 的 Media3 / MediaSession 桥接 | nsh 的 Rust UI 与 Android 播放服务的边界需要在真机验证 | M0B 第一件事就是最小桥接验证（nsh 0.11.1 已提供 `media_session`、`audio_player` 等 API，Android 侧仍需实测）；若桥接受阻，回退方案是把播放服务放进原生 Android 侧、由 nsh 模块函数调用，仍不引入 TSX |
| 真机息屏 / 锁屏状态 | 无法自动安装或启动 | 记录真实情况（`adb devices` 状态、`nsh run` 的提示），不声称已在设备上看到 |
| 设备上已有同名包 | 安装冲突 | `adb uninstall top.pingfury.sleeve` 后重装 |
| 中文排版与字体 | Android 系统字体与设计稿的 SF Pro / PingFang 不同 | 主题不写死字体，跟随系统；M3 再评估字重与行高微调 |
