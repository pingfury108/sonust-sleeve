# 设备证据

全部来自一台真实的 Android 机（`adb devices` → `adb-806b8678-9H0lQb._adb-tls-connect._tcp`，
1080×2400，MIUI / Android 16，targetSdk 36），由 `adb exec-out screencap -p`、
`uiautomator dump`、`dumpsys`、`logcat` 与本地 fixture 服务器的日志直接得到，没有修改过任何
一张截图或一行日志。

结论先说清楚：

- **M0B（后台播放、通知、媒体键）已验证**：见下面「M0B 实测」。
- **M1（连接、浏览、点歌、流式出声）已验证**：见「M1 实测」。
- **M2-A 部分验证**：凭据库与迁移、`force-stop` 后恢复、歌词与点击 seek、scrobble、收藏、
  歌单列表与歌单页、「播放」药丸的命中（第二轮修好并复测）—— 见「M2-A」两节。
- 每一节末尾的「未验证」都是真的没测，不要当成已完成。M2-A 的第二轮在 PCW 失联时中断，
  没做成的项在那一节末尾逐条列着。

## 文件

| 文件 | 内容 |
|---|---|
| `m0a-listen.png` | M0A 的「听」首页（mock 数据）：hero、最近播放、最近添加、四个底部导航 |
| `m0a-library.png` / `m0a-library-scrolled.png` | M0A 的曲库页：10,000 条 mock 曲目的虚拟化列表（滚动前后） |
| `m1-welcome.png` | 没有配置服务器时的首屏（「还没有连接 Sonust」/「连接 Sonust」） |
| `m1-settings.png` | 设置页：服务器地址、用户名、API Key、密码、「测试连接」「保存并连接」 |
| `e2e-connected.png` | M1：设置页填 `http://127.0.0.1:4533` + `admin` + fixture 的 API Key，点「测试连接」得到「连接正常」 |
| `e2e-listen-playing.png` | M1：专辑页（Hollow Chapel，8 首，每首 0:30）在 `nsh package` 路径上播放中 |
| `m0b-device-run.txt` | M0B：整轮真机命令与每次快照的原始输出（`dumpsys`、播放器状态、fixture 日志） |
| `m0b-device-evidence.txt` | M0B：一轮完整的 `adb devices` / `media_session` / `audio` / 通知记录 / `logcat` / fixture 日志摘录 |
| `m0b-host-listen.png` | M0B 宿主 APK：应用启动后连上 fixture 的「听」页（真实的最近添加、封面） |
| `m0b-host-album-playing.png` | M0B：专辑页播放中，当前曲目（andata IX）以琥珀色标出 |
| `m0b-host-after-background.png` | M0B：后台用媒体键换过曲目后回到 App，专辑页停在宿主所在的 `Sunson IX` |
| `m2a-device-run.txt` | M2-A 真机：旧明文 `connection.json`、vault 密文、`grep` 计数、`force-stop` 前后、歌词 seek 的 position |
| `m2a2-hit-test-run.txt` | M2-A 第二轮真机：歌单页打开与「播放」、专辑页「播放」药丸的正中与上边缘点按、退出应用后后台播放继续；末尾列出 PCW 失联后没做成的项 |
| `m2c-icon-appinfo.png` | 真机系统应用信息页：Sleeve 自适应 launcher 图标已从 APK 资源正常加载（纸白底 + 黑胶唱片、两圈沟槽、琥珀标签） |
| `m0b-host-notification.png` | M0B：下拉通知栏里的媒体卡片（封面、曲名、艺人、上一首 / 暂停、进度条 `00:06 / 00:40`） |

| `m2a-settings-from-vault.png` | M2-A：重启后设置页从 Keystore vault 读回的连接（API Key 打码）与「已连接 · Sonust 0.1.0」 |
| `m2a-settings-tested.png` | M2-A：「测试连接」→「连接正常」 |
| `m2a-after-save-connected.png` | M2-A：「保存并连接」后回到「听」页并已连接 |
| `m2a-album-playing.png` | M2-A：专辑页播放中，当前曲目琥珀色 |
| `m2a-now-playing-lyrics.png` | M2-A：正在播放页的歌词层（时间轴第 2 行高亮）与星标 |
| `m2a-restored-listen.png` | M2-A：`am force-stop` 后重开，「继续播放 disintegration XI 0:04 / 0:30」 |
| `m2a-library.png` | M2-A：曲库页与底部恢复出来的迷你播放器 |
| `m2a-playlists.png` | M2-A：曲库「歌单」组的两个真实歌单与「新建歌单」入口 |
| `m2a-vault-connected.png` | M2-A：迁移并重新连接后的「听」页 |
| `m2a-playlist-detail.png` | M2-A 第二轮：从曲库「歌单」点开的歌单页（夜里的歌，3 首；播放 / 把正在播放加入 / 删除这个歌单，行尾 ☆ + ×） |
| `m2a-album-play-pill.png` | M2-A 第二轮：专辑页（Hollow Chapel）与 y 1055–1130 的「播放」药丸 —— 命中断言用的那一张 |
| `m2b-cache-run.txt` | M2-B：服务器端的 FLAC vs MP3 镜像实测、fixture 缓存写盘与 key、真实服务的连接 / 曲库 / scope、以及真实曲目播放的 SIGSEGV |
| `m2b-cache-settings.png` | M2-B：设置页的「已缓存 4.4 MB」与「清除缓存」（主界面没有这些） |
| `m2b-real-settings-tested.png` | M2-B：真实服务 `https://st.pingfury.top` + `admin` + 打码的 API Key，测试连接「✓ 连接正常」 |
| `m2b-real-library.png` | M2-B：从真实服务加载的曲库（Always Online 林俊杰 3:45、Linkin Park 等，封面也是真的） |
| `m2c-run.txt` | M2-C 真机：adb reverse 不通、fixture 绑局域网、`新建歌单` 整条链路（空名字 / 建成功）、真实服务「歌曲」按拼音排的原始输出 |
| `m2c-playlists-entry.png` | M2-C：曲库「歌单」页顶的整行「＋ 新建歌单」与两个种子歌单 |
| `m2c-new-playlist-page.png` | M2-C：`新建歌单` 页（歌单名称 + 全宽「创建歌单」+ 取消） |
| `m2c-new-playlist-unnamed.png` | M2-C：空名字按「创建歌单」→「先给歌单起个名字」，fixture 没有收到请求 |
| `m2c-playlist-created.png` | M2-C：`createPlaylist` 之后歌单列表立刻出现 `m2test4 · 1 首` |
| `m2c-songs-pinyin-real.png` | M2-C：真实服务的曲库「歌曲」首屏（爱不会绝迹 / 爱要坦荡荡 / 爱，很简单 / Always Online / 把回忆拼好给你 / 背对背拥抱） |
| `m2b2-real-playback.txt` | M2-B 第二轮：崩溃根因（同一地址、`/proc/pid/maps` 解析、8 KB 测试 App 复现、`MediaPlayer` 对照）、应用内 MP3 解码的实现与真机播放 / 缓存 / 回归输出 |
| `m2b2-real-playing.png` | M2-B 第二轮：真实曲目在真机上正在播放（「正在播放 / Always Online / 林俊杰 · JJ陆 / 0:31 / 3:45」） |
| `m2b2-after-restart.png` | M2-B 第二轮：`am force-stop` 后重开，从 Keystore 里连回真实服务并恢复队列 |

