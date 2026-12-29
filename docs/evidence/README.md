# M0A 设备证据

真实设备截图，`adb exec-out screencap -p` 直接抓取，未做任何修改。

| 文件 | 内容 |
|---|---|
| `m0a-listen.png` | 「听」首页：标题、继续播放 hero（封面 / 标题 / 艺人 · 专辑 / 进度轨道 / 0:00 / 4:09 / 琥珀播放键）、最近播放（横向封面架）、最近添加（专辑行）、四个底部导航 |
| `m0a-library.png` | 「曲库」页首次进入：搜索入口、专辑 / 艺人 / 歌单 / 歌曲分组（歌曲选中）、10,000 条 mock 曲目的列表头部 |
| `m0a-library-scrolled.png` | 同页向上滑动之后：虚拟化列表滚动到四十余行处，单元格已被回收复用（同一批视图画的是新的行） |

## 构建与安装记录

构建机：Linux x86_64，nsh 0.11.1（`nsh --version` → `nsh 0.11.1 (9b9260c)`），rustc 1.99.1，
Android SDK `platforms;android-36` + build-tools，NDK 26.3.11579264，JDK temurin-21。

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
nsh check                                        # ✓ Checked sleeve-ui
nsh package --target android --abi arm64-v8a --run
```

输出：

```
Building the Rust crate sleeve-ui…
✓ Built the Rust crate sleeve-ui (23.9s)
✓ Built libnsh.so of sleeve-ui for arm64-v8a (868ms)
warn signing with the debug key: pass --keystore for store releases
Packaging .nsh/out/Sleeve.apk…
✓ Packaged .nsh/out/Sleeve.apk (arm64-v8a) (2.5s)
Installing top.pingfury.sleeve on adb-806b8678-9H0lQb._adb-tls-connect._tcp…
✓ Launched top.pingfury.sleeve on adb-806b8678-9H0lQb._adb-tls-connect._tcp (2.6s)
```

设备侧核对：

```
$ adb devices
List of devices attached
adb-806b8678-9H0lQb._adb-tls-connect._tcp	device

$ adb shell dumpsys activity activities | grep ResumedActivity
topResumedActivity=ActivityRecord{ab74a0 u0 top.pingfury.sleeve/com.longbridge.nsh.AppActivity t987}

$ adb shell pidof top.pingfury.sleeve
31555
```

## 构建耗时的事实

- 第一次构建 `libnsh.so`（arm64-v8a）用了 12m39s：首次交叉编译 nsh 的整套 crates。
- nsh 默认给 APK 打 `arm64-v8a` + `armeabi-v7a` 两个 ABI；只装到这台 arm64 设备时用
  `--abi arm64-v8a` 可以省掉 v7a 那一轮编译。之后增量重建 `libnsh.so` 不到 1 秒，
  重新打包并安装启动约 5 秒。
- 打包用 SDK 的 build-tools，不经 Gradle；未签名发布密钥时使用 debug 签名（nsh 会给出警告）。
