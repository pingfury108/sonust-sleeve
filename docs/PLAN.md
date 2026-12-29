# Sleeve 路线图与架构边界

本文固化 Sleeve 客户端的路线（M0A / M0B / M1 / M2 / M3 / M4）、架构边界、环境与验收标准。
改动路线时先改本文；里程碑的实际状态以「已验证 / 未验证」分开写，不含推测。

- 产品：**Sleeve**（中文副名「封套」），标语「安静地播放自己的唱片。」
- Sleeve 是 Sonust 音乐服务的客户端。Sonust 是服务端，不在本仓库、不作为本仓库的修改对象。
- 设计基准：Sonust 交互原型（唯一版本，只读参考，不在本仓库复制第二份设计稿）。
- 设计语言：唱片封套。深色默认、浅色模式；封面 3 pt 圆角、发丝线、无卡片；主界面绝不显示
  技术信息——原始文件直连、FLAC 码率、缓冲秒数、协议错误码、服务器地址都不出现在主界面上。

## 1. 里程碑

### M0A — 仓库 + nsh 全 Rust 竖切（已完成）

公开仓库、Cargo workspace、`sleeve-core`（领域模型 + 队列 reducer）、`sleeve-ui`
（nsh 全 Rust UI）、`theme.json` 的明暗 token、四个底部导航、用 mock 数据的「听」首页与
10,000 条曲目的虚拟化列表；在真机上装起来并截了图。

### M1 — Sonust 接入、曲库与真实播放（本轮）

已实现并**在真机上实测到出声**：

| 项 | 位置 | 状态 |
|---|---|---|
| OpenSubsonic 客户端（ping / getAlbumList2 / search3 / getAlbum / getSong / getCoverArt / stream） | `crates/sleeve-sonust` | 完成，`f=json`，API Key 优先、`t`/`s` 兼容，HTTP 200 + `status:"failed"` 也算错误，类型化 `SonustError`，`Target` 的 Debug 与错误信息都不带 URL / 凭据 |
| 连接配置与凭据 | `crates/sleeve-store` | 完成：`data_dir()/sleeve/connection.json`，0600。**不是** Android Keystore / EncryptedSharedPreferences |
| 设置页（地址 / 用户名 / API Key / 密码，测试连接、保存并连接） | `crates/sleeve-ui` | 完成，真机实测「连接正常」 |
| 曲库、专辑页、搜索、迷你播放器、正在播放页、队列页 | `crates/sleeve-ui` | 完成；曲库与专辑页真机实测，搜索与正在播放页只做了代码与单元测试 |
| 真实播放 | `player.rs` + nsh `audio_player` | 完成：Android 上是 `android.media.MediaPlayer`，进度来自解码器事件；真机 `dumpsys audio` → `state:started` |
| 队列规则唯一来源 | `sleeve-core` | 保持：上一首 / 下一首 / 随机 / 循环 / 两端 / 不可播放跳过都在 reducer 里 |
| 系统媒体会话 | `media.rs` + nsh `media_session` | 注册成功，真机 `dumpsys media_session` → `state=PLAYING` + metadata |
| 本地 fixture 服务器（真 HTTP、生成 WAV/PNG、认证怪癖） | `crates/sleeve-fixture` | 完成，真机经 `adb reverse` 访问 |

本轮**没有**验证的（不要当作已完成）：正在播放页的进度截图、后台 / 息屏继续播放、
锁屏与通知栏的播放控制、搜索页与封面在 UI 上的渲染。证据与原因见
[`docs/evidence/README.md`](evidence/README.md)。

### M0B — 真正的后台播放（阻塞，见 §6）

- 目标：Media3（ExoPlayer）播放服务 + `MediaSession`，后台播放、通知、锁屏 / 耳机控制，
  音频焦点与来电中断。
- 现状：nsh 0.11.1 的 Android 运行时是预编译的 Kotlin/Java + `libnsh.so`，**没有** Service
  组件、**没有** Media3，音频只有 `android.media.MediaPlayer`（`audio_player`），媒体会话
  只有 `MediaSession` + `MediaStyle` 通知（`media_session`）。所以「进程活着就能继续放」
  是目前唯一可能的后台形态，被杀就停。