## M0B 实测：Android 宿主 + Media3 的后台播放

构建与安装（构建机上）：

```sh
export ANDROID_HOME=$HOME/Android/Sdk
export JAVA_HOME=$HOME/.local/share/mise/installs/java/temurin-21
export PATH=$HOME/.local/bin:$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH

scripts/android-app.sh            # nsh package 出 libnsh.so → Gradle 出宿主 APK
adb install -r apps/android/app/build/outputs/apk/debug/app-debug.apk
adb shell pm grant top.pingfury.sleeve android.permission.POST_NOTIFICATIONS
```

服务器仍是仓库自带的 fixture（明文 HTTP，`adb reverse`）：

```sh
SLEEVE_FIXTURE_LOG=1 ./target/release/sleeve-fixture --bind 127.0.0.1:4533 --audio-secs 40
adb reverse tcp:4533 tcp:4533
```

在真机上：应用带着 M1 那轮保存的连接配置启动，直接连上 fixture 并拉完曲库 →
点「最近添加」里的 `Hollow Chapel` 进专辑页 → 点「播放」。之后用 `adb` 驱动，逐条结果如下
（每条的原始输出在 `m0b-device-run.txt`，`ui.py`/`snap.sh` 是当时用的临时脚本，未入库）：

| 动作 | 系统侧的实测结果 |
|---|---|
| 点「播放」 | `dumpsys audio` → `AudioPlaybackConfiguration … type:android.media.AudioTrack u/pid:10304/2752 state:started attr: usage=USAGE_MEDIA content=CONTENT_TYPE_MUSIC`；`dumpsys media_session` → `state=PlaybackState {state=PLAYING(3), …}`、`metadata: size=10, description=andata IX, Björk, Hollow Chapel`；`dumpsys activity services` → `PlaybackService` `isForeground=true`；fixture 收到 `GET /rest/stream.view -> 200, 1764044 bytes` 与 `getCoverArt` |
| 按 Home（`input keyevent 3`） | `ResumedActivity` 变成 `com.miui.home/.launcher.Launcher`；+2 秒 `PLAYING(3)`、`AudioTrack state:started`；**+52 秒仍然 `PLAYING(3)`，`active item id` 从 1 走到 3**、metadata 变成 `Near Light IX`，fixture 多了一条 stream —— 后台自己越过曲末换了两首 |
| 息屏（`input keyevent 26`，`mWakefulness=Asleep`） | +2 秒 `PLAYING(3)` position 22902；**+52 秒 `PLAYING(3)` position 33101，item 3 → 4，metadata `Svefn-g-englar IX`**，`AudioTrack state:started`，`PlaybackService` 仍 `isForeground=true` |
| `cmd media_session dispatch pause` / `play` | `state=PAUSED(2)` + `AudioTrack state:paused` → 再 `PLAYING(3)` + `state:started` |
| `input keyevent 87`（下一首）/ `88`（上一首） | `active item id` 5 → 6、metadata 变成 `Sunson IX`；`dumpsys audio` 里解码器也换了（`piid:471` → `479` → `487`） |
| 回到 App（`am start … .MainActivity`） | 专辑页把 `Sunson IX` 标为当前行（`m0b-host-after-background.png`）——界面的 reducer 跟到了宿主所在的曲目 |
| 专辑放完（repeat off） | `state=STOPPED(1)`、`AudioTrack state:stopped`、`active item id=7`（最后一首）——reducer 的「队列末尾停下」规则 |

通知：`dumpsys notification` 里有
`NotificationRecord(pkg=top.pingfury.sleeve id=1001 … category=transport groupKey=media3_group_key actions=2 vis=PUBLIC)`，
下拉通知栏的截图见 `m0b-host-notification.png`（封面、`The Rip IX`、`Björk`、上一首 / 暂停、
进度条）。`actions=2` 是因为那一首正好是专辑的最后一首：repeat 关闭时 Media3 不给「下一首」，
上一首 + 暂停/播放仍然在。

### 这一节**没有**验证的

- **锁屏上的控制卡片**：截的是下拉通知栏的媒体卡片；没有锁屏（keyguard）状态的截图
  （该机没有设置锁屏密码，`nsh` 会自动划开，自动化没拿到 keyguard 画面）。
- **从通知栏按钮直接点按**：验证用的是系统媒体键派发（`cmd media_session dispatch` 与
  `input keyevent 87/88`），没有逐个点通知卡片上的按钮（两者走同一个 `MediaSession` 回调）。
- **耳机拔出暂停、来电 / 导航打断**：`ExoPlayer` 设了 `handleAudioFocus` 与
  `setHandleAudioBecomingNoisy`，代码在，真机没测。
- **蓝牙耳机媒体键**：同上。
- **进程被杀后重开 App 的队列恢复**：`Queue::restore` + `player.hello` 有单元测试，
  没有在真机上走 `am kill` 之后重开。
- **`nsh package` 路径在 M0B 代码之后的回归**：那一轮之后没有再用纯 nsh APK 重跑真机。

## M1 实测：连 fixture、曲库、点歌、真实出声

构建机：Linux x86_64，nsh 0.11.1，rustc 1.99.1。这一轮用的是纯 nsh 打包路径：

```sh
cargo build --release -p sleeve-fixture
SLEEVE_FIXTURE_LOG=1 ./target/release/sleeve-fixture --bind 127.0.0.1:4533
adb reverse tcp:4533 tcp:4533
nsh package --target android --abi arm64-v8a --run
```

真机上的流程：首屏「连接 Sonust」→ 设置页填地址 / 用户名 / API Key →「测试连接」→
「保存并连接」→ 进入曲库 → 点开一张专辑 →「播放」。

### fixture 的请求日志（`/tmp/fixture.log`）

```
GET /rest/ping.view -> 200, 116 bytes            # 测试连接
GET /rest/ping.view -> 200, 116 bytes            # 保存后连接
GET /rest/search3.view -> 200, 64328 bytes       # 曲库（search3 拉全库）
GET /rest/getAlbumList2.view -> 200, 2882 bytes  # 最近添加
GET /rest/getAlbumList2.view -> 200, 142 bytes   # 最近播放（这个库里是空的）
GET /rest/getAlbum.view -> 200, 2788 bytes       # 打开专辑
GET /rest/getCoverArt.view -> 200, 410018 bytes  # 封面（PNG）
GET /rest/stream.view -> 200, 1323044 bytes      # 播放（1.3 MB WAV）
```

