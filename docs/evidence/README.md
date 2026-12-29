# 设备证据

全部来自一台真实的 Android 机（`adb devices` → `adb-806b8678-9H0lQb._adb-tls-connect._tcp`，
1080×2400，MIUI / Android 16，targetSdk 36），由 `adb exec-out screencap -p`、
`uiautomator dump`、`dumpsys`、`logcat` 与本地 fixture 服务器的日志直接得到，没有修改过任何
一张截图或一行日志。

结论先说清楚：

- **M0B（后台播放、通知、媒体键）已验证**：见下面「M0B 实测」。
- **M1（连接、浏览、点歌、流式出声）已验证**：见「M1 实测」。
- 每一节末尾的「未验证」都是真的没测，不要当成已完成。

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
| `m0b-host-notification.png` | M0B：下拉通知栏里的媒体卡片（封面、曲名、艺人、上一首 / 暂停、进度条 `00:06 / 00:40`） |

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
