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

### M1 — Sonust 接入、曲库与真实播放（已完成）

| 项 | 位置 | 状态 |
|---|---|---|
| OpenSubsonic 客户端（ping / getAlbumList2 / search3 / getAlbum / getSong / getCoverArt / stream） | `crates/sleeve-sonust` | 完成，`f=json`，API Key 优先、`t`/`s` 兼容，HTTP 200 + `status:"failed"` 也算错误，类型化 `SonustError`，`Target` 的 Debug 与错误信息都不带 URL / 凭据 |
| 连接配置与凭据 | `crates/sleeve-store` | 完成：`data_dir()/sleeve/connection.json`，0600。**不是** Android Keystore / EncryptedSharedPreferences |
| 设置页（地址 / 用户名 / API Key / 密码，测试连接、保存并连接） | `crates/sleeve-ui` | 完成，真机实测「连接正常」 |
| 曲库、专辑页、搜索、迷你播放器、正在播放页、队列页 | `crates/sleeve-ui` | 完成；曲库、专辑页、点歌真机实测，搜索与正在播放页只做了代码与单元测试 |
| 本地 fixture 服务器（真 HTTP、生成 WAV/PNG、认证怪癖） | `crates/sleeve-fixture` | 完成，真机经 `adb reverse` 访问 |
| 明文 HTTP 通路 | `api.rs` + `sleeve-sonust::http` | 完成：`http://` 走自己的 HTTP/1.1 客户端（`std::net`，不受 Android 明文策略与 Java 栈约束），`https://` 走 nsh 的 `fetch` |

M1 轮的行内播放（nsh 自己的 `audio_player`，Android 上是 `android.media.MediaPlayer`）在真机上
测到了出声（`dumpsys audio` → `MediaPlayer state:started`），它是 **M0B 之前的临时形态**：
没有前台服务，退到后台是否继续播放当时没有验证。M0B 之后播放走 Android 宿主里的 Media3，
`audio_player` 只在 `nsh package` 那条构建路径上还是默认（见 §2.1）。

### M0B — 真正的后台播放（本轮完成）

**架构：薄的 Android 宿主 + nsh 全 Rust UI + Media3。** 详情见 §2.1。

| 项 | 位置 | 状态 |
|---|---|---|
| Android 宿主工程（`MainActivity`、`PlaybackService`、`PlayerBridge`、`nsh` 运行时胶水 `SleeveHost`） | `apps/android/` | 完成；Gradle + AGP 8.13.2 + JDK 17 字节码，应用 id 仍是 `top.pingfury.sleeve` |
| 播放器 | `apps/android/…/SleevePlayer.java` | Media3 1.8.0 `ExoPlayer`：`AudioAttributes(USAGE_MEDIA/CONTENT_TYPE_MUSIC)` + 音频焦点（`handleAudioFocus`）、耳机拔出暂停（`setHandleAudioBecomingNoisy`）、`setWakeMode(WAKE_MODE_NETWORK)` |
| 后台播放与前台服务 | `…/PlaybackService.java` | `MediaSessionService`：`foregroundServiceType="mediaPlayback"`，Media3 自己起停前台、发 MediaStyle 通知、收媒体键 |
| 通知 / 锁屏卡片 | Media3 `DefaultMediaNotificationProvider` + `DataSourceBitmapLoader` | 封面、标题、歌手、上一首 / 播放暂停、进度条；真机截图见 `docs/evidence/m0b-host-notification.png` |
| 队列规则的唯一来源 | `crates/sleeve-core` | 仍然是 reducer：宿主只收到 reducer 排好的播放顺序、cursor 与 loop 模式（`player.sync` 的 plan），不自己决定下一首是谁；宿主自己做的只有在 reducer 标记为不可播放的行上报错时跳过（`onPlayerError`） |
| 应用 ↔ 宿主的桥 | `crates/sleeve-ui/src/host.rs` + `PlayerBridge.java` | nsh 的 host channel（`player.hello` / `player.sync` / `player.state`），协议版本 `v=1`，JSON |
| 状态对齐 | `Queue::restore` / `Queue::follow`（`sleeve-core`） | 宿主在后台被媒体键或曲末推进后回报 cursor，reducer 跟到那里（不重新决策、不回发 plan）；App 被杀重开时用宿主 `player.hello` 的快照恢复队列与进度 |
| 明文 HTTP | `apps/android/app/src/main/AndroidManifest.xml` 的 `usesCleartextTraffic="true"` | 宿主清单放行明文；`http://` 的接口与流都可放行，`https://` 照常 |
| 构建 | `scripts/android-app.sh` + `scripts/nsh-runtime.sh` | `nsh package` 出 `libnsh.so`，Gradle 出宿主 APK |

**真机已验证**（PCW + 真机，证据在 [`docs/evidence/`](evidence/README.md)）：
点歌出声 → 按 Home 退后台继续播放并越过曲末换曲 → 息屏 52 秒仍在播放并换曲 →
`dumpsys media_session` `state=PLAYING(3)` 带 `metadata`、`dumpsys audio` 里
`AudioTrack state:started`、`PlaybackService` `isForeground=true` → `cmd media_session dispatch
pause/play` 与 `input keyevent 87/88`（下一首 / 上一首）真实改变系统状态与曲目 →
回到 App 后界面显示宿主所在的曲目 → 专辑放完且循环关闭时自动停止。

**本轮没有验证**（不要当作已完成）：锁屏（keyguard）上的控制卡片截图（截的是下拉通知栏的
媒体卡片）、从通知栏按钮直接点按、耳机拔出暂停、来电 / 导航打断的 ducking 与恢复、
蓝牙耳机媒体键、进程被杀后重开 App 的队列恢复（`Queue::restore` 只有单元测试）、
`nsh package` 那条路径在 M0B 代码之后的表现。

