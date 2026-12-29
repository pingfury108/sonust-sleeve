#!/usr/bin/env bash
# Gets the nsh Android runtime's Java classes — the `NshView` that mounts a
# Rust root — for the Android host in apps/android.
#
# The classes are nsh's, not Sleeve's: they come from the official
# `nsh-embed-android` release archive of the nsh version this repository pins
# (0.11.1), and are put in apps/android/app/libs as a jar for Gradle. Nothing
# here is committed; the archive is checked against the sha256 GitHub publishes
# beside it.
set -euo pipefail

NSH_VERSION="0.11.1"
EXPECTED_SHA256="9102f125ad1effbe613f8ba07bb566d066819c179c7f1775907211337ca4e2c8"
ARCHIVE="nsh-embed-android.zip"
URL="https://github.com/longbridge/nsh/releases/download/v${NSH_VERSION}/${ARCHIVE}"

root="$(cd "$(dirname "$0")/.." && pwd)"
cache="${root}/apps/android/.cache"
libs="${root}/apps/android/app/libs"
jar="${libs}/nsh-runtime-${NSH_VERSION}.jar"

if [[ -f "${jar}" ]]; then
  echo "nsh runtime ${NSH_VERSION}: ${jar#"${root}/"} already there"
  exit 0
fi

mkdir -p "${cache}" "${libs}"
if [[ ! -f "${cache}/${ARCHIVE}" ]]; then
  echo "nsh runtime ${NSH_VERSION}: downloading ${URL} (about 175 MB)"
  curl -fL --retry 3 -o "${cache}/${ARCHIVE}.part" "${URL}"
  mv "${cache}/${ARCHIVE}.part" "${cache}/${ARCHIVE}"
fi

actual="$(shasum -a 256 "${cache}/${ARCHIVE}" | cut -d' ' -f1)"
if [[ "${actual}" != "${EXPECTED_SHA256}" ]]; then
  echo "nsh runtime: ${ARCHIVE} is not the archive GitHub published for v${NSH_VERSION}" >&2
  echo "  expected ${EXPECTED_SHA256}" >&2
  echo "  got      ${actual}" >&2
  rm -f "${cache}/${ARCHIVE}"
  exit 1
fi

# classes.jar of nsh.aar: the Java runtime, without the AAR's own libnsh.so
# (the app's UI library is the one nsh builds from crates/sleeve-ui).
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
unzip -q -o "${cache}/${ARCHIVE}" "nsh-embed-android/nsh.aar" -d "${work}"
unzip -q -o "${work}/nsh-embed-android/nsh.aar" "classes.jar" -d "${work}"
cp "${work}/classes.jar" "${jar}"
echo "nsh runtime ${NSH_VERSION}: ${jar#"${root}/"} (sha256 of the archive checked)"
