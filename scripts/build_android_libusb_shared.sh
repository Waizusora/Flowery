#!/usr/bin/env bash
# Build shared libusb-1.0 for Android ABIs used by Flowery (arm64-v8a, x86_64).
# Output is consumed by cargo-ndk via PKG_CONFIG_PATH and packaged under jniLibs.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LIBUSB_VERSION="${LIBUSB_VERSION:-1.0.30}"
LIBUSB_TAG="v${LIBUSB_VERSION}"
API_LEVEL="${ANDROID_API_LEVEL:-26}"
PREBUILT_ROOT="${ROOT}/native/prebuilt/libusb"
JNI_LIBS="${ROOT}/app/src/main/jniLibs"
SRC_DIR="${ROOT}/native/prebuilt/libusb-src"

NDK_VERSION="30.0.16248370"

if [[ -z "${ANDROID_NDK_HOME:-}${ANDROID_NDK_ROOT:-}" ]]; then
  # Match app/build.gradle.kts and the Android CLI CI package pin.
  for candidate in \
    "${ANDROID_HOME:-}/ndk/${NDK_VERSION}" \
    "${ANDROID_SDK_ROOT:-}/ndk/${NDK_VERSION}"; do
    if [[ -d "$candidate" ]]; then
      export ANDROID_NDK_HOME="$candidate"
      break
    fi
  done
fi
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$NDK" || ! -d "$NDK" ]]; then
  echo "Android NDK $NDK_VERSION not found. Install that version or set ANDROID_NDK_HOME." >&2
  exit 1
fi

NDK_REVISION="$(sed -n 's/^Pkg.Revision = //p' "$NDK/source.properties")"
if [[ "$NDK_REVISION" != "$NDK_VERSION" ]]; then
  echo "Expected Android NDK $NDK_VERSION, found ${NDK_REVISION:-unknown} at $NDK." >&2
  exit 1
fi

HOST_TAG="$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)"
case "$HOST_TAG" in
  linux-x86_64|linux-amd64) HOST_TAG=linux-x86_64 ;;
  darwin-arm64|darwin-aarch64) HOST_TAG=darwin-arm64 ;;
  darwin-x86_64) HOST_TAG=darwin-x86_64 ;;
esac
TOOLCHAIN="${NDK}/toolchains/llvm/prebuilt/${HOST_TAG}"
if [[ ! -d "$TOOLCHAIN" ]]; then
  echo "NDK LLVM toolchain not found at $TOOLCHAIN" >&2
  exit 1
fi

mkdir -p "$SRC_DIR"
if [[ ! -f "${SRC_DIR}/libusb-${LIBUSB_VERSION}/configure" ]]; then
  rm -rf "${SRC_DIR}/libusb-${LIBUSB_VERSION}"
  archive="${SRC_DIR}/libusb-${LIBUSB_VERSION}.tar.bz2"
  url="https://github.com/libusb/libusb/releases/download/${LIBUSB_TAG}/libusb-${LIBUSB_VERSION}.tar.bz2"
  echo "Downloading ${url}"
  curl -fsSL "$url" -o "$archive"
  tar -xjf "$archive" -C "$SRC_DIR"
fi
SRC="${SRC_DIR}/libusb-${LIBUSB_VERSION}"
BUILD_TRIPLET="$("${SRC}/config.guess")"