### M2 — 完整播放体验

**M2-A 代码完成，真机大部分验证，第三轮补上了歌单内的增删、`unstar`、行内收藏与队列编辑**
（逐项结果见 [`docs/evidence/README.md`](evidence/README.md)）：

- **安全凭据存储**：Android Keystore 的 AES-GCM 密钥加密连接的记录（`CredentialVault`），
  界面经 host channel 读写（`vault.load` / `vault.save` / `vault.clear`，`nsh.json` 的
  `capabilities.host` 已声明）；旧 `connection.json` 迁移后删除。决策逻辑在 `sleeve-store`
  的 `resolve` / `encode` / `decode`，纯 Rust 可测。
- **播放恢复**：宿主把队列（**仅元数据**：id、标题、艺人、专辑、封面 id、时长、可播标记）
  与位置、repeat、shuffle 写进同一份加密存储；进程被杀后 `player.hello` 把这份记录当作
  `restored` 快照交回，界面恢复队列与位置并停在**暂停**；下一次 plan 携带曲目并 seek 到恢复点。
- **收藏与歌单**：`star` / `unstar` / `getStarred2`、`getPlaylists` / `getPlaylist` /
  `createPlaylist` / `updatePlaylist` / `deletePlaylist`；正在播放页、队列当前行、歌单页、
  曲库「歌曲」、搜索结果、专辑页的每一行都可收藏并「加入队列」（乐观更新，服务器拒绝则回退）。
  曲库「歌单」分组接真实列表，可新建歌单、点开歌单播放、把正在播放加入、删歌单里的曲目、
  删歌单。
- **歌词**：`getLyricsBySongId`（结构化时间轴）＋ `getLyrics`（纯文本回退）；正在播放页的歌词层
  只在**有时间轴**时高亮当前行、点行 seek，纯文本不假装同步，没有歌词时安静提示。
- **播放统计**：达到阈值（一半时长，最多 4 分钟）报一次 `scrobble`，每首一次；
  失败进 `Outbox`（写在加密存储里），服务器再次可用时补报，最多 3 次后放弃。
- **队列编辑**：`Queue::remove` / `clear` / `play_next` / `add` 全在 reducer 里，队列页可删除、
  清空、下一首播放、加入队列。
- **列表在改动后就地重画**：队列页、曲库「歌单」、歌单页的列表是 nsh 的 `each` 区域，
  按条目 key、绑定到状态；队列行的按钮按曲目 id 问状态，不用画行时的位置号。
  （第三轮真机发现并修掉：见 `docs/evidence/README.md`「M2-A 第三轮」。）
- **命中偏移已修**：见 §4 的「命中区与 padding」——排版层面解决，真机复测通过；nsh 仍固定
  0.11.1（为什么升不了也写在 §4）。
- **新端点的真 HTTP 集成测试**：`sleeve-sonust/tests/against_fixture.rs` 覆盖 star / unstar /
  getStarred2、歌单增删改查、歌词（时间轴 / 纯文本 / 没有）、scrobble，全部走真 TCP。

**M2-B 还没做**：

- 歌词翻译、逐字、全屏歌词页与滚动跟随；
- 下载与离线、音质 / 输出设置（在设置页，不在主界面）；
- 通知与锁屏完善（自定义按钮与点击行为），被来电 / 导航打断后的恢复策略；
- 把 `nsh package` 那条路径收敛或明确标注为开发用（见 §2.1）；
- M2-A 真机没走完的那几项（scrobble 待发队列重发、`am kill`、通知栏按钮 / 锁屏 /
  耳机拔出 / 音频焦点），以及 `新建歌单` 旁边那个 ＋ 药丸在真机上点不动（输入框 + 键盘回车
  可以建）——逐条列在 `docs/evidence/README.md`「M2-A 第三轮」。

### M2-B — 弱网（默认 MP3 镜像、磁盘缓存与自带的 MP3 解码）

