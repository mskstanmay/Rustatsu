#!/bin/sh
# Builds the Android app for phones (64-bit ARM). Run it from Git Bash, never next to another cargo command:
#   crates/app/android.sh          test build, installed next to the real app as "Rustatsu test"
#   crates/app/android.sh release  the app for GitHub, signed with the owner's key (unsigned where the key is missing)
# Few jobs at low priority, because the linker needs much memory.
set -e
cd "$(dirname "$0")"
export PATH="/t/Software/Rust/cargo/bin:$PATH" CARGO_HOME='T:\Software\Rust\cargo' RUSTUP_HOME='T:\Software\Rust\rustup'
export JAVA_HOME="${JAVA_HOME:-T:\\Software\\Java}" ANDROID_HOME="${ANDROID_HOME:-$LOCALAPPDATA\\Android\\Sdk}"
export NDK_HOME="${NDK_HOME:-T:\\Software\\AndroidNdk\\android-ndk-r28c}" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
# Downloads of Gradle and npm go to T:, because C: is nearly full.
if [ -d /t/Software ]; then
  export GRADLE_USER_HOME="${GRADLE_USER_HOME:-T:\\Software\\GradleHome}" npm_config_cache="${npm_config_cache:-T:\\Software\\npm-cache}"
fi
tauri() { nice -n 19 npx --yes @tauri-apps/cli@2.13.1 "$@"; }
if [ "$1" = release ]; then
  KEY=/t/Software/RustatsuSigning/signing.properties
  if [ -f "$KEY" ]; then RUSTATSU_SIGNING="$(cygpath -m "$KEY")"; export RUSTATSU_SIGNING; fi
  tauri android build --ci --apk --target aarch64
else
  # Without debug information the library is a tenth of the size; optimised a little, or parsing takes seconds.
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_OPT_LEVEL=1 tauri android build --ci --debug --apk --target aarch64
fi