日志一行一个请求，**不含 query**（凭据在 query 里），所以这台机器的日志可以直接贴出来。

### 系统侧的播放证据（nsh 的 `audio_player`）

```
$ adb shell dumpsys media_session | grep -E "state=PlaybackState|metadata: size"
      state=PlaybackState {state=PLAYING(3), position=-1, buffered position=0, speed=1.0, …}
      metadata: size=3, description=andata IX, Björk, Hollow Chapel

$ adb shell dumpsys audio | grep "MediaPlayer.*10304"
  AudioPlaybackConfiguration piid:439 deviceId:3 type:android.media.MediaPlayer
    u/pid:10304/466 state:started attr:AudioAttributes: usage=…
```

- `state=started` 是系统音频服务里那个 `android.media.MediaPlayer` 的状态：**解码器确实在出声**，
  不是 UI 自己画的进度。
- `media_session` 的 `PLAYING(3)` 与 metadata 是 nsh 的 `media_session` 模块注册的
  `MediaSession`（`nsh top.pingfury.sleeve/nsh`，`active=true`）。

### 明文 HTTP 的两次失败与结论

1. 第一版：`nsh` 的 `fetch` 走 Android 的 `HttpURLConnection`，`http://127.0.0.1:4533` 被
   targetSdk 36 的明文策略拦下——UI 显示「无法连接服务器」，fixture 一条请求都没收到。
   应用自己的 `sleeve-sonust` HTTP/1.1 客户端（`std::net`）不受这条策略约束，于是
   `http://` 走自己的客户端、`https://` 仍走平台栈。
2. 第二版：连接、曲库、搜索全部通了，点「播放」后系统日志给出
   `MediaHTTPService … makeHTTPConnection` → `NuCachedSource2: source returned error -1`，
   `dumpsys audio` 里那个 `MediaPlayer` 停在 `state:idle`——播放器的 HTTP 也走 Java 栈。
   于是打开明文开关，之后 `stream` 请求出现、`MediaPlayer` 进入 `state:started`。

### M1 没有验证的（历史记录）

- 正在播放页的进度截图（自动化没稳定点进那个页面）。
- 后台 / 息屏继续播放、锁屏控制 —— **这两项在 M0B 补上了**（见上面）。
- 搜索页、迷你播放器的进度线、封面在 UI 上的实际渲染：请求发出去了，画面没有逐张核对。

## M2-A：凭据 / 播放恢复 / 收藏歌单 / 歌词 / 统计 / 队列

**代码、构建和一部分真机验证完成**：凭据库（Keystore 加密与旧文件迁移）、重启后仍连接、
`am force-stop` 后的队列与进度恢复、收藏、歌词层与点击行 seek、scrobble、曲库「歌单」组的真实
列表与「新建歌单」入口，都在 PCW + 那台真机上实测过并留了证据；第二轮又补上了歌单页的打开与
「播放」、专辑页「播放」药丸的命中复测。**没做的**在下面「M2-A 第二轮：做到哪、没做到哪」一节
逐条列出，不要当成已完成。原始输出见 [`m2a-device-run.txt`](m2a-device-run.txt)、
[`m2a2-hit-test-run.txt`](m2a2-hit-test-run.txt) 与 [`m2a3-device-run.txt`](m2a3-device-run.txt)。

### M2-A 真机实测通过的

| 项 | 真机上的结果 | 证据 |
|---|---|---|
| Keystore 凭据库 | `shared_prefs/sleeve_vault.xml` 里只有一行 base64（12 字节 IV + 87 字节密文）；`grep -c` 数 `fixture-api-key` 与 `127.0.0.1` 都是 **0** | `m2a-device-run.txt` §3 |
| 旧 `connection.json` 迁移 | 装 M2-A 前 `files/nsh/top.pingfury.sleeve/sleeve/connection.json` 是明文 JSON（107 字节）；新 APK 首次启动后该目录**空了**，连接从 vault 读出 | §1、§2、§4 |
| 重启后仍连接 | `am force-stop` → 重开，设置页显示 `http://127.0.0.1:4533` / `admin` / API Key 打码 / `已连接 · Sonust 0.1.0` | `m2a-settings-from-vault.png` |
| 设置页读回与写入 | 点「测试连接」→ `连接正常`；点「保存并连接」→ 回到「听」页且已连接 | `m2a-settings-tested.png`、`m2a-after-save-connected.png` |
| 播放与后台宿主 | 点专辑里的曲目 → `dumpsys media_session` = `PLAYING(3)`、`metadata: … andata IX, Björk, Hollow Chapel`；fixture 收到 `stream.view` 与 `getCoverArt.view` | §6 |
| 进程被杀后的队列与位置恢复 | 播放中（`disintegration XI`，position 6881 ms）`am force-stop`（进程数 0）→ 重开：界面回到同一队列同一首，`继续播放 disintegration XI 0:04 / 0:30`，停在**暂停**（恢复的快照里不发声） | `m2a-restored-listen.png`、`m2a-restored-listen` 前一行输出见 §9 |
| 歌词层 | 正在播放页底部四行时间轴，当前行（第 2 行）琥珀色高亮 | `m2a-now-playing-lyrics.png` |
| 点歌词行 seek | 点第 4 行 → `position=20000`（那一行从 20 s 开始）；点第 1 行 → `position=2000`（2 s） | §6 |
| scrobble | 播到半首后 fixture 打出 `scrobble: tr-162 at 1798543554 (submission=true)`，全轮每首只出现一次 | §6 |
| 收藏 | 正在播放页点星 → fixture 收到 `GET /rest/star.view -> 200` | §7 |
| 真实歌单列表 | 曲库 →「歌单」组：fixture 的两个种子歌单（`夜里的歌` 3 首、`跑起来` 4 首）+「新建歌单」输入框与 ＋ 按钮；fixture 的 `getPlaylists.view` 被调用 | `m2a-playlists.png` |
| 曲库恢复后的迷你播放器 | 重开后在曲库页底部迷你播放器显示恢复的 `disintegration XI` | `m2a-library.png` |

### 命中偏移：nsh 0.11.1 的 hit test（第二轮已修好，真机复测过）

第一轮实测到的：nsh 0.11.1 的 Android 命中测试对**带 padding 的容器里的直接子按钮**会把命中区
偏开，偏移量等于那份 padding 的物理像素。当时专辑页的「播放」药丸画在 y 983–1080、命中区在
1040–1130（偏 55 px = `pt_5` 的 20 逻辑 px × 2.75），正中点按没反应。

**结论（第二轮）**：把那份 padding 从容器移到它自己/子元素的 margin（`pt_5` → `mt_5`，
视觉位置完全不变）之后，偏移就没了 —— 真机复测见 [`m2a2-hit-test-run.txt`](m2a2-hit-test-run.txt)：