| 项 | 位置 | 状态 |
|---|---|---|
| 默认 MP3 镜像 | `sleeve-sonust::Target::stream_url` | 完成：每个流地址带 `format=mp3`，不设 `maxBitRate`（真实服务器忽略它）；http/https 都支持；单元测试与 fixture 测试覆盖 |
| 缓存 key（无凭据） | `Target::cache_key` | 完成：`sleeve:v1:<scope>:<track>:mp3`，scope 是 (server, user) 的 FNV-1a 哈希。URL 里的 apiKey 不进文件名/索引；两套库的 `tr-1` 互不混淆。真机实测索引里数不到 API Key |
| 磁盘缓存 | `apps/android/…/PlaybackCache.java` | 完成：`SimpleCache` + `LeastRecentlyUsedCacheEvictor(512 MiB)`，`CacheDataSource` 挡在所有流前，key 由 `MediaItem.setCustomCacheKey` 交给缓存，`CacheKeyFactory` 只认这个 key，没有 key 时用「去掉 query 的路径」的哈希，绝不使用带凭据的 URL |
| 弱网缓冲与预取 | `SleevePlayer.java` | 完成：`DefaultLoadControl` min 30 s / max 120 s，起播 2.5 s；Media3 自身的读前（会写进同一份缓存）+ 1 MiB 的下一首预取（当前曲缓冲 ≥ 20 s 才启动，读的是主线程维护的标志位——ExoPlayer 不能跨线程问） |
| 设置页缓存入口 | `sleeve-ui` + `CacheBridge.java` | 完成：`cache.stats` / `cache.clear`，设置页显示「已缓存 x MB」与「清除缓存」；主界面不显示 |
| **应用内 MP3 解码** | `crates/sleeve-ui/src/mp3.rs` + `apps/android/…/Mp3.java` | 完成：symphonia 0.6.1（纯 Rust，MPL-2.0）流式解码 Layer III，JNI 进/出（push 字节 / pull 交错 16 位样本），6 个单元测试 + 真实镜像文件解码实测 |
| **PCM 数据源** | `apps/android/…/PcmDataSource.java` | 完成：先经缓存嗅探首字节 —— MP3（`ID3`/帧头）与 **FLAC**（`fLaC`）都解成 PCM，当作 WAV 流交给 ExoPlayer（44 字节头；MP3 的数据长度取曲目时长 `#dm=<ms>`，FLAC 取 STREAMINFO 的帧数）；WAV 原样透传；**其余一律 `IOException` 拒绝**，不再交给会崩进程的 MediaCodec。MP3 的 seek 直接开到对应字节，无损流从头解码再丢帧。缓存里仍然存服务器给的 MP3/FLAC，key 不变 |
| **无损回落（FLAC）解码** | `crates/sleeve-ui/src/flac.rs` + `apps/android/…/Flac.java` | 完成：symphonia 0.6.1 的 FLAC reader+decoder，经 JNI 从宿主自己的缓存流里拉字节（`pcmFeed`），4 个单元测试 |
| **真机验证（第一轮）** | `docs/evidence/m2b-cache-run.txt` | fixture 缓存写盘 / key 无凭据 / scrobble 通过；真实服务连接、真实曲库与封面、真实 scope 通过；真实曲目播放当时崩（原因见下） |
| **真机验证（第二轮）** | `docs/evidence/m2b2-real-playback.txt` | **通过**：真实曲目 `PLAYING(3)`、进度 8938 → 31609 → 70676 ms 推进、`AudioTrack` maxAmplitude 17039/32736（有声音）、退到后台仍 PLAYING；缓存里有真实 scope 的 `tr-33` key 与 3 522 560 字节的 MP3（另一段 59 684 字节以 `ID3` 开头）；API Key 在缓存索引/音频/logcat 计数 0；Keystore 与后台播放回归通过 |

**真实曲目崩溃的根因（已查清，第二轮）**：这台手机（Xiaomi MIX 4，MIUI 14 / Android 14，
V816.0.8.0.UKMCNXM）在**应用进程内创建任何软件音频 `MediaCodec` 都会 SIGSEGV**。证据链：
同一份代码在 fixture 明文 HTTP + WAV 下放 20 分钟没事；关掉异步适配器没用；日志显示选的是
`c2.android.mp3.decoder`；把 `MediaCodec.createByCodecName` 挪到普通线程、主线程、去掉 nsh UI
都一样；`c2.android.flac.decoder`、`OMX.google.mp3.decoder` 也一样；**另写一个 8 KB、不依赖
Media3/nsh/自有原生库的 App，唯一一句 `createByCodecName("c2.android.mp3.decoder")` 死在同一地址**
（`0x7f34642eb0`，按 `/proc/pid/maps` 落在 `libunwindstack.so` 的只读页 —— 也就是
`libmedia` 里一次跳到坏地址的间接调用）；而 `MediaPlayer`（在 media server 进程解码）能把同一首
MP3 放完。设备上没有任何 vendor MP3 解码器，两个 APEX 版本一致（340090000），`libnsh.so` 只导出
125 个 `Java_com_longbridge_nsh_*` 符号。所以这是 ROM 的问题，绕不过去 —— 绕开的办法是**不走
MediaCodec**：Sleeve 在应用进程里自己解码（见上表）。

**M2-B 第三轮（真机，`docs/evidence/m2b3-flac-cache-run.txt`）**：

| 项 | 结果 |
|---|---|
| 无损回落播放（FLAC） | **通过**：fixture 用真实 FLAC 文件（真实服务下的 tr-158，20 713 692 字节）充当「没有 MP3 镜像的专辑」；播放 `PLAYING(3)`、position 6343 → 27391 ms、`AudioTrack state:started`，日志 `stream …:tr-41:mp3: flac, from the network` |
| 真实服务会不会回落 FLAC | 不会：26 首探测 `format=mp3` 全部 `206 audio/mpeg`；真实回落无法复现，用 fixture 构造 |
| 真实服务回归 | 通过：Keystore 里的真实连接直接连上（本轮没有再输入凭据），真实曲目 `PLAYING(3)`，position 68530 → 81830 ms |
| 缓存整首 + 离线重放 | **通过**（fixture）：日志 `wav, whole on the phone`，停掉 fixture 后仍 `PLAYING(3)` |
| 清除缓存 | **通过**：`du -sk cache/audio` 60931 KB → 39 KB |
| `am kill`（服务存活） | **通过**：进程未被杀（pid 29110），播放继续并走到下一首 |

**M2-B 剩下的**：无损流里的 seek；缓存淘汰到 512 MiB 的行为（未写满验证）；应用内解码的
耗电与 CPU；真实服务的离线重放（只验证了 fixture 的整首缓存）；下载与离线（真正的离线列表）；
锁屏卡片 / 通知栏按钮直接点按 / 耳机拔出 / 音频焦点丢失（仍未验证）；scrobble 待发队列的
离线重发（仍只有单元测试）。

### M2-C — 歌曲按拼音读，`新建歌单` 重做（已完成，真机验证）

