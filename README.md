# Sleeve · 封套

> 安静地播放自己的唱片。

Sleeve 是 [Sonust](https://github.com/pingfury108/sonust) 音乐服务的客户端。它把唱片封面当作主角：3 pt 圆角、发丝线、没有卡片的版面，深色为默认，浅色模式跟随系统。

Sonust 是服务端，本仓库只包含客户端。当前状态是 **M2-A：凭据进 Android Keystore、队列与进度跨进程恢复、
收藏 / 歌单 / 歌词 / 播放统计 / 队列编辑**，加上 M0B 已有的后台播放与 M1 的连接、浏览、搜索、点歌、出声。
真机上的实测结论与未验证项在 [docs/evidence/README.md](docs/evidence/README.md)。

- **凭据**：Sonust 的连接配置由 Android 宿主用 **AES-GCM** 加密后存放，密钥在 **Android Keystore** 里，应用自己
  也读不出来；界面通过 host channel（`vault.load` / `vault.save` / `vault.clear`）访问，从不见密钥。
  老版本留在应用私有目录的 `connection.json` 会被迁移进加密存储并删除；加密存储为空或损坏时回退到那个文件，
  两者都没有就是「还没连接」。没有宿主时（`nsh package` 路径、桌面、测试）仍然用 0600 的私有文件。
- **播放恢复**：宿主把当前队列（只有曲目元数据，**不含**带凭据的流地址）和位置存进同一份加密存储；
  进程被杀后再打开，界面回到同一队列、同一首、同一位置，**暂停**着等按下播放。
- **收藏 / 歌单 / 歌词 / 统计 / 队列**：`sleeve-sonust` 里 `star` / `unstar` / `getStarred2`、
  `getPlaylists` / `getPlaylist` / `createPlaylist` / `updatePlaylist` / `deletePlaylist`、
  `getLyricsBySongId`（结构化时间轴，`getLyrics` 作纯文本回退）、`scrobble`；
  队列的删除、清空、下一首播放、加入队列都在 `sleeve-core` 的 reducer 里，仍然只有一处。

## 技术路线

UI 用 **nsh 的全 Rust 方式**：组件、状态、主题都是 Rust，没有 TSX，生产 UI 不引入 JavaScript 运行时（不链接 QuickJS）。

- [nsh](https://nsh.dev)（Native Shell）把同一份 Rust 代码渲染成各平台的原生视图；Android 上是真实的 Android view 与 `StaticLayout` 文本。
- 后台播放由一个**薄的 Android 宿主**提供：`apps/android` 用 nsh 的 `NshView` 挂载 Rust 界面，自己只加 Media3 的 `ExoPlayer` 与一个 `MediaSessionService`（前台服务、通知、媒体键）。界面一行 Java 也没有，播放器一行 TSX 也没有。

```
crates/
  sleeve-core/    纯 Rust：领域模型、曲库快照、播放队列 reducer（含 restore / follow）。不依赖 nsh。
  sleeve-sonust/  纯 Rust：OpenSubsonic 协议（URL、认证、解析、错误类型）与自己的 HTTP/1.1 客户端。
  sleeve-store/   纯 Rust：连接配置与凭据（app 私有目录，0600）。
  sleeve-fixture/ 测试与设备验证用的 Sonust 替身（真实 HTTP，生成 WAV/PNG）。
  sleeve-ui/      nsh 全 Rust UI：主题 token、图标、组件、页面、应用状态；host.rs 是到 Android 宿主的桥。
apps/android/     Android 宿主：MainActivity（挂 NshView）、PlaybackService（Media3）、SleevePlayer、PlayerBridge。
scripts/          android-app.sh（构建宿主 APK）、nsh-runtime.sh（取 nsh 的 Android 运行时 jar）。
theme.json       Sleeve 的明暗设计 token（nsh 读取的 shadcn 风格 cssVars）。
nsh.json         应用清单：id top.pingfury.sleeve、根组件 App、主题、capabilities。
docs/PLAN.md     完整路线 M0A–M4、架构边界、环境与验收标准。
```

## 当前状态（M2-A）

M2-A（Keystore 凭据、跨进程恢复队列与进度、收藏、真实歌单、歌词层、scrobble、队列编辑）的
代码与构建已完成，真机验证做了大部分：凭据加密与迁移、重启仍连接、`am force-stop` 后队列与
位置恢复、歌词高亮与点击行 seek、scrobble、收藏与 `unstar`、曲库「歌单」列表与歌单页（打开 /
播放 / 把正在播放加入 / 移出曲目 / 新建歌单）、队列页的删除与清空、列表在改动后就地重画。
仍缺的：`am kill`、通知栏按钮直接点按、锁屏卡片、耳机拔出与音频焦点、scrobble 待发队列的
离线重发（只有单元测试）。

**M2-D：曲库读全，换服务器当场换库。** `search3` 一次最多给 500 条，超过就是好几页：
`crates/sleeve-sonust/src/paging.rs` 的 `Pager` 按 `songOffset`/`albumOffset`/`artistOffset`
翻页（空页或整页没有新东西就停 —— 不认 offset 的服务器因此不会死循环，另有一个页数上限），
阻塞客户端与 App 自己的客户端走同一条规则；fixture 也认 offset 了。真机上 150 专辑 × 8 首 =
1200 首一次读全（logcat `library: 1200 songs, 150 albums, 8 artists`，fixture 收到 3 页 + 1 张
空页的 `search3`）。

上一轮留下的「保存并连接后曲库还是旧的」查到了：nsh 0.11.1 的虚拟列表会复用 cell，而 cell 的
内容只建一次，只有**绑定**会跟着变。歌曲与专辑两页的行原来把曲名当普通字符串传进去，所以换库后
只有封面（走绑定）变、字不变。「歌曲」与「专辑」的每一行现在都是读「当前下标的那一条」的绑定，并按
track / album id 做 key。真机同一个进程（pid 17613）里 1200 首 → 6 首，没有重启。

换服务器的语义也分清楚了：连接有 generation 和 identity —— 换服务器立刻清空旧库并停掉队列
（那个队列是旧服务器的音乐），同一服务器换 key 不动队列，迟到的 ping / 库结果按 generation
丢弃；`测试连接` 只测试、不切库，页面上写明「已连接 · <地址> · <服务器>」。逐项证据在
`docs/evidence/m2d-run.txt` 与 `docs/evidence/m2d-*.png`。
真实服务上的复核（第二轮，`docs/evidence/m2e-run.txt`）：把设置从 fixture 改成
`https://st.pingfury.top` + 真实 API Key 后按 `保存并连接`，连接本身成功（`已连接 · st.pingfury.top ·
Sonust 0.1.0`，凭据写进 Keystore vault，不用 force-stop），但 **曲库这一次没有读下来**：听页显示
「无法连接服务器」，logcat 没有 `library:` 行，重试一次也一样。同一把 key 从构建机上直接
`curl search3` 是 200 / 119622 字节 / 3.76 秒，206 首歌、151 专辑、84 艺人 —— 服务器没问题，
**真实服务的 206 首在真机上仍未验证，原因尚未查明**。同一轮还确认了：`测试连接` 的结果行在真机上
是画出来的（`✓ 连接正常` / `✓ 连接正常 · 还未切换`，上一轮「不画」未能复现），并且它不切库、不重读库。


曲库「歌曲」按拼音读（`crates/sleeve-core/src/sort.rs`，`pinyin` 0.11）：服务器把 206 首歌按自己的
顺序给出来，拉丁字母全在前、中文从第 40 行才开始，读起来像是「中文歌没进来」；Sleeve 不改服务器
的数据，只把「歌曲」这一页按读法排（爱 ai → Always al… → 把 ba → 背 bei），专辑与歌单页保持
服务器的顺序，队列就是这个顺序。真机上真实曲库的首屏见 `docs/evidence/m2c-songs-pinyin-real.png`。

`新建歌单` 重新做了：曲库「歌单」页顶是一整行「＋ 新建歌单」，点开是一个独立页面（字段 + 全宽
「创建歌单」按钮 + 取消），空名字只在按钮下说一句「先给歌单起个名字」、不发请求。旧的「输入框
旁边那个 ＋ 药丸」点不动的问题因此不存在了；键盘回车仍可提交，作为第二条路。真机证据在
`docs/evidence/m2c-run.txt`。逐项通过 / 未验证见 [docs/evidence/README.md](docs/evidence/README.md)
（原始输出在 `docs/evidence/m2a-device-run.txt`、`docs/evidence/m2a2-hit-test-run.txt`、
`docs/evidence/m2a3-device-run.txt` 与 `docs/evidence/m2c-run.txt`）。

nsh 仍固定在 **0.11.1**：这一版在 Android 上会把「带 padding 的容器里的直接子按钮」的命中区偏开
一个 padding 的距离，但升级解决不了它（crates.io 上没有更新的版本，nightly 的 Android 运行时
在 padding 与命中区上一处都没改，而且 nightly 会把 crate 改指到 git 提交）——所以改在排版上：
**容器自己不带 padding 去装可点的子元素**，要内侧留白就用 margin。细节见
`docs/PLAN.md` §4 与 `docs/evidence/README.md` 的「命中偏移」一节。

### M2-B：默认 MP3 镜像与弱网缓存（两轮）

**第二轮：真实曲目现在真的在手机上放出来了。** 上一轮点真实曲目必然 SIGSEGV，根因已经查清：
不是 HTTPS、不是 Media3、不是缓存，而是**这台手机的 ROM 在应用进程里创建任何软件音频
`MediaCodec` 都会崩** —— 单独一个 8 KB、只写着 `MediaCodec.createByCodecName("c2.android.mp3.decoder")`
的测试 App 死在与 Sleeve 完全相同的地址（`0x7f34642eb0`，`/proc/pid/maps` 解析到
`libmedia` 跳到 `libunwindstack.so` 的一段只读数据页），`c2.android.flac.decoder` 与
`OMX.google.mp3.decoder` 一样，`MediaPlayer`（在 media server 进程里解码）却能把同一首 MP3 放完。
所以 Sleeve 改成**自己解码 MP3**：`crates/sleeve-ui/src/mp3.rs`（symphonia 0.6.1，纯 Rust，
经 JNI 给 Android 宿主）把缓存的 MP3 变成 PCM，`Mp3PcmDataSource.java` 以一个 WAV 流交给
ExoPlayer —— WAV 不需要任何 codec，正是 fixture 那条路径。不是 MP3 的流（fixture 的 WAV、
服务器回落的原始文件）原样透传。真机结果：真实曲目 `PLAYING(3)`、进度前进（0:31 / 3:45）、
退到后台仍在放，缓存里是真实 scope 的 key `sleeve:v1:e446d95cb16d9e6d:tr-33:mp3`、缓存字节
是 ID3 开头的 MP3、API Key 在索引/音频/logcat 里都数不到。证据见
`docs/evidence/m2b2-real-playback.txt`。


真实服务上量到的差别：同一首歌的原始文件可以是 23.9 MB 的 FLAC，而 `format=mp3` 的镜像只有
4.9 MB。所以**每个流地址现在默认带 `format=mp3`**（不带 `maxBitRate` —— 实测服务器忽略它，
仍返回同一个文件），播放器不假设 content-type。

Android 宿主把放过的音频**留在手机上**：Media3 `SimpleCache`（512 MiB、LRU）挡在所有流前面，
缓冲调大到 min 30 s / max 120 s，并且预取下一首的前 1 MiB（当前这首缓冲 ≥ 20 s 才动手）。
**缓存 key 不是 URL** —— 流 URL 的 query 里带着 API Key，而缓存的 key 会写进文件名和索引：
key 由「版本 + 库的哈希 + 曲目 id + 格式」组成（`sleeve:v1:<scope>:tr-33:mp3`），真机实测
缓存索引里有 `c94cafa6249b601a`（fixture）与 `e446d95cb16d9e6d`（真实服务）两套 scope，
同一首 `tr-1` 互不混淆；`grep -c` 在索引、缓存音频、logcat 里都数不到 API Key。
设置页多了一行「已缓存 x MB」和「清除缓存」（`cache.stats` / `cache.clear`），主界面仍然没有
任何技术信息。

**真机已验证**：fixture 上缓存真的写盘、key 无凭据、scrobble 仍出现；真实服务上「测试连接 →
连接正常」（Key 打码）、曲库与真实封面加载、缓存换到真实服务的 scope。
**第一轮未验证（第二轮已修，见上）**：在真机上**播放真实曲目会崩** —— 两次都在点歌后
`Fatal signal 11 (SIGSEGV) in tid … (ExoPlayer:Playb…)`，本轮没查出原因（同一份代码在
fixture 的明文 HTTP + WAV 上放了二十分钟没事，差别是 HTTPS 与 MP3 解码），所以真实曲目的
`PLAYING`、缓存里的 MP3（ID3）字节、缓存命中/离线重放都**没有**验证。细节见
[`docs/evidence/m2b-cache-run.txt`](docs/evidence/m2b-cache-run.txt) 与
`docs/evidence/m2b-*.png`。

**第三轮：服务器没有某首歌的 MP3 镜像时会回落成原始 FLAC，现在也能放。** 这台手机的应用内
`MediaCodec` 不可用（见上），所以 FLAC 同样由 Sleeve 自己解码：`crates/sleeve-ui/src/flac.rs`
（symphonia 的 FLAC reader+decoder）经 JNI 从宿主自己的缓存流里拉字节，`PcmDataSource.java`
（原 `Mp3PcmDataSource`）把它变成和 MP3 一样的 PCM/WAV 流；不是 MP3 / FLAC / WAV 的流会被
明确拒绝，不再透传给会崩进程的解码器。真机结果：fixture 用**真实 FLAC 文件**（真实服务下的
tr-158，20 713 692 字节）充当「没有镜像的专辑」，播放 `PLAYING(3)`、进度 6343 → 27391 ms、
`AudioTrack state:started`；真实服务上的 MP3 曲目仍正常（`PLAYING(3)`，进度推进，且连接是从
Keystore 直接读出来的，本轮没有重新输入凭据）；日志现在会说每个流是什么、是否整首已在手机上
（`wav, whole on the phone`），**停掉服务器后仍能播放**；设置页「清除缓存」后
`cache/audio` 从 60931 KB 降到 39 KB；`am kill top.pingfury.sleeve` 不杀带前台服务的进程，
播放继续并走到下一首。真实服务本身对 26 首探测都是 `206 audio/mpeg`，所以它的回落无法复现，
由 fixture 构造。仍未验证：无损流里的 seek、512 MiB 淘汰、真实服务的离线重放、锁屏/通知按钮/
耳机拔出/音频焦点。证据见 [`docs/evidence/m2b3-flac-cache-run.txt`](docs/evidence/m2b3-flac-cache-run.txt)
与 `docs/evidence/m2b3-*.png`。

### M0B

真机上实测通过（证据与原始输出在 [docs/evidence/README.md](docs/evidence/README.md)）：

- **后台播放**：点歌出声后按 Home，播放继续并越过曲末换曲；息屏 52 秒仍在播放并换曲。
  系统侧：`dumpsys media_session` → `state=PLAYING(3)` 带 `metadata`，`dumpsys audio` →
  `AudioTrack state:started`，`PlaybackService` → `isForeground=true`。
- **通知与媒体键**：下拉通知栏有媒体卡片（封面、曲名、艺人、上一首/暂停、进度条）；
  `cmd media_session dispatch pause/play` 与 `input keyevent 87/88`（下一首 / 上一首）
  真实改变系统状态与曲目；回到 App 时界面停在宿主所在的那一首。
- **连接、浏览、点歌、出声**：设置页配服务器 →「测试连接」→「保存并连接」→ 曲库 / 搜索 /
  专辑 → 点歌，流式播放（明文 `http://` 与 `https://` 都支持）。

还没做的（见 [docs/PLAN.md](docs/PLAN.md)）：歌词、收藏、下载与离线、歌单、启动图（应用图标已接入，见 `docs/evidence/m2c-icon-appinfo.png`）；
凭据仍在 app 私有目录（0600）而不是 Android Keystore。M0B 这一节里**没有**验证的项目
（锁屏 keyguard 截图、通知栏按钮点按、耳机拔出、来电打断、蓝牙媒体键、杀进程后重开恢复）
逐条写在 `docs/evidence/README.md` 里。

### 播放是怎么分工的

- **队列规则只有一处**：`sleeve-core` 的 reducer。它决定放什么、下一首是谁、随机与循环、
  队列两端怎么办、不可播放的行怎么跳过。
- **界面**（`crates/sleeve-ui`）把 reducer 的决定变成一个**计划**（播放顺序、cursor、
  repeat、是否播放，每首的流地址与封面地址），经 nsh 的 host channel 交给宿主
  （`player.sync`）；宿主回报它真正知道的：是否在出声、位置、时长、以及媒体键或曲末
  推进到哪一首（`player.state`）。进度的时钟是解码器的，不是界面画的。
- **宿主**（`apps/android`）只执行计划：把计划变成一个 Media3 播放列表，用
  `REPEAT_MODE_*` 表示 reducer 给的 repeat 模式；它能在没有 App 界面的情况下接着放，
  因为播放列表就在它手里。

### 两条构建路径

| 路径 | 命令 | 播放器 | 用途 |
|---|---|---|---|
| **Android 宿主（默认）** | `scripts/android-app.sh` | Media3 `ExoPlayer` + `MediaSessionService`（前台服务、通知、后台） | 真机与发布 |
| 纯 nsh 运行时 | `nsh package --target android --abi arm64-v8a --run` | nsh 的 `audio_player` + `media_session` | 快速迭代 UI（不必过 Gradle） |

两条路径共用同一份 Rust 代码与同一个应用 id。应用启动时问宿主在不在（`player.hello`）：
有宿主就用 Media3，没有就退回 nsh 自己的播放器 —— 所以 `nsh package` 出来的 APK 也能连通、
浏览、出声，只是没有后台服务。**注意两条路径的 APK 同名，会互相覆盖安装**（同一个 debug 签名，
数据保留）。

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
不带 query，所以不含凭据。真机上的完整复现步骤、实际输出和未验证项见
[docs/evidence/README.md](docs/evidence/README.md)。

## 环境

| 工具 | 版本 | 说明 |
|---|---|---|
| nsh CLI | **0.11.1** | 本地与构建机固定同一版本；`nsh --version` 应显示 `0.11.1` |
| Rust | 1.99.1（nsh 要求 ≥ 1.97） | Android 目标需要 `rustup target add aarch64-linux-android` |
| Android SDK | platforms;android-36 + build-tools + platform-tools | `ANDROID_HOME` 指向 SDK |
| JDK | 21 | 宿主 APK 用 Gradle 打，Java 17 字节码 |
| Gradle | 8.14.6 + AGP 8.13.2 | 只有 `apps/android` 需要 |
| Media3 | 1.8.0（`media3-exoplayer`、`media3-session`） | 由 Gradle 解析 |

安装 nsh（固定版本）：

```sh
NSH_VERSION=v0.11.1 curl -fsSL https://nsh.dev/install.sh | sh
nsh --version   # nsh 0.11.1
```

## 构建与测试

纯 Rust 的检查与测试，不需要 Android 环境：

```sh
cargo check --workspace --all-targets
cargo test --workspace
# sleeve-core 64、sleeve-fixture 22、sleeve-sonust 46 + 16（对 fixture 的真 HTTP）、
# sleeve-store 11、sleeve-ui 38 —— 共 197 项
nsh check                                  # 校验 nsh.json / capabilities 与 Rust crate
```

Android 宿主 APK（默认路径）：

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export JAVA_HOME="$HOME/.local/share/mise/installs/java/temurin-21"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"

scripts/android-app.sh                  # → apps/android/app/build/outputs/apk/debug/app-debug.apk
scripts/android-app.sh --install        # 顺便 adb install 并启动
```

脚本做两件事：先 `nsh package --target android --abi arm64-v8a` 把 `crates/sleeve-ui` 编成
`libnsh.so`（再从 APK 里取出来放在 `apps/android/app/src/main/jniLibs/`），然后用 Gradle 打宿主。
Gradle 不编 Rust，nsh 也不碰 Java。两个构建产物都不入库：`libnsh.so` 由脚本现做，nsh 的 Java
运行时（`NshView` 所在的 `classes.jar`，来自 nsh v0.11.1 的官方 `nsh-embed-android.zip`，
带 sha256 校验）由 `scripts/nsh-runtime.sh` 取到 `apps/android/app/libs/`。

纯 nsh 打包（开发用另一条路径）：

```sh
nsh run --target android                              # 构建 libnsh.so、安装并启动
nsh package --target android --abi arm64-v8a --run    # 出 .nsh/out/Sleeve.apk
```

首次交叉编译 nsh 的整套 crates 大约 13 分钟（arm64-v8a），之后增量重建 `libnsh.so` 不到 1 秒；
Gradle 那一步首次要下 Media3、AGP 等依赖，之后 20 秒左右。

设备验证（`docs/evidence/` 下有截图、日志与其中的 README）：

```sh
adb devices
adb exec-out screencap -p > screen.png
adb shell dumpsys media_session | grep -A 12 'androidx.media3.session.id.sleeve'
adb shell dumpsys audio | grep "u/pid:$(adb shell pidof top.pingfury.sleeve)"
```

## 许可证

MIT OR Apache-2.0，任选其一。许可证全文见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)。
