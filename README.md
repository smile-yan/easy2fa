# easy2fa

[![CI](https://github.com/smile-yan/easy2fa/actions/workflows/ci.yml/badge.svg)](https://github.com/smile-yan/easy2fa/actions/workflows/ci.yml)
[![Release](https://github.com/smile-yan/easy2fa/actions/workflows/release.yml/badge.svg)](https://github.com/smile-yan/easy2fa/actions/workflows/release.yml)

用 Rust 编写的跨平台双因素认证（2FA）工具：一个纯 Rust 核心库、一个命令行 + 终端交互界面，以及一套共享 UI 的 egui 图形界面（桌面 / Android / iOS）。

## 平台支持

| 平台 | CLI (`easy2fa`) | GUI (`easy2fa-app`) | 渲染后端 |
| --- | --- | --- | --- |
| macOS (arm64 / x86_64) | ✅ | ✅ | OpenGL (glow) |
| Linux (x86_64 / aarch64, glibc / musl 静态) | ✅ | ✅ | OpenGL (glow) |
| Windows (x86_64) | ✅ | ✅ | OpenGL (glow) |
| Android (arm64-v8a / armeabi-v7a / x86_64) | — | ✅ | Vulkan / GLES (wgpu) |
| iOS (arm64 / 模拟器) | — | ✅ | Metal (wgpu) |

所有端共享同一份 `easy2fa-core` 与加密保管库文件格式，保管库可在桌面与移动端之间直接复制使用。核心库不依赖任何操作系统 API，已验证可在 `aarch64-apple-ios`、`wasm32-wasip1` 等目标上编译。

## 功能

- **算法**：RFC 4226 HOTP、RFC 6238 TOTP（SHA-1 / SHA-256 / SHA-512）、Steam Guard 5 位码
- **账号管理**：`otpauth://` 与 `steam://` URI 导入/导出、批量导入、按 issuer/label/ID 检索
- **加密保管库**：AES-256-GCM + Argon2id，文件头包含 KDF 参数与版本号，AAD 防止参数篡改，原子写入，Unix 下权限 `0600`
- **交互体验**：TUI 带实时倒计时、搜索、剪贴板复制；GUI 带响应式布局、自动锁屏（5 分钟）、备份/恢复
- **安全细节**：密钥在内存中通过 `zeroize` 擦除；锁屏时清空内存中的密码与保管库；明文 JSON 导出需显式指定并给出警告

## 快速开始

```bash
# 构建
cargo build --release -p easy2fa -p easy2fa-app

# 首次初始化（密码至少 8 位）
./target/release/easy2fa init

# 添加账号（支持 otpauth:// 或 steam:// URI）
./target/release/easy2fa add 'otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub'

# 查看验证码 / 复制到剪贴板
./target/release/easy2fa code GitHub:alice
./target/release/easy2fa code GitHub:alice --copy

# 校验用户输入的验证码（TOTP 自动容忍 ±1 时间窗）
./target/release/easy2fa verify GitHub:alice 123456

# 列出、重命名、删除、导入、导出
./target/release/easy2fa list
./target/release/easy2fa rename GitHub:alice --issuer GitHub --label alice@work
./target/release/easy2fa export backup.otpauth
./target/release/easy2fa import backup.otpauth
./target/release/easy2fa export --json backup.json   # 明文备份，妥善保管
./target/release/easy2fa remove GitHub:alice

# 交互式 TUI（不带子命令时也会进入 TUI）
./target/release/easy2fa tui
```

默认保管库位置：
- macOS / Linux：`$XDG_CONFIG_HOME/easy2fa/easy2fa.vault` 或 `~/.config/easy2fa/easy2fa.vault`
- Windows：`%APPDATA%\easy2fa\easy2fa.vault`
- Android：应用私有目录 `internal_data_path()/easy2fa.vault`
- iOS：`~/Library/Application Support/easy2fa/easy2fa.vault`

可用 `-v/--vault <PATH>` 或 `EASY2FA_VAULT` 覆盖；密码可通过交互输入或 `EASY2FA_PASS` 提供（脚本场景）。

GUI 启动：

```bash
./target/release/easy2fa-app
```

TUI 快捷键：`↑/↓` 或 `j/k` 选择，`c` / `Enter` 复制验证码，`/` 搜索，`a` 添加，`d` 删除，`q` 退出。

## 项目结构

```
crates/
  easy2fa-core/   纯 Rust 核心：OTP 算法、otpauth URI、加密保管库、单元测试
  easy2fa-cli/    clap CLI + ratatui 交互式 TUI
  easy2fa-app/    eframe/egui 图形界面（桌面 + Android + iOS 入口）
mobile/android/   无 Java 代码的 NativeActivity Gradle 工程
scripts/          桌面多架构与移动端构建脚本
```

## 打包安装包

```bash
# Android APK（universal，含 arm64-v8a / armeabi-v7a / x86_64）
# 需要 JDK 17+、Android SDK（ANDROID_HOME）与 NDK（ANDROID_NDK_HOME）
cargo install cargo-ndk
export ANDROID_HOME="$HOME/Library/Android/sdk"
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/<version>"
./scripts/build-android-apk.sh                # -> dist/easy2fa-<version>-android.apk

# iOS IPA（需要 macOS + Xcode 与 aarch64-apple-ios 目标）
rustup target add aarch64-apple-ios
./scripts/build-ios-ipa.sh                    # -> dist/easy2fa-<version>-ios-unsigned.ipa
# 若设置 IOS_SIGN_IDENTITY / IOS_PROVISIONING_PROFILE / IOS_TEAM_ID，则产出已签名 .ipa

# 桌面安装包（需先 cargo build --release）
./scripts/package-macos-dmg.sh aarch64-apple-darwin arm64  # -> dist/easy2fa-<version>-macos-arm64.dmg
./scripts/package-linux-deb.sh                             # -> dist/easy2fa_<version>_amd64.deb
makensis /DVERSION=<version> /DOUTDIR=dist packaging/windows/easy2fa.nsi  # -> Windows setup.exe

# 旧的多架构二进制收集脚本（输出普通可执行文件到 dist/）
./scripts/build-release.sh
```

### 安装包说明

| 平台 | 产物 | 安装 / 使用方式 |
| --- | --- | --- |
| Android | `easy2fa-<ver>-android.apk` | 直接侧载安装。默认以 Android debug 密钥签名；在仓库配置 `ANDROID_KEYSTORE_PATH`（base64）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 后改用正式密钥 |
| iOS | `easy2fa-<ver>-ios-unsigned.ipa` / `easy2fa-<ver>-ios.ipa` | 未签名 IPA 内含完整 `easy2fa.app`，需用 Xcode / Sideloadly / AltStore 以开发者证书重签；配置 `IOS_CERT_P12_BASE64`、`IOS_CERT_PASSWORD`、`IOS_PROVISIONING_PROFILE_BASE64`、`IOS_TEAM_ID` 后 Release 流程直接产出已签名 IPA |
| macOS | `easy2fa-<ver>-macos-arm64.dmg` / `-macos-x86_64.dmg` | 挂载 DMG 后将 `easy2fa.app` 拖入 Applications（ad-hoc 签名，未做 Apple 公证） |
| Linux | `easy2fa_<ver>_amd64.deb` | `sudo apt install ./easy2fa_<ver>_amd64.deb`；另提供 x86_64 / aarch64 静态 CLI tar.gz |
| Windows | `easy2fa-<ver>-windows-x64-setup.exe` | NSIS 安装向导，安装 CLI + GUI、开始菜单与桌面快捷方式 |

> 鸿蒙（HarmonyOS NEXT）不在当前支持范围内：它不使用 APK，需要基于 DevEco Studio / hvigor 与 ArkTS 或 OpenHarmony NDK 另行开发应用，并由华为开发者证书签名，现有 egui/winit 代码无法直接打包为 `.hap`。

## 测试

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

## 持续集成与发布

- **CI**（`.github/workflows/ci.yml`）：推送到 `main` 或提交 PR 时运行，包括 `cargo fmt --check`、Ubuntu / macOS / Windows 三平台的 `clippy -D warnings` 与 `cargo test --workspace`、Linux musl 静态 CLI 构建，以及 Android APK 与 iOS IPA 的构建和校验。
- **Release**（`.github/workflows/release.yml`）：推送 `v*` 标签时自动构建并发布 GitHub Release，产物为各平台安装包：Android APK、iOS IPA、macOS DMG（arm64 / x86_64）、Linux DEB、Windows setup.exe，以及 Linux musl 静态 CLI tar.gz。
- 也可在 GitHub 的 Actions 页面手动触发上述工作流。