- **「歌曲」为什么看起来只有英文歌**：真实服务的 `search3` 按自己的顺序返回 206 首（其中 166 首
  标题含中文），拉丁字母全在前，第一首中文歌排在第 40 行；Sleeve 没有过滤任何一首，只是照着
  服务器给的顺序画。现在 `crates/sleeve-core/src/sort.rs`（`pinyin` 0.11，`plain`）给每首标题算
  一个读法键（汉字转不带声调的拼音、拉丁字母小写并折掉重音符号、数字与符号原样保留、空标题排在
  最后），`state.songs_ordered()` 在曲库加载时排一次，只有「歌曲」这一页用它（以及点它时进队列
  的顺序）；专辑页、歌单页与搜索结果保持服务器的顺序。7 项单元测试覆盖中英混排、周杰伦 / 青花瓷
  这类「码点顺序与读法顺序相反」的情况、数字与符号、重音、空格、空标题不丢数据。真机：真实服务
  的「歌曲」首屏是 爱不会绝迹 / 爱要坦荡荡 / 爱，很简单 / Always Online / 把回忆拼好给你 /
  背对背拥抱（`docs/evidence/m2c-songs-pinyin-real.png`）。
- **`新建歌单` 的新交互**：旧的是输入框旁边一个 44 pt 的 ＋ 药丸，真机上点不动（见 §4 的命中
  事实）。现在曲库「歌单」页顶是一整行「＋ 新建歌单」（整行就是按压目标，里面没有可点的子元素），
  点开是 `Route::NewPlaylist` 一个独立页面：`歌单名称` 输入框（受控，`on_change` 写入信号）、
  一整行 48 pt 的「创建歌单」实心按钮（父容器只有 margin、没有 padding）、以及「取消」。空名字
  按按钮只在下面说一句「先给歌单起个名字」、不发请求；建成功后回到歌单列表并立刻出现新歌单
  （带上正在播放的那一首）。键盘回车仍是第二条提交路径，但不再是唯一路径。真机用 fixture 走通：
  `createPlaylist.view -> 200`、`getPlaylists.view -> 200`，列表出现 `m2test4 · 1 首`
  （`docs/evidence/m2c-run.txt` §1、`m2c-playlist-created.png`）。
- **这一轮的真机环境事实**：PCW 重启后 `adb reverse tcp:4533 tcp:4533` 虽被接受但数据不通（app
  在 `127.0.0.1:4533` 上什么都拿不到），fixture 因此改绑 `0.0.0.0:4533`、用 PCW 的局域网地址
  `http://192.168.31.235:4533`（`docs/evidence/m2c-run.txt` §0）。
- ~~**仍未做**：换服务器后曲库这一次会话里没有换掉~~ —— 见下面的 M2-D，已查明并修好。

### M3 — 打磨

- 转场、手势（迷你播放器上滑打开正在播放）、大屏与折叠屏布局、无障碍。
- 启动时间与滚动性能的量化，参照 nsh 的性能文档。
- 启动图（应用图标已接入自适应图标，见 `docs/evidence/m2c-icon-appinfo.png`）。

### M4 — 发布

- 版本与更新通道、签名（release keystore 不入库）、产物分发。
- 崩溃上报（符号从 `.nsh/rust-describe/android-rust-release/symbols/` 收集），隐私说明。

## 2. 架构边界

| 位置 | 职责 | 约束 |
|---|---|---|
| `crates/sleeve-core` | 领域模型（Track / Album / Artist）、播放队列 reducer（含 `restore` / `follow`）、mock 曲库 | 纯 Rust，**不依赖 nsh**，不做 I/O，不做 UI |
| `crates/sleeve-sonust` | OpenSubsonic 协议：URL、认证、解析、类型化错误；自带一个 `std::net` 的 HTTP/1.1 客户端 | 纯 Rust，**不依赖 nsh**；错误与 Debug 输出不含 URL / 凭据 |
| `crates/sleeve-store` | 连接配置与凭据（app 私有目录，0600） | 纯 Rust，**不依赖 nsh** |
| `crates/sleeve-fixture` | 测试与真机验证用的 Sonust 替身（真 HTTP、生成 WAV/PNG、认证怪癖） | 只给测试与验证用；日志不带 query |
| `crates/sleeve-ui` | 主题 token 词汇、图标、组件、页面、应用状态；`host.rs` 是到 Android 宿主的桥 | 依赖 nsh；不写业务规则（队列规则在 core），不写裸色值 |
| `apps/android/` | Android 宿主：`MainActivity`（挂 `NshView` 跑 Rust root）、`PlaybackService`（Media3 + 媒体会话 + 通知）、`SleevePlayer`、`PlayerBridge` | **没有 UI**（界面全是 nsh 的）；不决定队列规则；不写凭据、不打印 URL |
| `theme.json` + `nsh.json` | 设计 token、应用清单与 `capabilities` | token 值只在 `theme.json` 一处；`capabilities.host` 只放行 `player.hello` / `player.sync` |

已确立、后续不得破坏的边界：

1. **业务与 UI 分离**：`sleeve-core` / `sleeve-sonust` / `sleeve-store` 都不依赖 nsh，
   `cargo test` 可以完全脱离手机跑。
2. **主题 token 独立于业务**：组件与页面不写 `#RRGGBB`，只写 `theme.rs` 里的词（`hair`、`faint`、`s1`…）。
3. **队列规则唯一来源**：`sleeve-core` 的 reducer 决定放什么、下一首是谁、队列两端怎么办；
   界面只执行它的决定。Android 宿主拿到的是 reducer 排好的播放计划（播放顺序、cursor、
   loop 模式、每首的流地址与封面地址），它只在「这一行被 reducer 标为不可播放、服务器也
   确实放不了」时按 reducer 的标记跳过，其余一律照计划执行；宿主在后台推进了 cursor 之后
   是**回报**给 reducer，由 `Queue::follow` 把 cursor 跟过去，不重新决策。