| 按钮 | 点在哪 | 结果 |
|---|---|---|
| 歌单页「播放」药丸 | 画面正中 (340, 1037) | `PLAYING(3)`，metadata `andata I`（该歌单第一首），fixture `stream.view` 200 |
| 专辑页「播放」药丸 | 画面正中 (398, 1092) | metadata 从 `andata II` 变成 `andata IX`（该专辑第一首） |
| 专辑页「播放」药丸 | 画面上边缘 +7 px (398, 1062) | 队列回到 `andata IX` `position=0` —— 没有残留偏移 |

`m2a-album-play-pill.png` 是那一次的专辑页（药丸 y 1055–1130），`m2a-playlist-detail.png` 是歌单页
（封面、3 首、播放 / 把正在播放加入 / 删除这个歌单，行尾 ☆ + ×）。

**为什么没有升 nsh**（查过再决定的，不是没查）：

- crates.io 上 `nsh-core` / `nsh-platform-android` 最新仍是 **0.11.1**（2026-12-26）；稳定版没有
  更新的。
- GitHub 的 nightly 是 `2026-12-29 (152dd30)`，比 0.11.1 多 913 个提交。把它和 v0.11.1 逐文件比：
  `nsh-platform-android` 的 460 个文件里 89 个改过、137 个新增，**`Box.java` / `Mounter.java` /
  `TouchTracker.java` / `Node.java` 里没有任何一处是关于 padding 与命中区的**。唯一相关的
  `73735c3 android: Place touches and the mouse in transformed views (#8713)` 说的是**被缩放或旋转
  的视图**里触摸坐标要逆变换（我们这两个页面没有缩放/旋转）。
- 而且 nightly 的 CLI 会把应用 crate 里的 `nsh-core = "0.11.1"` 改指到它自己的 git 提交
  （`crates/nsh-cli/src/rust_app/crates.rs` 的 `Nsh::Nightly(rev)`），也就是升 CLI 会连 Rust 侧的
  nsh 一起换成 git 版本，`Cargo.toml`、`nsh.json`、`scripts/nsh-runtime.sh` 的 sha256、构建机与
  本机都要同时改 —— 为了一个没有证据表明被修的问题不值得。

于是：**nsh 仍固定在 0.11.1**，命中问题在排版层面解决，规则写进代码注释与
`docs/PLAN.md` §4：**容器自己不带 padding 去装可点的子元素**（要内侧留白就用容器自己的
margin，或子元素的 margin）。

第二轮据此把剩下 5 处同样的形状也改了（三个页头 `chevron` 返回按钮：专辑 / 歌单 / 设置；
设置页「测试连接」那一行与「保存并连接」药丸；曲库页头的齿轮 `page_head`）。**这 5 处改完
之后没有在真机上重新点过** —— PCW 在重建时失联了，见下一节。

### M2-A 第三轮：PCW 重启后重连真机，补完验收（设备 serial `192.168.31.245:41765`）

原始输出与命令见 [`m2a3-device-run.txt`](m2a3-device-run.txt)，截图是 `m2a3-*.png`。

**这一轮真机通过的**：

| 项 | 结果 | 证据 |
|---|---|---|
| 第二轮改的 5 处命中 | 曲库齿轮→设置、`测试连接`→`✓ 连接正常`、`保存并连接`→回到曲库并重连、专辑 / 歌单 / 设置三个返回 chevron | `m2a3-settings-tested.png`、`m2a3-device-run.txt` §2 |
| 列表行的收藏 / 加入队列 | 曲库「歌曲」行 ☆ → `star.view 200`、再点 → `unstar.view 200`、行内 ＋ → 队列多一首 | `m2a3-star-row.png`、§3 |
| 队列页 | 打开、当前行、`接下来 N 首`、行内 ↑ / ×、`清空` → 宿主 `size=191`、`state=NONE(0)` | §4 |
| 歌单 | 打开 → `getPlaylist`、`播放` → `PLAYING(3)`、`把正在播放加入` → `updatePlaylist` + `getPlaylist`、行内 × → `updatePlaylist`、`新建歌单` → `createPlaylist`（名字 + 当前曲进歌单） | `m2a3-playlist-add.png`、`m2a3-playlist-remove.png`、`m2a3-playlists.png` |
| 歌单页**就地刷新** | 加曲后 1 → 2 首、删曲后 2 → 1 首，不离开页面也重画 | 同上两张 |
| scrobble | 半首阈值后 fixture 打 `scrobble: tr-N at <秒> (submission=true)`，同一首一次 | §6 |
| 无歌词的安静提示 | 正在播放页 `这首歌没有歌词` | `m2a3-now-playing.png` |
| Keystore 回归 | vault 里只有两条 base64（connection / playback），`fixture-api-key` / `127.0.0.1` / `admin` 计数都是 0，`files/.../sleeve` 目录为空 | §1 |

**真机暴露、这一轮修掉的 bug**（都在 `8fbb465` 起的提交里）：

1. **`新建歌单` 做不出来**：nsh 的 `input().value(sig)` 是受控输入，文字只有经 `on_change`
   才进信号；原来没接，`create` 读到空名字直接 return。接上 `on_change` 后可建（§5）。
2. **队列页 / 歌单列表 / 歌单页不刷新**：这几处列表是建页时读一次快照，页面开着的时候改队列、
   加删曲都不重画（加完曲页面还写 `3 首`，要退出去再进）。改成 nsh 的 `each` 区域按条目 key，
   队列的按钮改成按曲目 id 问状态（不再用画行时那个位置号），计数文字改成绑定。
3. **清空队列后页面空白、迷你播放器留一条空条**：`mini_visible` 现在要求队列里有当前曲。

**这一轮仍然没验证的**（不要当已完成）：

- `新建歌单` 旁边的 **＋ 药丸点不动**：点它画的中心 (977,637) 以及周围 5×4 网格都不建歌单、也不让
  输入框聚焦，而同一个输入框按键盘回车能建（§5、§8）。已排除 padding 规则（那一行现在是 margin）
  和输入框吃掉触摸（IME 没弹出来）。**已知限制**：目前用输入框 + 键盘回车建歌单。
- 队列页在**改动后就地重画**没有在修完之后再看一次（歌单页看了）；队列容量与宿主 plan 看过了。
- 清空后的空态文字（改成了不带 `flex_1` 的普通段落）没在真机上再看一眼。
- `am kill`（服务活着）路径、通知栏按钮直接点按、锁屏卡片、耳机拔出 / 音频焦点丢失。
- scrobble 待发队列的离线重发（仍只有单元测试）。

### M2-A 第二轮：做到哪、没做到哪

**真机上新确认的**（APK 是 851cc02 那一版构建）：歌单页从曲库「歌单」点开
（`getPlaylist.view`，`m2a-playlist-detail.png`）、歌单页「播放」药丸播放歌单第一首、
专辑页「播放」药丸在正中与上边缘都能点、`input keyevent 4` 退出应用后后台播放继续
（`m2a2-hit-test-run.txt` §1–§3）。