build_abi() {
  local abi="$1"
  local triple="$2"
  local clang_triple="$3"
  local out="${PREBUILT_ROOT}/${abi}"
  local build_dir="${SRC_DIR}/build-${abi}"
  local host_tools="${build_dir}/host-tools"
  rm -rf "$build_dir"
  mkdir -p "$build_dir" "$out" "$host_tools"

  # Autoconf/libtool probes target-prefixed tools while cross-compiling.
  # Android's NDK provides LLVM's objdump; expose it under the target triplet.
  local OBJDUMP="${TOOLCHAIN}/bin/llvm-objdump"
  [[ -x "$OBJDUMP" ]] || { echo "Missing NDK objdump tool $OBJDUMP" >&2; exit 1; }
  ln -s "$OBJDUMP" "${host_tools}/${triple}-objdump"

  # libtool also probes for the host-side 'file' inspection utility using the
  # target prefix. It must remain the host utility (it inspects build artifacts,
  # it is not executed on Android), but the prefixed name avoids Autoconf's
  # cross-tool fallback warning.
  local FILE_TOOL
  FILE_TOOL="$(command -v file)"
  [[ -x "$FILE_TOOL" ]] || { echo "Missing host file utility" >&2; exit 1; }
  ln -s "$FILE_TOOL" "${host_tools}/${triple}-file"

  # libtool probes for the Windows PE manifest tool even for Android ELF.
  # A target-prefixed no-op satisfies that irrelevant probe without falling
  # back to the host 'mt' tape utility or affecting Android link steps.
  local NOOP_TOOL
  NOOP_TOOL="$(type -P true)"
  [[ -x "$NOOP_TOOL" ]] || { echo "Missing host no-op utility" >&2; exit 1; }
  ln -s "$NOOP_TOOL" "${host_tools}/${triple}-mt"

  local CC="${TOOLCHAIN}/bin/${clang_triple}${API_LEVEL}-clang"
  local CXX="${TOOLCHAIN}/bin/${clang_triple}${API_LEVEL}-clang++"
  local AR="${TOOLCHAIN}/bin/llvm-ar"
  local RANLIB="${TOOLCHAIN}/bin/llvm-ranlib"
  local STRIP="${TOOLCHAIN}/bin/llvm-strip"
  local NM="${TOOLCHAIN}/bin/llvm-nm"
  [[ -x "$CC" ]] || { echo "Missing compiler $CC" >&2; exit 1; }

  pushd "$build_dir" >/dev/null
  PATH="${host_tools}:${PATH}"
  export PATH CC CXX AR RANLIB STRIP NM
  export CFLAGS="-fPIC -O2"
  export LDFLAGS="-Wl,-soname,libusb-1.0.so"
  "$SRC/configure" \
    --build="${BUILD_TRIPLET}" \
    --host="${triple}" \
    --prefix="${out}" \
    --enable-shared \
    --disable-static \
    --disable-udev \
    --disable-examples-build \
    --disable-tests-build
  make -j"$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 2)"
  make install
  popd >/dev/null

  # pkg-config for cargo / libusb1-sys probe during cross builds
  local pc_dir="${out}/lib/pkgconfig"
  mkdir -p "$pc_dir"
  cat > "${pc_dir}/libusb-1.0.pc" <<EOF
prefix=${out}
exec_prefix=\${prefix}
libdir=\${prefix}/lib
includedir=\${prefix}/include
Name: libusb-1.0
Description: C library for USB device access (Android shared build for Flowery)
Version: ${LIBUSB_VERSION}
Libs: -L\${libdir} -lusb-1.0
Cflags: -I\${includedir}/libusb-1.0
EOF

  mkdir -p "${JNI_LIBS}/${abi}"
  # Prefer the real shared object name Android loads as "usb-1.0".
  local so
  so="$(find "${out}/lib" -maxdepth 1 -name 'libusb-1.0.so*' | head -n 1)"
  if [[ -z "$so" ]]; then
    echo "Shared libusb was not produced for ${abi}" >&2
    exit 1
  fi
  cp -f "$so" "${JNI_LIBS}/${abi}/libusb-1.0.so"
  echo "Installed shared libusb for ${abi} -> ${JNI_LIBS}/${abi}/libusb-1.0.so"
}

build_abi arm64-v8a aarch64-linux-android aarch64-linux-android
build_abi x86_64 x86_64-linux-android x86_64-linux-android

echo "libusb ${LIBUSB_VERSION} shared Android libraries ready under ${PREBUILT_ROOT}"