4. **不做第二个设计版本**：原型只读，本仓库不复制、不生成 v2。
5. **主界面不显示技术信息**：没有协议错误码、服务器地址、码率、缓冲秒数。
6. **凭据不进日志、不进仓库**：fixture 的日志按行只打方法和 endpoint，不打 query；
   `sleeve-sonust` 的 URL 只交给播放器与 HTTP 客户端，不进日志。
7. **不引入 TSX / JS**：`apps/android` 的宿主是 Java，界面是 Rust，运行时不加载 TSX。

### 2.1 两条构建与播放路径

| 路径 | 命令 | 播放器 | 用途 |
|---|---|---|---|
| **Android 宿主（默认、真机用这条）** | `scripts/android-app.sh` → `apps/android/app/build/outputs/apk/debug/app-debug.apk` | Media3 `ExoPlayer`，在 `MediaSessionService` 里，前台服务 + 通知 + 后台 | 真机与发布 |
| 纯 nsh 运行时 | `nsh package --target android --abi arm64-v8a --run` | nsh 的 `audio_player`（`android.media.MediaPlayer`）+ nsh 的 `media_session` | 开发时快速迭代 UI（不必过 Gradle），以及 nsh 自己的验证 |

两条路径共用同一份 `crates/sleeve-ui`、同一个应用 id 与同一套界面。应用启动时用
`player.hello` 问宿主在不在：宿主回答就用 Media3（`state.rs` 的 `has_host()`），
没人回答就退回 nsh 自己的 `audio_player`。所以 `nsh package` 出来的 APK 仍然能连通、浏览、
出声，只是没有后台服务。

`apps/android` 所需的两个构建产物**不入库**，由脚本现做：`libnsh.so`（`nsh package` 打出后
从 APK 里取）、nsh 的 Java 运行时 jar（`scripts/nsh-runtime.sh` 从 nsh v0.11.1 的官方
`nsh-embed-android.zip` 里取 `nsh.aar` 的 `classes.jar`，校验 sha256）。`.gitignore` 已覆盖
`apps/android/{.cache,.gradle,build,app/build,app/libs,app/src/main/jniLibs,app/src/main/assets/nsh}`。

## 3. 环境

| 项 | 值 |
|---|---|
| nsh CLI | **0.11.1**（本机与构建机固定同一版本，`nsh --version` → `nsh 0.11.1 (9b9260c)`） |
| nsh crates | `nsh-core 0.11.1`、`nsh-base 0.11.1`（`nsh-platform-android 0.11.1` 由 `nsh package` 生成） |
| Rust | 构建机 1.99.1（nsh 要求 ≥ 1.97），edition 2024 |
| Android SDK | `platforms;android-36` + build-tools 36 + platform-tools；`ANDROID_HOME` 指向 SDK |
| JDK | temurin-21（`JAVA_HOME` 进 `PATH`） |
| Gradle | 8.14.6（`mise` 装；AGP 8.13.2、`compileSdk 36`、`minSdk 26`、`targetSdk 36`、Java 17 字节码） |
| Media3 | `media3-exoplayer` / `media3-session` **1.8.0**，`androidx.annotation 1.9.1` |
| 设备 | `adb devices` 可见；两条构建路径都用第一台，或 `ANDROID_SERIAL` 指定 |