- 结论：本条待在 nsh 侧解决（前台服务 / 原生模块）或在 nsh 之外写一个薄的 Android 宿主
  （`nsh.aar` 的 `NshView` + Media3）。后一条会把「nsh 全 Rust 工程」变成「Android 宿主 +
  nsh」的混合工程，需要产品决策后再动手，见 §6 风险表。

### M2 — 完整播放体验

- 歌词（逐行、翻译）、播放队列编辑、下载与离线、音质 / 输出设置（在设置页，不在主界面）。
- 通知与锁屏完善，播放中断恢复。
- 凭据从「私有目录 0600」升级到 Android Keystore（或 nsh 提供的等价安全存储）。

### M3 — 打磨

- 转场、手势（迷你播放器上滑打开正在播放）、大屏与折叠屏布局、无障碍。
- 启动时间与滚动性能的量化，参照 nsh 的性能文档。

### M4 — 发布

- 版本与更新通道、签名（release keystore 不入库）、`nsh package --target android` 产物分发。
- 崩溃上报（符号从 `.nsh/rust/android-release/symbols/` 收集），隐私说明、应用图标与启动图。

## 2. 架构边界

| 位置 | 职责 | 约束 |
|---|---|---|
| `crates/sleeve-core` | 领域模型（Track / Album / Artist）、播放队列 reducer、mock 曲库 | 纯 Rust，**不依赖 nsh**，不做 I/O，不做 UI |
| `crates/sleeve-sonust` | OpenSubsonic 协议：URL、认证、解析、类型化错误；自带一个 `std::net` 的 HTTP/1.1 客户端 | 纯 Rust，**不依赖 nsh**；错误与 Debug 输出不含 URL / 凭据 |
| `crates/sleeve-store` | 连接配置与凭据（app 私有目录，0600） | 纯 Rust，**不依赖 nsh** |
| `crates/sleeve-fixture` | 测试与真机验证用的 Sonust 替身（真 HTTP、生成 WAV/PNG、认证怪癖） | 只给测试与验证用；日志不带 query |
| `crates/sleeve-ui` | 主题 token 词汇、图标、组件、页面、应用状态、播放器与媒体会话 | 依赖 nsh；不写业务规则（队列规则在 core），不写裸色值 |
| `theme.json` + `nsh.json` | 设计 token 与应用清单 | token 值只在 `theme.json` 一处 |

已确立、后续不得破坏的边界：

1. **业务与 UI 分离**：`sleeve-core` / `sleeve-sonust` / `sleeve-store` 都不依赖 nsh，
   `cargo test` 可以完全脱离手机跑。
2. **主题 token 独立于业务**：组件与页面不写 `#RRGGBB`，只写 `theme.rs` 里的词（`hair`、`faint`、`s1`…）。
3. **队列规则唯一来源**：`sleeve-core` 的 reducer 决定放什么、下一首是谁；UI 只执行它的决定，
   播放器只报告「我放到哪了」。
4. **不做第二个设计版本**：原型只读，本仓库不复制、不生成 v2。
5. **主界面不显示技术信息**：没有协议错误码、服务器地址、码率、缓冲秒数。
6. **凭据不进日志、不进仓库**：fixture 的日志按行只打方法和 endpoint，不打 query。

## 3. 环境

| 项 | 值 |
|---|---|
| nsh CLI | **0.11.1**（本机与构建机固定同一版本，`nsh --version` → `nsh 0.11.1 (9b9260c)`） |
| nsh crates | `nsh-core 0.11.1`、`nsh-base 0.11.1` |
| Rust | 构建机 1.99.1（nsh 要求 ≥ 1.97），edition 2024 |
| Android | SDK `platforms;android-36` + build-tools 36 + platform-tools；`ANDROID_HOME` 指向 SDK |
| JDK | temurin-21（`ANDROID_HOME`/`JAVA_HOME` 在 `PATH` 里即可，`nsh package` 不经 Gradle） |
| 设备 | `adb devices` 可见；`nsh run` / `nsh package --run` 用第一台，或在 `ANDROID_SERIAL` 指定 |

