# 设备证据

全部来自一台真实的 Android 机（`adb devices` → `adb-806b8678-9H0lQb._adb-tls-connect._tcp`，
1080×2400 @ 440dpi，targetSdk 36），由 `adb exec-out screencap -p`、`uiautomator dump`、
`dumpsys`、`logcat` 与本地 fixture 服务器的日志直接得到，没有修改过任何一张截图或一行日志。

结论先说清楚：**连接、浏览、搜索、取专辑、流式播放是实测通过的**（见下面「本轮实测」）；
**正在播放页的进度截图、后台/息屏继续播放、锁屏控制没有验证**（见「未验证」）。

## 文件

| 文件 | 内容 |
|---|---|
| `m0a-listen.png` | M0A 的「听」首页（mock 数据）：hero、最近播放、最近添加、四个底部导航 |
| `m0a-library.png` / `m0a-library-scrolled.png` | M0A 的曲库页：10,000 条 mock 曲目的虚拟化列表（滚动前后） |
| `m1-welcome.png` | 没有配置服务器时的首屏（「还没有连接 Sonust」/「连接 Sonust」） |
| `m1-settings.png` | 设置页：服务器地址、用户名、API Key、密码、「测试连接」「保存并连接」 |
| `e2e-connected.png` | 本轮：设置页填 `http://127.0.0.1:4533` + `admin` + fixture 的 API Key，点「测试连接」得到「连接正常」 |
| `e2e-listen-playing.png` | 本轮：专辑页（Hollow Chapel，8 首，每首 0:30）在播放进行中时的画面 |

## 本轮实测（E2E）

构建机：Linux x86_64，nsh 0.11.1，rustc 1.99.1，`ANDROID_HOME=$HOME/Android/Sdk`，
`JAVA_HOME=…/mise/installs/java/temurin-21`。

```sh
# 1. 本地的 Sonust 替身（不带任何真实凭据），每行请求都打到日志
cargo build --release -p sleeve-fixture
SLEEVE_FIXTURE_LOG=1 ./target/release/sleeve-fixture --bind 127.0.0.1:4533

# 2. 手机通过数据线访问构建机的 4533
adb reverse tcp:4533 tcp:4533

# 3. 打包、安装、启动
nsh package --target android --abi arm64-v8a --run
```

真机上按顺序：首屏「连接 Sonust」→ 设置页填地址 / 用户名 / API Key →「测试连接」→
「保存并连接」→ 进入曲库 → 点开一张专辑 →「播放」。设备侧与服务器侧同时留下：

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
GET /rest/stream.view -> 200, 1323044 bytes
GET /rest/stream.view -> 200, 1323044 bytes
```

日志一行一个请求，**不含 query**（凭据在 query 里），所以这台机器的日志可以直接贴出来。

### 系统侧的播放证据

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
  `MediaSession`（`nsh top.pingfury.sleeve/nsh`，`active=true`），系统媒体控制面板能看到
  `bindPlayer: Sleeve, andata IX, Björk`（`logcat` 里的 `MiuiMediaControlPanel`）。

### 明文 HTTP 的两次失败与结论

1. 第一版：`nsh` 的 `fetch` 走 Android 的 `HttpURLConnection`，`http://127.0.0.1:4533` 被
   targetSdk 36 的明文策略拦下——UI 显示「无法连接服务器」，fixture 一条请求都没收到。
   应用自己的 `sleeve-sonust` HTTP/1.1 客户端（`std::net`）不受这条策略约束，于是
   `http://` 走自己的客户端、`https://` 仍走平台栈。
2. 第二版：连接、曲库、搜索全部通了，点「播放」后系统日志给出
   `MediaHTTPService … makeHTTPConnection` → `NuCachedSource2: source returned error -1`，
   `dumpsys audio` 里那个 `MediaPlayer` 停在 `state:idle`——播放器的 HTTP 也走 Java 栈。
   于是 `nsh.json` 打开 `android.usesCleartextTraffic`（见 `docs/PLAN.md` 的取舍记录），
   之后 `stream` 请求出现、`MediaPlayer` 进入 `state:started`。

## 未验证（不要当已验证）

- **正在播放页的进度截图**：播放确实在跑（上面三条系统证据），但自动化没有把正在播放页
  打开——它要从标签页的迷你播放器进入，而点按在真机上只稳定命中了我记录过的坐标
  （设置页与专辑页），返回标签页的那一下没有命中。**没有**两张显示时间前进的正在播放页截图。
- **后台 / 息屏继续播放**：测试期间把应用退到后台，进程仍在（`pidof` 有值），但队列的
  8 首 0:30 的音频在这期间放完了，`dumpsys audio` 已经没有任何 `MediaPlayer` 记录，
  所以**没有**拿到「后台仍在播放」的证据。nsh 0.11.1 没有前台服务（见 `PLAN.md`），
  退到后台能否持续播放必须单独实测。
- **锁屏 / 通知控制**：`MediaSession` 已注册且 `PLAYING`，但没有验证从锁屏或通知栏按下
  暂停/下一首会回到队列。
- 搜索页、迷你播放器的进度线、封面在 UI 上的实际渲染：请求发出去了，画面没有逐张核对。