**本地做完并测过的**：

- `sleeve-sonust/tests/against_fixture.rs` 补上了新端点的真 HTTP 集成测试（真 TCP、真 fixture）：
  `star` / `unstar` / `getStarred2`、`getPlaylists` / `getPlaylist` / `createPlaylist` /
  `updatePlaylist`（加曲 + 删曲 + 改名）/ `deletePlaylist`、`getLyricsBySongId`（时间轴 / 纯文本 /
  没有）与 `getLyrics` 回退、`scrobble`（`submission=true` 记账、`false` 不计、不存在的歌拒绝）。
  **9 → 13 项**，全部通过。
- 曲库「歌曲」、搜索结果、专辑页的每一行都加了星标与「加入队列」两个按钮
  （`widgets::track_row` 现在收 `actions`，歌单页复用同一个 `track_actions`）。

**仍然没有验证的（不要当作已完成）**：

- **歌单页内的其余操作**：播放歌单里的某一首、把正在播放加入、从歌单移出、新建歌单、删除歌单。
- **队列页**：删除一项、清空、下一首播放、加入队列，以及它们在宿主 `plan` 上的效果。
- **收藏的取消（`unstar`）、重启后仍是收藏、服务器拒绝时的回滚**，以及这一轮新加的
  行内星标 / 加入队列按钮。
- 这一轮改过 padding 的 5 处按钮（三个页头返回、测试连接、保存并连接、曲库齿轮）在真机上的命中。
- **`am kill` 与 `am force-stop` 的区别**：只做过 `am force-stop`（服务和进程一起没了）。
- **通知栏按钮直接点按、锁屏卡片、耳机拔出（Audio Becoming Noisy）、来电 / 音频焦点丢失**。
- **scrobble 待发队列**（fixture 不可达时入队、恢复后重发）：只有单元测试。
- **纯 nsh 路径**（`nsh package --run`）在 M2-A 代码后的表现。

原因是 **PCW 在第二轮中途失联**：TCP 能连上、ssh 不回 banner，Ping 通但有抖动；重建这一轮代码
的那次 `scripts/android-app.sh` 跑到 10 分钟超时之后就再也连不上了。所以第二轮的新代码没有
进过新的 APK，上面「本地做完」的这两条都还没在手机上出现过。

### M2-A：构建与单元测试（第二轮的数目）

### 已执行的验证（本机 `cargo` + 第一轮的构建机）

```sh
cargo fmt --all --check                    # 干净
cargo check --workspace --all-targets      # 无警告
cargo test --workspace                     # 158 项通过
#   sleeve-core 57、sleeve-fixture 20、sleeve-sonust 38 + 13（对 fixture 的真 HTTP）、
#   sleeve-store 11、sleeve-ui 19
nsh check                                  # ✓ Checked sleeve-ui
scripts/android-app.sh                     # 第一轮在 PCW 上出过 APK（37 MB）；第二轮这次没跑完
```

新增覆盖：

| 覆盖 | 在哪 |
|---|---|
| 凭据编码/解码、迁移决策（vault 优先明显、旧文件迁移、空或损坏的 vault 回退、vault 有记录则删明文文件） | `sleeve-store` 4 项 |
| 队列编辑：删除当前/其他行、不可播行、repeat 与 shuffle 下的不变量、清空、下一首播放、加入队列 | `sleeve-core` 11 项 |
| 歌词：时间轴高亮、纯文本不高亮、半时间轴视为纯文本、空表 | `sleeve-core` 4 项 |
| scrobble：阈值（一半时长、上限 4 分钟）、outbox 的去重/重试/放弃/存盘 | `sleeve-core` 6 项 |
| 新端点的解析：starred（两种拼写）、playlists/playlist、歌词（时间轴/纯文本/无）、只有 ok 的响应 | `sleeve-sonust` 6 项 |
| **新端点的真 HTTP**：star/unstar/getStarred2（顺序、整条曲目、不存在拒绝）、getPlaylists/getPlaylist、createPlaylist（带曲）、updatePlaylist（一次请求里删 + 加、改名）、deletePlaylist（之后 404）、getLyricsBySongId（时间轴 / 纯文本 / 没有）、getLyrics 回退、scrobble（`submission` 真假、不存在的歌拒绝） | `sleeve-sonust` 集成测试 4 项（9 → 13） |
| vault 的 host channel 协议形状 | `sleeve-ui` host |
| 恢复快照（`restored` 快照带回队列与位置、待 seek 的位置）与「清除连接」两步确认 | `sleeve-ui` state |

`scripts/android-app.sh` 第一轮在 PCW 上打出过 APK：`nsh package` 编出了含 M2-A Rust 代码的
`libnsh.so`，Gradle 用新的 `CredentialVault.java` / `VaultBridge.java` 与改动过的
`SleevePlayer.java` 编译出了宿主 APK。**第二轮的新改动（行内星标 / 加入队列、5 处 padding →
margin）还没有进过 APK**：那次构建在 PCW 失联时超时了。

### 复现真机验证的步骤

```sh
# 构建机
export ANDROID_HOME=$HOME/Android/Sdk
scripts/android-app.sh --install

# fixture（明文 HTTP）＋ 端口转发
SLEEVE_FIXTURE_LOG=1 ./target/release/sleeve-fixture --bind 127.0.0.1:4533
adb reverse tcp:4533 tcp:4533

# 1) 设置页填 http://127.0.0.1:4533 / admin / fixture-api-key → 保存并连接
# 2) 凭据落在加密存储：应看不到明文
adb shell run-as top.pingfury.sleeve ls -l files/sleeve      # 期望：没有 connection.json
adb shell run-as top.pingfury.sleeve cat shared_prefs/sleeve_vault.xml   # 期望：base64 密文
# 3) 播放一首 → 等过半 → fixture 日志出现 scrobble 行
# 4) 恢复：杀掉进程再打开，界面应回到同一队列同一首、停在暂停、位置为杀进程前
adb shell am force-stop top.pingfury.sleeve
adb shell am start -n top.pingfury.sleeve/top.pingfury.sleeve.MainActivity
# 5) 收藏 / 歌单 / 歌词 / 队列编辑：曲库→歌单→打开→播放；正在播放页看歌词层与星标
```

## M2-B：默认 MP3 镜像与磁盘缓存（第一轮，真机）

原始输出与命令见 [`m2b-cache-run.txt`](m2b-cache-run.txt)，截图是 `m2b-*.png`。

**真机通过的**：