```sh
NSH_VERSION=v0.11.1 curl -fsSL https://nsh.dev/install.sh | sh
export ANDROID_HOME="$HOME/Android/Sdk"
export JAVA_HOME="$HOME/.local/share/mise/installs/java/temurin-21"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"
nsh package --target android --abi arm64-v8a --run
```

## 4. nsh 0.11.1 的实测事实

以安装版本的源码与文档为准。以下每条都是这一版真实的行为，改动相关代码前先看：

- **任务的所有权（踩过的坑）**：`spawn` 把任务绑在「当前 owner」上——通常是发起它的那个
  页面组件——组件一卸载，任务就被取消。设置页里「保存并连接」会把路由切走，于是连接任务
  当场消失，UI 永远停在「正在连接」。跨屏的工作要用
  `Owner::detached().run(|| spawn(future))`（见 `sleeve-ui::state::app_task`），播放器的事件
  循环同理，否则离开专辑页音乐就停。
- **阻塞工作**：`nsh_core::prelude::blocking(f)` 把闭包丢到运行时的阻塞线程池并返回可 await
  的句柄；它不占引擎线程，适合 socket 请求（`http://` 走的就是它）。
- **`fetch` 在 Android 上是 Java 的 `HttpURLConnection`**：受应用的明文策略约束。targetSdk 36
  时 `http://` 会被拦下（`fetch` 只回一个 `Err`，没有任何提示）。因此 `http://` 服务器改用
  `sleeve-sonust` 自己的客户端（`std::net`，不受这条策略约束），`https://` 仍用 `fetch`
  （系统的 TLS、代理、证书库）。
- **图片加载不走平台栈**：Android 上 nsh 的图片加载器用 ureq + `RootCerts::PlatformVerifier`，
  明文封面图不受明文策略影响（只有 macOS 装了 NSURLSession 的 transport）。
- **播放器的 HTTP 也是 Java 栈**：`audio_player` → `android.media.MediaPlayer` →
  `MediaHTTPService` → `HttpURLConnection`；明文流被拦时 `logcat` 是
  `NuCachedSource2: source returned error -1`，`dumpsys audio` 里那个 `MediaPlayer` 停在
  `state:idle`。要放明文流必须 `nsh.json` 的 `android.usesCleartextTraffic`。
- **明文开关只有 `nsh.json` 的 `android.usesCleartextTraffic`**（默认 `false`）。`nsh package`
  给它 `android:usesCleartextTraffic="true"`；「只放行 127.0.0.1」的那张 network security
  config 只用于 TSX 的开发宿主（`nsh run` 的 dev host / `nsh test`），Rust 应用自己的 APK
  拿不到，也没有按 build type 区分清单的机制。
- **`nsh.json` 的其它 Android 键**：`android.permissions`、`android.queries`、
  `android.application`（往 `<application>` 里加 service / receiver 等元素，是元素不是属性）、
  `android.manifestPlaceholders`、`targetSdk`、`minSdk`、`allowBackup`、`launchScreen`。
- **`nsh run` 不监视 `nsh.json`**：改了它要重新起 `nsh run`，或者直接 `nsh package --run`。
- **媒体会话**：`set_media_metadata` / `set_media_playback_state` /
  `set_media_action_handler` 在 Android 上注册 `MediaSession` + `MediaStyle` 通知，
  `dumpsys media_session` 能看到 `nsh top.pingfury.sleeve/nsh`、`active=true`、
  `state=PLAYING(3)` 和 `metadata: … description=标题, 艺人, 专辑`。引擎没起来时
  （`try_os()` 为 `None`，例如纯 `cargo test`）这些函数是空操作。
- **没有前台服务、没有 Media3**：运行时的 dex 里只有 `android.media.MediaPlayer` 与
  `AudioManager` 的音频焦点（`AUDIOFOCUS_GAIN` / `LOSS` / `LOSS_TRANSIENT` 都在
  `Audio.java` 里处理），清单里没有 `<service>`，也没有 ExoPlayer。见 §6。
