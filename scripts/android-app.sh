#!/usr/bin/env bash
# Builds Sleeve's Android host app (apps/android): the nsh Rust UI, then the
# thin Android shell around it that plays in the background.
#
#   scripts/android-app.sh              build apps/android/app/build/outputs/apk/debug/app-debug.apk
#   scripts/android-app.sh --install    … and install and open it on the connected device
#
# The Rust UI is nsh's to build: `nsh package --target android` compiles
# crates/sleeve-ui into libnsh.so and packs it with the nsh runtime. This
# script takes that libnsh.so and the app's assets/nsh/app.json out of the APK
# nsh made, and Gradle builds the host around them (Gradle never compiles Rust
# and never runs nsh). Both are build products: neither is committed.
set -euo pipefail

cd "$(dirname "$0")/.."
root="$(pwd)"
abi="${SLEEVE_ABI:-arm64-v8a}"

if ! command -v nsh >/dev/null 2>&1; then
  echo "nsh is not on PATH: install nsh 0.11.1 (see README.md)" >&2
  exit 1
fi
nsh_version="$(nsh --version | awk '{print $2}')"
if [[ "${nsh_version}" != "0.11.1" ]]; then
  echo "nsh ${nsh_version} is installed, this repository pins 0.11.1" >&2
  exit 1
fi

if [[ -z "${ANDROID_HOME:-}" && -d "${HOME}/Android/Sdk" ]]; then
  export ANDROID_HOME="${HOME}/Android/Sdk"
fi
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"

echo "==> nsh package --target android (builds crates/sleeve-ui into libnsh.so)"
nsh package --target android --abi "${abi}"

main="${root}/apps/android/app/src/main"
mkdir -p "${main}/jniLibs/${abi}" "${main}/assets/nsh"
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
unzip -q -o "${root}/.nsh/out/Sleeve.apk" "lib/${abi}/libnsh.so" "assets/nsh/app.json" -d "${work}"
cp "${work}/lib/${abi}/libnsh.so" "${main}/jniLibs/${abi}/libnsh.so"
cp "${work}/assets/nsh/app.json" "${main}/assets/nsh/app.json"

echo "==> nsh Android runtime (Java classes of NshView)"
"${root}/scripts/nsh-runtime.sh"

echo "==> Gradle: the Android host"
cd "${root}/apps/android"
if command -v gradle >/dev/null 2>&1; then
  gradle --console=plain :app:assembleDebug
elif command -v mise >/dev/null 2>&1; then
  mise x -- gradle --console=plain :app:assembleDebug
else
  echo "gradle is not on PATH (install Gradle 8.13+ or mise)" >&2
  exit 1
fi

apk="${root}/apps/android/app/build/outputs/apk/debug/app-debug.apk"
echo "==> ${apk#"${root}/"}"

if [[ "${1:-}" == "--install" ]]; then
  echo "==> adb install"
  adb install -r "${apk}"
  adb shell am start -n top.pingfury.sleeve/top.pingfury.sleeve.MainActivity
fi