| 项 | 结果 | 证据 |
|---|---|---|
| 默认 `format=mp3` | 服务器端实测：`tr-124` 原始 FLAC 23 892 484 字节，`format=mp3` 4 912 292 字节（ID3）；曲目 `tr-45` 30 秒 513 107 字节 | `m2b-cache-run.txt` §1 |
| 缓存真的写盘 | `cache/audio/*/*.exo`，索引里有 `sleeve:v1:c94cafa6249b601a:tr-1..tr-5:mp3`；一次播放把后面几首也读了进来（Media3 的读前 + 1 MiB 预取） | §2 |
| 缓存 key 无凭据 | `grep -c` 数 API Key：缓存索引 **0**、缓存音频 **0**、logcat **0**；fixture 与真实服务是两套 scope（`c94cafa6249b601a` / `e446d95cb16d9e6d`），同一首 `tr-1` 不混 | §2、§3 |
| 设置页缓存入口 | 「已缓存 4.4 MB」→ 播放后「已缓存 9.4 MB」+「清除缓存」药丸 | `m2b-cache-settings.png` |
| 真实服务连接 | `https://st.pingfury.top` + `admin` + 32 位 API Key（界面打码）→「✓ 连接正常」，保存后 force-stop 重开仍连上 | `m2b-real-settings-tested.png`、§3 |
| 真实曲库 | 曲库页加载真实曲目与真实封面（Always Online 林俊杰 3:45 等） | `m2b-real-library.png` |
| 回归 | Keystore vault 仍加密并跨 force-stop 保留；fixture 端到端（连接 / 曲库 / 播放 / 歌词 / scrobble）重跑通过 | §2、§5 |

**真机暴露、本轮没修好的问题**：在真实曲库上点一首歌，进程被 **SIGSEGV** 打死——
`Fatal signal 11 (SIGSEGV), code 2 (SEGV_ACCERR), fault addr 0x7f34642eb0 in tid … (ExoPlayer:Playb…)`，
两次复现（13:05:22 与 13:07:56），unwinder 自己也挂（`1 total frames`）。同一份 APK 在 fixture
（明文 HTTP + WAV）上连续放二十分钟没有任何问题，差别是真实流的 HTTPS 与 MP3 解码。原因还没
查到，下一轮第一件事是把它分开（先用 https + WAV，再用 http + MP3）。因此——

**仍然没有验证的**：

- 真实曲目在真机上的 `PLAYING` 与进度推进；
- 缓存里真的是 MP3（ID3/MPEG 帧头）而不是回落文件；
- 缓存命中与离线重放（fixture 的整首 1 323 044 字节已经缓存，但没有停掉 fixture 复放一次）；
- 缓存淘汰到上限的行为与「清除缓存」在真机上的效果（按钮点了但没复看）。

## M2-B 第二轮：真实曲目播放的根因与自带的 MP3 解码（真机）

原始输出见 [`m2b2-real-playback.txt`](m2b2-real-playback.txt)，截图 `m2b2-*.png`。

**根因**：第一轮的 `SIGSEGV` 不是 HTTPS、不是 Media3、不是缓存，而是这台手机（MIX 4，MIUI 14 /
Android 14）的 ROM：**在应用进程里创建任何软件音频 `MediaCodec` 都会崩**，每次崩在同一个地址
`0x7f34642eb0`（按 `/proc/pid/maps` 是 `libunwindstack.so` 的只读页，调用方在 `libmedia`）。
把一个 8 KB、只写着 `MediaCodec.createByCodecName("c2.android.mp3.decoder")` 的独立 App 装上去，
死法完全相同；`c2.android.flac.decoder`、`OMX.google.mp3.decoder`、主线程、普通线程都一样；
`MediaPlayer`（在 media server 进程里解码）能把同一首 MP3 完整放完。

**修法**：Sleeve 不再让 `MediaCodec` 碰音频。`crates/sleeve-ui/src/mp3.rs`（symphonia 0.6.1，
纯 Rust）在应用进程里把 MP3 解成 PCM，经 JNI 交给 `Mp3PcmDataSource.java`，后者把 PCM 当作
WAV 流交给 ExoPlayer（WAV 不需要任何 codec）。不是 MP3 的流原样透传。

**真机通过的**：

| 项 | 结果 | 证据 |
|---|---|---|
| 真实曲目播放 | `state=PLAYING(3)`，position 8938 → 31609 → 70676 ms 推进，metadata「Always Online / 林俊杰 / JJ陆」 | `m2b2-real-playback.txt` §4、`m2b2-real-playing.png` |
| 真的有声音 | 系统音频计量 `maxAmplitude 17039` → `32736`，`AudioTrack` sr 48000 ch 2 | §4 |
| 后台播放回归 | 退回桌面后仍 `PLAYING(3)` | §4 |
| 缓存与 key | 索引里 `sleeve:v1:e446d95cb16d9e6d:tr-33:mp3`（真实 scope），真实曲目缓存 3 522 560 字节；另一段 59 684 字节以 `49 44 33 03`（ID3v2.3）开头，证明是 MP3 镜像 | §5 |
| key 无凭据 | API Key 在缓存索引 / 缓存音频 / logcat 计数 **0 / 0 / 0** | §5 |
| Keystore 回归 | vault 两条密文、明文主机名计数 0、旧明文配置目录为空；`am force-stop` 重开后连回真实服务 | §6、`m2b2-after-restart.png` |

**仍然没有验证的**：真实曲目的缓存命中与离线重放（手机上已有真实 MP3，但没做一次强制复放）；
服务器回落到无损原始文件时的行为（现在会透传，在这台手机上就是崩）；缓存 512 MiB 淘汰与
「清除缓存」的效果；应用内解码的耗电；fixture 端到端这一轮没有重跑（非 MP3 的透传分支因此
没有真机验证，只走了 MP3 那条）。

## M2-B 第三轮：无损回落播放、缓存离线重放与清空（真机）

原始输出与命令见 [`m2b3-flac-cache-run.txt`](m2b3-flac-cache-run.txt)，截图 `m2b3-*.png`。

**这一轮做的**：服务器没有某首歌的 MP3 镜像时会回落成原始 FLAC，而这台手机在应用
进程里创建任何软件音频 `MediaCodec` 都会 SIGSEGV（见上一轮），所以 FLAC 也由 Sleeve
自己解码：`crates/sleeve-ui/src/flac.rs`（symphonia，纯 Rust）经 JNI 交给
`apps/android/…/PcmDataSource.java`（原 `Mp3PcmDataSource`，现在同时认 MP3、FLAC、WAV），
一样变成 PCM/WAV 流交给 ExoPlayer。非 MP3/FLAC/WAV 的流会被**明确拒绝**（抛
`IOException`），不再透传给会崩进程的解码器。