- **主题**：`nsh.json` 的 `theme` 是 shadcn 风格的 `cssVars` 文件；自定义 token 用
  `theme().color("faint")` 取（`Option<AdaptiveColor>`）；`.bg()` / `.text_color()` 收的是
  `IntoReactive<AdaptiveColor>`；`.font_weight()` 是静态参数，换字重要 `.style_when`。
- **列表**：`list(count, |at| row)`，行内容必须是绑定（单元格会被复用）；上万条的信号用
  `signal_with(.., SignalEquals::Never)`，否则每次写入都做 O(n) 比较。

## 5. 验收与证据

- 测试：`cargo test --workspace` —— `sleeve-core` 32、`sleeve-fixture` 20、
  `sleeve-sonust` 32 + 9（对 fixture 的真 HTTP 集成测试）、`sleeve-store` 7、`sleeve-ui` 11，
  共 111 项，全部通过；`cargo check --workspace --all-targets` 无警告；`cargo fmt --check` 干净。
- 构建：`nsh check` 通过；`nsh package --target android --abi arm64-v8a --run` 打包、安装并启动。
- 真机：`docs/evidence/README.md` 记录了这一轮的命令、fixture 日志、`dumpsys` 输出、
  截图，以及**没有验证**的项目。
- 仓库卫生：`git status` 干净；`.nsh/`、`target/`、APK 不入库；无密钥、token、私有路径。

## 6. 风险与待决

| 风险 / 待决 | 现状 | 应对 |
|---|---|---|
| 后台播放（M0B） | nsh 0.11.1 没有前台服务与 Media3；`media_session` 只给 `MediaSession` + 通知，进程被杀就停；退到后台能否持续播放**未验证** | 先实测「退到后台 / 息屏」时 `MediaPlayer` 是否继续（`dumpsys audio` + `media_session`）；要长期驻留只有两条路：等 nsh 提供前台服务 / 原生模块，或在 nsh 之外写薄 Android 宿主（`nsh.aar` 的 `NshView` + Media3）。后者打破「纯 nsh 工程」，需产品决策 |
| 明文 HTTP 的全局开关 | `nsh.json` 开了 `android.usesCleartextTraffic`：app 内所有 `http://` 都放行。原因是自建的 Sonust 常见形态就是局域网里的 `http://`，而 nsh 0.11.1 没有按构建区分清单的开关（§4） | 保留：`https://` 地址仍然走平台栈与系统信任库，明文只对用户在设置里亲手填的地址发生。若要去掉，删掉 `nsh.json` 里的这一个键即可，代价是明文流的 `stream` 请求会被系统拦下（连接与曲库仍可用，因为那条路是自己发的） |
| 凭据存储 | 现在是 `data_dir()/sleeve/connection.json`，0600，不在 Keystore 里 | M2 换成 Android Keystore（`EncryptedSharedPreferences` / nsh 的等价物）；当前至少不进日志、不进仓库、不上界面 |
| 「保存并连接」的任务所有权 | 已修（`app_task`），但这是一个容易再犯的坑 | 新增跨屏异步工作时一律走 `app_task`，不加裸 `spawn` |
| 正在播放页 / 锁屏控制的验证 | 未验证（见 `evidence/README.md`） | 下一轮第一件事：真机上手动（或修正坐标后）打开正在播放页截两张进度图，并从通知栏按暂停 / 下一首 |
| nsh 版本漂移 | CLI 与 crates 都固定在 0.11.1 | 升级时同时改 `Cargo.toml`、`nsh.json`、本文 §4 与 §3 |
| 中文字体与排版 | Android 系统字体与设计稿的 SF Pro / PingFang 不同 | 主题不写死字体，跟随系统；M3 再调字重与行高 |
| fixture 的 Range | 现在读请求头里的 `Range`（播放器会发它），也保留测试用的 `?__range=` | 设备上没验证过拖动进度（seek），下一轮补 |
