# Sleeve · 封套

> 安静地播放自己的唱片。

Sleeve 是 [Sonust](https://github.com/pingfury108/sonust) 音乐服务的客户端。它把唱片封面当作主角：3 pt 圆角、发丝线、没有卡片的版面，深色为默认，浅色模式跟随系统。

Sonust 是服务端，本仓库只包含客户端。当前状态是 **M0A：可运行的竖切**，用 mock 数据，不连真实服务、不需要凭据。

## 技术路线

UI 用 **nsh 的全 Rust 方式**：组件、状态、主题都是 Rust，没有 TSX，生产 UI 不引入 JavaScript 运行时（不链接 QuickJS）。

- [nsh](https://nsh.dev)（Native Shell）把同一份 Rust 代码渲染成各平台的原生视图；Android 上是真实的 Android view 与 `StaticLayout` 文本。
- 仓库是 Cargo workspace，业务逻辑与 UI 分成两个 crate，见 [docs/PLAN.md](docs/PLAN.md)。

```
crates/
  sleeve-core/   纯 Rust：领域模型 + 播放队列 reducer。不依赖 nsh，可单独 cargo test。
  sleeve-ui/     nsh 全 Rust UI：主题 token、图标、组件、页面。
theme.json       Sleeve 的明暗设计 token（nsh 读取的 shadcn 风格 cssVars）。
nsh.json         应用清单：id top.pingfury.sleeve、根组件 App、主题与外观。
docs/PLAN.md     完整路线 M0A–M4、架构边界、环境与验收标准。
```

## 当前状态（M0A）

已经可以运行的部分：

- **App 外壳**：四个底部导航（听 / 曲库 / 搜索 / 下载），选中态正确；迷你播放器在播放过之后出现。
- **听（首页）**：标题、正在播放 / 继续播放 hero（封面、标题、艺人 · 专辑、进度轨道、播放入口）、最近播放（横向封面架）、最近添加（专辑行）。
- **曲库**：搜索入口、专辑 / 艺人 / 歌单 / 歌曲四个分组；**歌曲**分组是 10,000 条 mock 曲目的虚拟化列表（nsh `List`，只渲染视口附近的单元格并回收），**专辑**分组是 834 张专辑的两列虚拟化网格，**艺人**是真实列表。点任意一行即选中并播放，选中行的标题转为琥珀色。
- **主题**：深色 `#0E0F11` 背景、`#F2F2F0` 文本、`#F0A63C` 琥珀，浅色模式 token 齐全。

不在 M0A 里：正在播放页、歌词、队列页、下载、设置；以及任何网络、凭据或真实音频。见 [docs/PLAN.md](docs/PLAN.md)。

## 环境

| 工具 | 版本 | 说明 |
|---|---|---|
| nsh CLI | **0.11.1** | 本地与构建机固定同一版本；`nsh --version` 应显示 `0.11.1` |
| Rust | 1.99.1（nsh 要求 ≥ 1.97） | Android 目标需要 `rustup target add aarch64-linux-android` |
| Android SDK | platforms;android-36 + build-tools + platform-tools | `ANDROID_HOME` 指向 SDK |
| JDK | 21 | 打包 APK 需要 `java` 在 PATH 上 |

安装 nsh（固定版本）：

```sh
NSH_VERSION=v0.11.1 curl -fsSL https://nsh.dev/install.sh | sh
nsh --version   # nsh 0.11.1
```

## 构建与测试

纯 Rust 的检查与测试，不需要 Android 环境：

```sh
cargo check --workspace
cargo test --workspace     # sleeve-core 26 项 + sleeve-ui 5 项
```

Android：

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
nsh run --target android                 # 构建 libnsh.so、安装并启动
nsh package --target android --run       # 出 .nsh/out/Sleeve.apk，安装并启动
nsh package --target android --abi arm64-v8a --run   # 只打设备需要的 ABI，省掉另一轮交叉编译
```

首次交叉编译 nsh 的整套 crates 大约 13 分钟（arm64-v8a），之后增量重建 `libnsh.so` 不到 1 秒。

`nsh.json` 的 `rust` 指向 `crates/sleeve-ui`，`root` 是 `App`；`nsh` 自己生成目标平台的 runner，本仓库不需要 desktop 平台依赖，也不提交任何构建产物（`.gitignore` 已含 `.nsh/`、`target/`）。

设备验证（`docs/evidence/` 下有 M0A 的截图证据，见其中的 README）：

```sh
adb devices
adb exec-out screencap -p > screen.png
```

## 许可证

MIT OR Apache-2.0，任选其一。许可证全文见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)。