```sh
NSH_VERSION=v0.11.1 curl -fsSL https://nsh.dev/install.sh | sh
export ANDROID_HOME="$HOME/Android/Sdk"
export JAVA_HOME="$HOME/.local/share/mise/installs/java/temurin-21"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"

cargo test --workspace                     # 不含 Android 的部分
scripts/android-app.sh                     # Rust UI → libnsh.so，再 Gradle 出宿主 APK
scripts/android-app.sh --install           # 顺便装到真机并启动
nsh package --target android --abi arm64-v8a --run   # 纯 nsh 路径（开发用）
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
- **nsh 的 `audio_player` 的 HTTP 也是 Java 栈**：`android.media.MediaPlayer` →
  `MediaHTTPService` → `HttpURLConnection`；明文流被拦时 `logcat` 是
  `NuCachedSource2: source returned error -1`，`dumpsys audio` 里那个 `MediaPlayer` 停在
  `state:idle`。要放明文流必须 `nsh.json` 的 `android.usesCleartextTraffic`。
- **明文开关只有 `nsh.json` 的 `android.usesCleartextTraffic`**（默认 `false`）。`nsh package`
  给它 `android:usesCleartextTraffic="true"`；「只放行 127.0.0.1」的那张 network security
  config 只用于 TSX 的开发宿主（`nsh run` 的 dev host / `nsh test`），Rust 应用自己的 APK
  拿不到，也没有按 build type 区分清单的机制。
- **`AndroidConfig` 的全部键**（CLI 二进制里的字段表）：`targetSdk`、`minSdk`、
  `screenOrientation`、`usesCleartextTraffic`、`allowBackup`、`extractNativeLibs`、`libraries`、
  `manifestPlaceholders`、`permissions`、`queries`、`launchScreen`。**没有**往 `<application>`
  加 `<service>` / `<receiver>` 的键——这是 M0B 必须自建 Android 宿主的原因。
- **`nsh.aar` / `NshView` 只跑 TSX**：官方文档写明「The AAR runs TSX only: a Rust app … ships
  on Android as the APK `nsh package --target android` builds」。但它里面的 `NshView` 是同一个
  运行时类，`public void runRustApp(String dir)` 会调 `Native.runRust(handle)` 挂载**当前加载的**
  `libnsh.so` 里的 Rust root——所以「宿主用自己的 `libnsh.so` + nsh 的 Java 运行时」这条路是通的
  （我们就是这么做的），只是官方没有为它发 API。
- **`SleeveHost` 为什么要放进 `com.longbridge.nsh` 包**：`NshView.useStandaloneLimits()`、
  `ownSystemBars()`、`setMediaSessionEnabled()`、`DevActivity.edgeToEdge/systemBars`、
  `NshView.mounter()` 都是包内可见（运行时自己的 `AppActivity` 在用）。宿主需要它们，
  所以在 `apps/android/…/com/longbridge/nsh/SleeveHost.java` 里用同包薄封装调用，其余一律用
  公开 API（`NshView` 构造、`runRustApp`、`handle`、`send`、`destroy`、`handleBack`）。
- **host channel 的 `capabilities.host` 必须有**：`Capabilities::host` 默认是空的——文档写明
  「empty: none, also for apps without a declaration」。不声明 `capabilities` 时
  `host_call("player.hello")` 会被拒（`HostError::Denied`）。而一旦声明，`Capabilities::all()`
  的默认就**不再**生效，所以 `nsh.json` 里要一并写清网络与音频（见工作区根 `nsh.json`：
  `network.hosts: ["*"]`、`audio`、`mediaSession`、`host: ["player.hello", "player.sync"]`）。
  nsh 会把这串 `capabilities` 编成 Rust root 的 `capabilities_json(...)`（生成代码可见）。
- **媒体会话**：`set_media_metadata` / `set_media_playback_state` /
  `set_media_action_handler` 在 Android 上注册 `MediaSession` + `MediaStyle` 通知，只支持
  play / pause / stop，**没有**封面、没有上一首 / 下一首（`MediaSessionAction::ALL` 只有三个）。
  宿主路径里这些 API 不再使用（`SleeveHost` 关掉了 nsh 的媒体会话，由 Media3 接管）。
- **没有前台服务、没有 Media3**：运行时的 dex 里只有 `android.media.MediaPlayer` 与
  `AudioManager` 的音频焦点（`AUDIOFOCUS_GAIN` / `LOSS` / `LOSS_TRANSIENT` 都在
  `Audio.java` 里处理），清单里没有 `<service>`，也没有 ExoPlayer；`nsh package` 出来的 APK
  只有 `classes.dex` + `libnsh.so` + `assets/nsh/app.json`。
- **主题**：`nsh.json` 的 `theme` 是 shadcn 风格的 `cssVars` 文件；自定义 token 用
  `theme().color("faint")` 取（`Option<AdaptiveColor>`）；`.bg()` / `.text_color()` 收的是
  `IntoReactive<AdaptiveColor>`；`.font_weight()` 是静态参数，换字重要 `.style_when`。
- **列表**：`list(count, |at| row)`，行内容必须是绑定（单元格会被复用）；上万条的信号用
  `signal_with(.., SignalEquals::Never)`，否则每次写入都做 O(n) 比较。
- **`nsh run` 不监视 `nsh.json`**：改了它要重新起 `nsh run`，或者直接 `nsh package --run`。
- **命中区与 padding（踩过的坑，真机实测）**：nsh 0.11.1 在 Android 上给一个**带 padding 的容器
  里的直接子按钮**算出的命中区会偏开一个 padding 的距离（专辑页「播放」药丸画在 y 983–1080、
  命中区在 1040–1130，偏 55 px = `pt_5` 的 20 逻辑 px × 2.75）。把这个容器的 padding 换成
  margin（`pt_5` → `mt_5`，视觉位置一模一样）之后偏移就没了：正中与上边缘 +7 px 都能点
  （`docs/evidence/m2a2-hit-test-run.txt`）。所以**容器自己不带 padding 去装可点的子元素**，
  留白用容器自己的 margin（`mx_*` / `mt_*`）或子元素的 margin。祖父容器的 padding 不影响
  —— 药丸行在 `px_4().pt_2()` 的页头里，命中与画面一致。
- **这个偏移没法靠升 nsh 解决（查过）**：crates.io 上 `nsh-core` / `nsh-platform-android` 最新仍是
  0.11.1；GitHub nightly `2026-12-29 (152dd30)` 比 v0.11.1 多 913 个提交，
  `nsh-platform-android` 460 个文件里改了 89 个、新增 137 个，但 `Box.java` / `Mounter.java` /
  `TouchTracker.java` / `Node.java` 中没有一处与 padding 或命中区有关（唯一相关的是
  `#8713 Place touches and the mouse in transformed views`，说的是被缩放 / 旋转的视图）。而且
  nightly 的 CLI 会把应用里的 `nsh-core = "0.11.1"` 改指到它自己的 git 提交
  （`nsh-cli/src/rust_app/crates.rs` 的 `Nsh::Nightly(rev)`），升 CLI 就会连 Rust 侧一起换成 git
  版本。因此**仍然固定在 0.11.1**。

## 5. 验收与证据

- 测试：`cargo test --workspace` —— `sleeve-core` 57、`sleeve-fixture` 22、
  `sleeve-sonust` 40 + 13（对 fixture 的真 HTTP 集成测试，含 M2-A 的 star / 歌单 / 歌词 /
  scrobble）、`sleeve-store` 11、`sleeve-ui` 32，共 175 项，全部通过；
  `cargo check --workspace --all-targets` 无警告；`cargo fmt --check` 干净。