| 项 | 结果 | 证据 |
|---|---|---|
| 真实服务回归（MP3 路径） | 通过：设置页从加密库读出的真实连接「✓ 连接正常」「已连接 · Sonust 0.1.0」（本轮没有重新输入凭据）；播放真实曲目 `stream sleeve:v1:e446d95cb16d9e6d:tr-174:mp3: mp3, from the network`，`PLAYING(3)`，position 68530 → 75030 → 81830 ms | `m2b3-real-playing.png`、§2 |
| 真实服务会不会回落 FLAC | 不会：探测 26 首（search3 12 + getRandomSongs 14），`format=mp3` 全部 `206 audio/mpeg` + `ID3` 头。真实服务的回落无法复现 | §3 |
| **FLAC 回落播放** | 通过：fixture 用**真实 FLAC 文件**（从真实服务下的 tr-158，20 713 692 字节，`fLaC` 头）喂「没有镜像的第六张专辑」；播放 `andata VI`：`stream …:tr-41:mp3: flac, from the network`，fixture 回 `206 20713682 bytes`，`PLAYING(3)`，position 6343 → 27391 ms，`AudioTrack … state:started sampleRate=48000` | `m2b3-flac-playing.png`、§3 |
| 缓存整首 + 离线重放 | 通过：日志显示 `wav, whole on the phone`（整首在手机上）；**停掉 fixture**（`ss -ltn` 无监听）后再播，仍 `PLAYING(3)`、position 6309、buffered 30000，日志仍是 `whole on the phone` | `m2b3-offline-cached.png`、§4 |
| 清除缓存 | 通过：设置页「已缓存 59.3 MB」→ 点「清除缓存」→ `run-as … du -sk cache/audio` 从 **60931 KB 降到 39 KB** | `m2b3-cache-cleared.png`、§5 |
| `am kill`（服务存活） | 通过：退到桌面后 `am kill top.pingfury.sleeve`，进程仍在（pid 29110），播放继续并走到下一首（active item id=1），回到 App 是活着的播放器 | §6 |

**这一轮没有验证的**（不要当作已完成）：

- 无损流里的 **seek**（代码是从头解码再丢帧；只有 MP3 那侧有单测）。
- **512 MiB 淘汰**没有真的写满验证；应用内解码的耗电/CPU 没量。
- **真实服务的离线重放**没做（离线只验证了 fixture 的 30 s WAV 整首缓存）。
- 锁屏卡片、通知栏按钮直接点按、耳机拔出（Audio Becoming Noisy）、音频焦点丢失 ——
  这一轮没有做，仍未验证。
- scrobble 待发队列的离线重发 —— 仍只有单元测试。

## M2-C：歌曲按拼音读，`新建歌单` 重做成可点的（真机）

原始输出见 [`m2c-run.txt`](m2c-run.txt)，截图 `m2c-*.png`（APK 是 25889e8 那一版）。

| 项 | 结果 | 证据 |
|---|---|---|
| **「歌曲」拼音混排（真实服务）** | 通过：`曲库 → 歌曲` 首屏 爱不会绝迹 / 爱要坦荡荡 / 爱，很简单 / Always Online ×3 / 把回忆拼好给你 / 背对背拥抱 —— 读法顺序 ai → always → ba → bei，服务器自己的顺序是把 166 首中文全排在拉丁字母之后（第 40 行才开始） | `m2c-songs-pinyin-real.png`、`m2c-run.txt` §2 |
| **`新建歌单` 入口** | 通过：曲库「歌单」页顶一整行「＋ 新建歌单」，点它 logcat 有 `new playlist: the entry row was pressed` 并打开 `新建歌单` 页 | `m2c-playlists-entry.png`、`m2c-new-playlist-page.png` |
| **空名字不建脏数据** | 通过：不填名字按「创建歌单」→ 界面出现「先给歌单起个名字」，fixture 没有任何请求；logcat `name length 0` | `m2c-new-playlist-unnamed.png` |
| **按钮真的能点** | 通过：`adb shell input text m2test4` 后**按按钮**（不是键盘回车）→ `createPlaylist.view -> 200` + `getPlaylists.view -> 200`，列表立刻出现 `m2test4 · 1 首`（把正在播放的那首一起建进去） | `m2c-playlist-created.png`、§1 |
| 单元测试 | `sleeve-core::sort` 7 项（中英混排、码点与读法相反、数字与符号、重音、空格、空标题不丢、同键稳定） | `cargo test --workspace` 182 项 |

**这一轮的环境事实**：PCW 重启后 `adb reverse tcp:4533 tcp:4533` 被接受但数据不通（app 在
`127.0.0.1:4533` 上拿不到任何东西），fixture 改绑 `0.0.0.0:4533` 并用 PCW 的局域网地址
`192.168.31.235:4533`（§0）。

**仍未做 / 未验证**：旧的 ＋ 药丸为什么点不动没有查到根因（改版后它不存在了，同一份布局规则
下新的整行按钮与全宽按钮都能点）；在设置页换服务器后（`测试连接` 通过、`已连接` 显示）这一次
会话里曲库列表没有换掉，要 `am force-stop` 重开才读到新服务器的库（本轮只记录，未查未修）；
真实服务上没有创建歌单（避免改用户数据，创建流程只走 fixture）；`新建歌单` 页的返回箭头与
「取消」没有逐个点过（用的是按钮建成后的自动返回）。

## M2-D — 曲库读全，换服务器当场换库

原始输出在 `docs/evidence/m2d-run.txt`，截图 `m2d-after-switch-listen.png`（切到 1200 首的
fixture 后）、`m2d-settings-not-switched.png`（表单写 4534、已连接仍是 4533）、
`m2d-songs-after-switch.png`（切到 6 首的 fixture 后歌曲页正好 6 行）、
`m2d-settings-old-connection.png`（手机里存的连接一直是真实服务）、
`m2d-settings-test-pressed.png`。

| 项 | 真机结果 | 证据 |
|---|---|---|
| 分页读全库（1200 首） | **通过**：logcat `library: 1200 songs, 150 albums, 8 artists`；fixture 收到 3 张满页 + 1 张空页 | m2d-run §2 |
| 换服务器当场换库（不再要 force-stop） | **通过**：同一 pid 17613，`library: 1200 songs` → `library: 6 songs` | §3 |
| 歌曲列表不留旧行 | **通过**：切到 6 首的 fixture 后正好 6 行 | `m2d-songs-after-switch.png` |
| 已连接一行写明地址 | **通过**：`已连接 · 192.168.31.235:4533 · Sonust 0.1.0`，而表单是 4534 | `m2d-settings-not-switched.png` |
| 测试连接不切库 | **逻辑通过、界面未确认**：fixture 的 ping 计数 1 → 2（按钮确实生效），但「连接正常 · 还未切换」这一行在真机上没画出来 | §5 |
| 真实服务（206 首、真实切换） | **未验证**：这一轮 `/tmp/sleeve-real-api-key` 已不在，只用了两个 fixture | §5 |

未验证 / 遗留：真实服务两端都未重测；1000 行左右没有滚到底（证明来自日志与 4 次 `search3`）；
`测试连接` 的结果行在真机上不显示；一个不回答的 ping 会让 App 停在「正在连接 Sonust…」；
锁屏卡片、通知栏按钮、耳机拔出、音频焦点、scrobble 离线重发、512 MiB 淘汰仍与上一轮相同。


