# Sleeve · 封套

> 安静地播放自己的唱片。

Sleeve 是 [Sonust](https://github.com/pingfury108/sonust) 音乐服务的客户端。它把唱片封面当作主角：3 pt 圆角、发丝线、没有卡片的版面，深色为默认，浅色模式跟随系统。

Sonust 是服务端，本仓库只包含客户端。当前状态是 **M1：连真实 Sonust、浏览、搜索、点歌、真实出声**——
在真机上用本地 fixture 服务器实测过（见 [docs/evidence/README.md](docs/evidence/README.md)）。

## 技术路线

UI 用 **nsh 的全 Rust 方式**：组件、状态、主题都是 Rust，没有 TSX，生产 UI 不引入 JavaScript 运行时（不链接 QuickJS）。

- [nsh](https://nsh.dev)（Native Shell）把同一份 Rust 代码渲染成各平台的原生视图；Android 上是真实的 Android view 与 `StaticLayout` 文本。
- 仓库是 Cargo workspace，业务逻辑与 UI 分成两个 crate，见 [docs/PLAN.md](docs/PLAN.md)。

```
crates/
  sleeve-core/    纯 Rust：领域模型、曲库快照、播放队列 reducer。不依赖 nsh。
  sleeve-sonust/  纯 Rust：OpenSubsonic 协议（URL、认证、解析、错误类型）。
  sleeve-store/   纯 Rust：连接配置与凭据（app 私有目录，0600）。
  sleeve-fixture/ 测试与设备验证用的 Sonust 替身（真实 HTTP，生成 WAV/PNG）。
  sleeve-ui/      nsh 全 Rust UI：主题 token、图标、组件、页面、播放器与媒体会话。
theme.json       Sleeve 的明暗设计 token（nsh 读取的 shadcn 风格 cssVars）。
nsh.json         应用清单：id top.pingfury.sleeve、根组件 App、主题与外观。
docs/PLAN.md     完整路线 M0A–M4、架构边界、环境与验收标准。
```

## 当前状态（M1）

真机上已实测通过：配置服务器 →「测试连接」→「保存并连接」→ 拉曲库 → 开专辑 →「播放」，
音频由系统的 `android.media.MediaPlayer` 解码出声（`dumpsys audio` 里 `state:started`），
媒体会话为 `PLAYING` 并带 metadata。未验证的部分写在 `docs/evidence/README.md` 的「未验证」一节：
正在播放页的进度截图、后台/息屏继续播放、锁屏与通知上的控制。已经具备的：

- **设置页**：服务器地址、用户名、API Key（推荐）或账号密码（`t`/`s` 盐值 token）、
  「测试连接」与「保存并连接」。凭据写在 app 私有目录的 `connection.json`（0600），
  不进日志、不进仓库、不上主界面。
- **真实曲库**：`search3` 拉全库（歌曲 / 专辑 / 艺人）+ `getAlbumList2` 拉最近添加与最近播放；
  「听」页有继续播放 hero（真实进度）、最近播放架、最近添加行；「曲库」页是虚拟化的
  歌曲列表与两列专辑网格；「搜索」页输入关键字走 `search3`；专辑页有播放 / 随机播放与曲目表。
- **真实播放**：nsh 的 `audio_player` 流式播放（Android 上是 `android.media.MediaPlayer`），
  一个音轨一个播放器，进度来自解码器的真实事件（约 250ms 一次）。
- **正在播放页**：封面、标题、可点按定位的进度轨道、退出 / 上一首 / 播放暂停 / 下一首 /
  随机 / 循环（三态：关 → 全部 → 单曲）、队列页，迷你播放器带一条进度线。
- **队列规则**：仍由 `sleeve-core` 的 reducer 独占——上一首 / 下一首 / 随机 / 循环 /
  队列两端 / 不可播放跳过都在那里，并有单元测试；UI 只执行 reducer 的决定。
- **系统媒体控制**：通过 nsh 的 `media_session` 注册（Android 上是 `MediaSession` +
  `MediaStyle` 通知），播放 / 暂停 / 停止键会回到同一个队列。

还没做的（见 `docs/PLAN.md`）：歌词、收藏、下载与离线、歌单、后台播放的长期驻留
（nsh 0.11.1 没有前台播放服务，Media3 也不在其 Android 运行时里）。

### 两条网络通路（为什么 `http://` 不用系统栈）

Android 的明文策略会拦住 `HttpURLConnection` 上的 `http://`——nsh 的 `fetch` 和播放器的
`MediaHTTPService` 都走那条栈。所以：`http://` 的接口请求由 `sleeve-sonust` 自己的 HTTP/1.1
客户端在阻塞线程上发送（`sleeve-ui` 的 `api.rs`），`https://` 仍走 `nsh` 的 `fetch`
（系统的 TLS、代理、证书库）；播放器的流地址是明文时，靠 `nsh.json` 的
`android.usesCleartextTraffic`（nsh 0.11.1 没有按构建区分清单的开关，取舍见 `docs/PLAN.md`）。

### 连一个本地 Sonust（不用真实凭据）

仓库自带 `crates/sleeve-fixture`：一个说 OpenSubsonic 的本地替身，音频和封面都是生成的。

```sh
cargo build --release -p sleeve-fixture
SLEEVE_FIXTURE_LOG=1 ./target/release/sleeve-fixture --bind 127.0.0.1:4533 &
adb reverse tcp:4533 tcp:4533          # 手机通过数据线访问构建机的 4533
```

在 Sleeve 的设置页填 `http://127.0.0.1:4533`、用户名 `admin`、API Key `fixture-api-key`
（fixture 的默认值），点「测试连接」→「连接正常」，再点「保存并连接」。

`SLEEVE_FIXTURE_LOG=1` 让 fixture 每收到一个请求打印一行（`GET /rest/stream.view -> 200, 1323044 bytes`），
不带 query，所以不含凭据。真机上的完整复现步骤、实际日志和未验证项见
[docs/evidence/README.md](docs/evidence/README.md)。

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
cargo test --workspace
# sleeve-core 32、sleeve-fixture 20、sleeve-sonust 32 + 9（对 fixture 的真 HTTP）、
# sleeve-store 7、sleeve-ui 11 —— 共 111 项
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