- 构建：`nsh check` 通过；`scripts/android-app.sh` 出 `app-debug.apk` 并装到真机；
  `nsh package --target android --abi arm64-v8a --run` 仍可打包运行（另一条路径）。
- 真机：`docs/evidence/README.md` 记录了每轮的命令、fixture 日志、`dumpsys` 输出、截图，
  以及**没有验证**的项目。
- 仓库卫生：`git status` 干净；`.nsh/`、`target/`、`apps/android` 的构建产物、APK 都不入库；
  无密钥、token、私有路径。

## 6. 风险与待决

| 风险 / 待决 | 现状 | 应对 |
|---|---|---|
| 宿主与 nsh 的耦合 | `apps/android` 通过 `SleeveHost`（同包）用了 nsh 运行时的包内 API，并依赖 `nsh.aar` 的 `classes.jar` 与 nsh 生成的 `libnsh.so` | 两者都钉在 nsh **0.11.1**；升级 nsh 时同时改 `Cargo.toml`、`nsh.json`、`scripts/nsh-runtime.sh` 里的版本与 sha256，并重跑真机验证 |
| 官方不支持「AAR 跑 Rust root」 | 文档写明 AAR 只跑 TSX；我们走的是同一个 `NshView.runRustApp` 的公开方法 | 若 nsh 以后阻止这条路，退路是：等 nsh 提供前台服务/原生模块，或把 Media3 播放放进一个原生模块，由 nsh 的 Android 后端调它；界面仍然是全 Rust |
| 明文 HTTP 的全局开关 | 宿主清单 `usesCleartextTraffic="true"`，`nsh.json` 也开着：app 内所有 `http://` 都放行 | 保留（自建 Sonust 常见形态就是局域网 `http://`，用户明确要求）；`https://` 仍走系统栈与信任库。若要收紧：删掉这两个键，代价是明文流被系统拦下（连接与曲库仍可用，因为那条路是自己发的），并在设置页拒绝 `http://` |
| 凭据存储 | 已在 M2-A 换成 Android Keystore AES-GCM（`CredentialVault`），旧明文文件迁移后删除；真机实测 `shared_prefs/sleeve_vault.xml` 只有密文，`grep` 不到 API Key 与地址 | 保持：宿主侧流地址里的凭据仍只在内存与 MediaItem 里 |
| 「保存并连接」的任务所有权 | 已修（`app_task`），但这是一个容易再犯的坑 | 新增跨屏异步工作时一律走 `app_task`，不加裸 `spawn` |
| 队列恢复 | 真机已实测 `am force-stop` 后重开回到同一队列同一首与位置（见 `docs/evidence/m2a-restored-listen.png`）；`am kill`（服务活着）那条路径仍未实测 | M2-B 补 `am kill` 与「重开后按播放从恢复点续播」 |
| nsh 0.11.1 的 Android 命中偏移 | 实测（真机）：带 padding 的容器里的**直接子按钮**命中区偏开一个 padding（专辑页「播放」药丸偏 55 px）。第二轮把那份 padding 换成 margin（视觉不变）后**偏移消失**：药丸正中与上边缘 +7 px 都能点（`m2a2-hit-test-run.txt`）。nsh 这边没得升：crates.io 最新仍是 0.11.1，nightly `152dd30` 的 Android 运行时在 padding / 命中区上一处没改，且 nightly 会把 crate 改指到 git 提交 | 规则写进 §4 与代码注释：**容器自己不带 padding 去装可点的子元素**，留白用 margin。第二轮的 5 处（三个页头返回、测试连接、保存并连接、曲库齿轮）已改，真机上还没重新点过 |
| 打断与耳机 | `handleAudioFocus`、`setHandleAudioBecomingNoisy` 都设了（Media3 内建），**没有**在真机上验证来电 / 耳机拔出 | M2 用 `adb shell` 的音频焦点工具或真机手动验证；不行就自己写 `AudioManager` 焦点回调 |
| 两个 APK 同名 | 两条路径都用 `top.pingfury.sleeve`，互相覆盖安装（数据保留：同一个 debug 签名） | 开发时注意当前装的是哪一个（宿主有 `PlaybackService`，`nsh package` 的没有）；M2 决定是否改包名或只留一条 |
| nsh 版本漂移 | CLI 与 crates 都固定在 0.11.1 | 升级时同时改 `Cargo.toml`、`nsh.json`、`scripts/nsh-runtime.sh`、本文 §4 与 §3 |
| 中文字体与排版 | Android 系统字体与设计稿的 SF Pro / PingFang 不同 | 主题不写死字体，跟随系统；M3 再调字重与行高 |
| 应用图标 | **已完成**：Android 宿主接入自适应图标（纸白底 + 黑胶唱片，两圈纸白沟槽 + 琥珀标签，矢量 `ic_launcher_foreground.xml`），真机系统应用信息页已确认显示（`docs/evidence/m2c-icon-appinfo.png`）；纯 `nsh package` 路径未带图标 | 启动图仍待 M3；若需纯 nsh 路径图标另处理 |