## M2-D 第二轮：真实服务复核（部分验证）

真机（PCW + `192.168.31.245:41765`）上的第二次复核，原始输出在 `m2e-run.txt`。

| 项 | 结果 | 证据 |
|---|---|---|
| vault 回归（`force-stop` 后重开） | **通过**：从 Keystore 读回连接，`library: 6 songs, 3 albums, 3 artists` | `m2e-run.txt` §1 |
| `测试连接` 结果行 | **通过**：`✓ 连接正常`，表单指向别的服务器时是 `✓ 连接正常 · 还未切换`（上一轮「不画」未复现，未改代码） | `m2e-test-connection-ok.png`、`m2e-test-not-switched.png` |
| `测试连接` 不切库 / 不重读库 | **通过**：fixture 多收到一次 `ping.view -> 200`，logcat 里 `library:` 仍只有一条 | `m2e-run.txt` §2 |
| 切到真实服务（不 force-stop） | **连接成功**：`已连接 · st.pingfury.top · Sonust 0.1.0`，API Key 打码，凭据进 vault | `m2e-real-connected.png` |
| 真实服务曲库 206 首 | **失败**：听页「无法连接服务器」，无 `library:` 行，重试一次同样 | `m2e-real-library-failed.png`、§3 |
| 服务器侧 | **正常**（构建机上同一把 key）：`search3` 200 / 119622 字节 / 3.76 s，206 首歌、151 专辑、84 艺人 | §3 |

未验证 / 未解决：真实服务的 206 首在设备上（根因未查明）；滚到 206 首列表末尾；这一轮没重跑播放 /
缓存 / FLAC。环境备注：`com.miui.home` 这一轮在同一个 MediaCodec 崩溃上循环重启（同一故障地址
`0x7f34642eb0`），会抢前台。

## M2-F：真实服务的曲库在真机上读下来了 —— 根因是链路慢，不是读取失败

原始输出在 `m2f-run.txt`，截图 `m2f-real-songs-pinyin.png`。真机 `192.168.31.245:41765`，
App 由 vault 里的 `https://st.pingfury.top` 连上（没有 force-stop，从启动就在同一进程里读）。

**根因（上一轮「曲库没读下来」）**：服务器没坏，响应也没被截断 —— App 在 logcat 里把每一步都打了：

    I/nsh: sleeve_ui::api: net: search3 200 in 63459 ms, 119622 bytes
    I/nsh: sleeve_ui::api: library: search3 page 1 (offsets 0/0/0) -> 206 songs, 151 albums, 84 artists
    I/nsh: sleeve_ui::api: net: search3 200 in 12215 ms, 167 bytes
    I/nsh: sleeve_ui::api: net: getAlbumList2 200 in 1017 ms, 2899 bytes / 1987 ms, 2015 bytes
    I/nsh: sleeve_ui::api: net: getPlaylists 200 in 1624 ms / getStarred2 200 in 1905 ms
    I/nsh: sleeve_ui::state: library: 206 songs, 151 albums, 84 artists

第一张 `search3` 用了 **63.459 秒**，后面几张 1–12 秒。nsh 的平台网络栈是 Java 的
`HttpURLConnection`，`readTimeout` 60 秒（`Net.class` 里 `setReadTimeout(60000)`）—— 一次大页
超过 60 秒就以「没有回答」失败，这正是上一轮看到的「ping 成功、曲库失败、没有 `library:` 行」。

链路本身确实慢且抖，手机自己用 curl 量同一把 key、同一个查询（`probe.out`，秒）：

    stage:        dns    connect  tls      ttfb     total    bytes   code
    ping 1:       0.244  0.534    13.611   14.248   14.249   116     200
    ping 3:       0.029  0.335    2.604    3.212    3.213    116     200
    search3 1:    0.005  0.295    8.158    9.748    47.451   119622  200
    search3 2:    0.005  0.205    1.580    3.567    5.357    119622  200

同一时刻构建机上同一查询是 2.96 秒 / 119622 字节。两端 ICMP 到服务器都是 ~210–250 ms（手机 0%
丢包、构建机 33%），说明是**长距离链路**：TLS 握手 1.5–13.6 秒、119 KB 下载 2–47 秒都可能。

**这一轮改的三件事**（`78b0f9a`）：

1. **把库拆成两段读**：先 `search3`（歌、专辑、艺人）就上屏，然后再读 `getAlbumList2 ×2`、
   `getPlaylists`、`getStarred2` 往同一份库里补 —— 这四样都是可选的，读不到就空着，不会把整个库
   判成失败。服务端送不出专辑时仍用 `newest` 兜底。
2. **读不到就问第二次**：`LIBRARY_TRIES = 2`、`PING_TRIES = 2`，且只有「能自己好」的失败才再问
   （`Unreachable`/`Http`，见 `worth_another_try`），凭据被拒或协议坏掉不重试。上一版第一次 63 秒
   撞上 60 秒读超时就是失败，同样的服务器下一次（12 秒）是好的。
3. **读的过程中说出来**：`reading_library` 状态，听页 hero 写「正在读取曲库…」、歌曲页空态写
   「正在读取曲库…」而不是「曲库里还没有歌曲」—— 前者是真的，后者在慢链路上是谎话。

| 这一轮真机结果 | 结果 | 证据 |
|---|---|---|
| 真实服务曲库 | **通过**：`library: 206 songs, 151 albums, 84 artists`，同一 pid、无 force-stop | `m2f-run.txt` §1 |
| 曲库 → 歌曲 首屏 | **通过**：爱不会绝迹 / 爱要坦荡荡 / 爱，很简单 / Always Online ×3 / 把回忆拼好给你 / 背对背拥抱 / Bleed It Out — 中文按拼音混排，真实封面在加载 | `m2f-real-songs-pinyin.png` |
| 分页 | **通过**：`search3` page 1 (206/151/84) → page 2 (0/0/0)，两次请求都在 logcat | `m2f-run.txt` §1 |
| 链路量化 | **通过**：手机 curl 逐阶段计时 + 构建机对照（见上表） | `m2f-run.txt` §2 |

**未验证 / 仍未做**：读完 206 首列表的末尾（只看了首屏）；上面这些真机结果来自**带诊断的构建**
（`7b873c5` + 本轮 `net:`/`library:` 日志），而重试、两段读与「正在读取曲库…」空态是之后那次
构建（`78b0f9a`）—— 那个 APK 已在 22:24 装到真机并启动，但它的 logcat 行被 MIUI 桌面崩溃循环
刷屏冲掉、没抓到，所以那三条改动**只有单测与代码证据，没有真机日志**；`am kill`、锁屏卡片、通知栏按钮直点、
耳机拔出 / 音频焦点、scrobble 离线重发、512 MiB 淘汰、ping 无超时（现在有两次尝试但仍无总超时）。
`docs/PLAN.md` 的 M2-D 段落已按上述真实结论改写。