### M2-D — 曲库读全，换服务器当场换库（已完成，真机验证）
**第二轮（真实服务复核，部分验证）** —— `docs/evidence/m2e-run.txt`：`测试连接` 的结果行在这一版
真机上是画出来的（`✓ 连接正常`，表单与已连接不同服务器时是 `✓ 连接正常 · 还未切换`），上一轮的
「结果行不画」没有复现，也没有为此改代码；它不切库、不重读库（整个会话只有一条 `library:` 行）。
把设置切到真实服务并按 `保存并连接`：**连接成功**（`已连接 · st.pingfury.top · Sonust 0.1.0`，
凭据进 vault，没 force-stop），但 **曲库没读下来** —— 听页「无法连接服务器」，无 `library:` 行，
重试同样失败。构建机上用同一把 key `curl search3` 是 200 / 3.76 s / 206 首歌 151 专辑 84 艺人，
所以服务器正常，问题在 App 侧路径 —— ~~根因未查明~~ **第三轮查明并已读下来**，见下。
环境上也记一笔：这一轮 MIUI 桌面
（`com.miui.home`）在同一条 MediaCodec 崩溃（同一故障地址）上反复重启，会把前台抢走，真机自动化
每一步都要核对前台 Activity。


- **分页读全库**：`search3` 一次最多 500 条（服务端 clamp），`Api::library` 原来只问一次，曲库超过
  500 首就被截断。`crates/sleeve-sonust/src/paging.rs` 的 `Pager` 是唯一的规则：每条列表各自记
  offset，一页为空、或一整页没有新 id（服务器不认 offset，把第一页又发一次）就结束，另有
  `MAX_PAGES = 64` 兜底；一页一条列表都不多时就一次请求把三种一起走完。`Client::search_all` 与
  `Api::search_all` 都走这条规则（后者是异步驱动，同一份 `Pager`）。fixture 的 `search3` 支持
  `songOffset`/`albumOffset`/`artistOffset`（艺人 id 在整张列表上编号，翻页不会错位）。第一页失败
  照旧是错误；后面某一页失败就用手上已有的页停下（`paging::walk`），不会把屏幕清空。
- **「保存并连接后曲库还是旧的」的根因**：不是网络，也不是状态层。nsh 0.11.1 的虚拟列表复用
  cell，cell 的内容只建一次、只有**绑定**会重跑；`歌曲` 与 `专辑` 的行当时用
  `track.title.clone()` 这类「建的时候读一次」的值，所以换库后只有封面（走绑定）与数量变了。
  现在两页的每一行都是读「cell 当前下标那一条」的闭包（封面、字母标记、底色、标题、副标题、时长、
  是否在放、收藏星标、「加入队列」的目标），并按 track / album id `.key_at(...)`。
- **换服务器**：`connect()` 现在有 generation（每次连接 +1，迟到的 ping / 库结果丢掉）和 identity
  （server + user）：换服务器立刻清空曲库、收藏、歌词缓存并把队列停掉（那个队列是旧服务器的音乐，
  宿主收到空 plan 会 `player.stop()`），同一服务器只换 key 则保留队列；`route` 回到 Main，
  专辑页 / 歌单页的结果只在仍停在该页时才落地。`测试连接` 不碰连接与曲库；设置页的已连接一行现在写
  `已连接 · <地址> · <服务器>`，地址去掉 scheme（`state::address_of`）。
- **真机（fixture，PCW + 192.168.31.245:41765）**：fixture A 150 专辑 × 8 首 = 1200 首，
  logcat `library: 1200 songs, 150 albums, 8 artists`，fixture 收到 3 张满页 + 1 张空页的
  `search3`；切到 fixture B（6 首）同一个 pid 17613，`library: 6 songs, 3 albums, 3 artists`，
  曲库 → 歌曲正好 6 行，没有旧库残留（`docs/evidence/m2d-run.txt` §2/§3、`m2d-*.png`）。
- **未验证**：真实服务这轮没有 key（`/tmp/sleeve-real-api-key` 已不在），所以真实服务 206 首与真实
  服务切换都没重测；`测试连接` 结果显示这一行在真机上没画出来（ping 确实发了），措辞改动未经目视
  确认；一个不回答的 ping 会让 App 停在「正在连接 Sonust…」（本轮发现，未修）。

**第三轮（真实服务的库在真机上读下来了，根因是链路慢）** —— `docs/evidence/m2f-run.txt`、
`m2f-real-songs-pinyin.png`。App 从 vault 的 `https://st.pingfury.top` 连上后，`search3` 第一页
**200 / 119622 字节 / 63.459 秒**，后面几张 1–12 秒；`library: 206 songs, 151 albums, 84 artists`
落地（同一 pid、无 force-stop）。手机自己用 curl 量同一把 key、同一查询：ping 的 TLS 握手
2.6–13.6 秒、`search3` 119622 字节 5.4–47.4 秒；同一时刻构建机是 2.96 秒；两端到服务器 RTT
都是 ~210–250 ms —— 服务器没坏、响应没被截断，是**长距离链路慢且抖**。nsh 平台栈的
`HttpURLConnection` 读超时是 60 秒（`Net.class` 的 `setReadTimeout(60000)`），一次大页超过它就
报「没有回答」——这就是上一轮「ping 成功、曲库失败、无 `library:` 行」的原因。改三件事：
(1) 库分两段读：`search3` 先上屏，`getAlbumList2 ×2` / `getPlaylists` / `getStarred2` 随后补
（`Api::library_core` + `Api::beside_library`，都是可选，读不到就空着；服务端不给专辑时用
`newest` 兜底）；(2) 读不到再问一次：`LIBRARY_TRIES`/`PING_TRIES` 各 2 次，且只有
`Unreachable`/`Http` 这类能自己好的失败才重试（`worth_another_try`）；(3) 读的过程中说出来：
`reading_library` 状态，听页 hero 与歌曲页空态写「正在读取曲库…」。**仍未验证**：滚到 206 首
末尾；第三轮新构建的重试与空态本身（单测 + 日志，真机只验了库读下来与首屏）。
