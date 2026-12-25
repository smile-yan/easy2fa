# easy2fa

[![CI](https://github.com/smile-yan/easy2fa/actions/workflows/ci.yml/badge.svg)](https://github.com/smile-yan/easy2fa/actions/workflows/ci.yml)
[![Release](https://github.com/smile-yan/easy2fa/actions/workflows/release.yml/badge.svg)](https://github.com/smile-yan/easy2fa/actions/workflows/release.yml)

用 Rust 编写的跨平台双因素认证（2FA）工具：一个纯 Rust 核心库、一个命令行 + 终端交互界面、一个基于 **Tauri 2** 的桌面图形界面（macOS / Linux / Windows），以及一套共享核心、面向 Android / iOS 的 egui 移动端外壳。

## 平台支持

| 平台 | CLI (`easy2fa`) | 图形界面 | 渲染 / 运行时 |
| --- | --- | --- | --- |
| macOS (arm64 / x86_64) | ✅ | ✅ `easy2fa-desktop` | Tauri 2 · 系统 WKWebView |
| Linux (x86_64, glibc) | ✅ | ✅ `easy2fa-desktop` | Tauri 2 · WebKitGTK 4.1 |
| Linux (x86_64 / aarch64, musl 静态) | ✅ | — | 静态链接 CLI |
| Windows (x86_64) | ✅ | ✅ `easy2fa-desktop` | Tauri 2 · WebView2 |
| Android (arm64-v8a / armeabi-v7a / x86_64) | — | ✅ `easy2fa-app` | egui / eframe · Vulkan / GLES (wgpu) |
| iOS (arm64) | — | ✅ `easy2fa-app` | egui / eframe · Metal (wgpu) |

所有端共享同一份 `easy2fa-core` 与本地保管库文件格式，保管库可在桌面、移动端与 CLI 之间直接复制使用。核心库不依赖任何操作系统 API，已验证可在 `aarch64-apple-ios`、`wasm32-wasip1` 等目标上编译。

## 功能

- **算法**：RFC 4226 HOTP、RFC 6238 TOTP（SHA-1 / SHA-256 / SHA-512）、Steam Guard 5 位码
- **账号管理**：`otpauth://` 与 `steam://` URI 导入/导出、批量导入、手动表单录入、按 issuer/label/类型检索
- **扫一扫**：桌面端与移动端均可用相机扫描二维码添加账号，解码得到的 `otpauth://` / `steam://` 链接会直接写入保管库
  - 桌面端（Tauri）：Add account 弹窗的 **Scan QR** 标签页，支持实时摄像头预览、多摄像头切换、从截图/图片文件识别；macOS 通过 `NSCameraUsageDescription` 与系统授权弹窗请求相机权限
  - 移动端（egui）：主界面 **Scan QR** 按钮打开全屏扫码页，显示相机预览、取景框与动态扫描线；Android 通过 Camera2 NDK + `AImageReader` 运行并按需请求运行时 `CAMERA` 权限，iOS 通过 AVFoundation `AVCaptureVideoDataOutput` 采集
  - 二维码解码（`rqrr`）与账号导入都在 Rust 侧完成，桌面端 WebView 不接触扫描到的密钥
- **本地保管库**：无需设置主密码，首次使用自动创建；明文 JSON 原子写入，Unix 下权限 `0600`
- **桌面界面（Tauri 2）**：
  - 卡片式账号列表，验证码以等宽字体分组展示，带环形倒计时（剩余 10 秒 / 5 秒变色提醒）
  - 点击卡片即复制验证码（HOTP 自动推进计数器并持久化），带 Toast 反馈
  - 侧栏按 TOTP / HOTP / Steam 筛选，顶部实时搜索，`/` 聚焦搜索、`Esc` 关闭弹窗或取消删除
  - "Add account" 支持扫描二维码、粘贴 `otpauth://` / `steam://` 链接批量导入，或手动填写服务名、账号、Base32 密钥、算法、位数、周期/计数器；扫描到无法识别的二维码时在弹窗内提示并继续取景
  - "Backup & restore" 支持导出/复制 URI 列表，并可从 URI 列表或 JSON 备份合并恢复
  - 浅色 / 深色主题一键切换（首次启动跟随系统偏好），窄窗口自动切换为单列布局
- **安全边界**：Tauri 前端（WebView）永远拿不到密钥；Rust 侧只通过命令返回账号元数据与当前验证码，密钥、验证码材料在内存中通过 `zeroize` 擦除；导出明文备份时界面给出显式警告
- **交互体验**：TUI 带实时倒计时、搜索、剪贴板复制；移动端 egui 界面带响应式布局与相机扫码页

## 快速开始

```bash
# 构建 CLI 与桌面端（Tauri 2）
cargo build --release -p easy2fa -p easy2fa-desktop

# 首次使用无需初始化或设置密码，保管库会在需要时自动创建
# （也可显式执行 ./target/release/easy2fa init 创建空保管库）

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

默认保管库位置（桌面端与 CLI 共用同一路径）：

- macOS / Linux：`$XDG_CONFIG_HOME/easy2fa/easy2fa.vault` 或 `~/.config/easy2fa/easy2fa.vault`
- Windows：`%APPDATA%\easy2fa\easy2fa.vault`
- Android：应用私有目录 `internal_data_path()/easy2fa.vault`
- iOS：`~/Library/Application Support/easy2fa/easy2fa.vault`

CLI 可用 `-v/--vault <PATH>` 或 `EASY2FA_VAULT` 覆盖；桌面端读取 `EASY2FA_VAULT`，否则使用上述默认路径。保管库无需密码，打开即用。

TUI 快捷键：`↑/↓` 或 `j/k` 选择，`c` / `Enter` 复制验证码，`/` 搜索，`a` 添加，`d` 删除，`q` 退出。

### 桌面端开发

桌面端前端是 `ui/` 下的纯静态 HTML / CSS / JavaScript，**不需要 Node.js、npm 或打包步骤**；Rust 通过 `tauri-build` 在编译期把 `ui/` 嵌入二进制，运行时由系统 WebView 加载。

```bash
# 方式一：普通 cargo 构建后直接运行
cargo build -p easy2fa-desktop
./target/debug/easy2fa-desktop

# 方式二：Tauri CLI 开发（需要已安装 cargo-tauri 2）
cargo install cargo-tauri --locked   # 仅首次
cargo tauri dev                      # 在 src-tauri 配置下启动桌面窗口
```

修改 `ui/` 下的文件后重新构建（或在 `cargo tauri dev` 下重启）即可生效。Linux 上构建桌面端需要先安装 Tauri 的系统依赖：

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
  libayatana-appindicator3-dev libxdo-dev libssl-dev pkg-config build-essential
```

Tauri 命令集中在 `src-tauri/src/lib.rs`：`snapshot` / `reload_vault` / `add_uris` / `add_manual` / `remove_account` / `copy_code` / `copy_text` / `export_backup` / `import_backup` / `account_uri`，以及扫码相关的 `scan_cameras` / `scan_start` / `scan_stop` / `scan_poll` / `scan_image`。`scan_poll` 返回预览帧（base64 JPEG）与已导入账号名，不向 WebView 返回扫码得到的原始密钥。

## 项目结构

```
crates/
  easy2fa-core/    纯 Rust 核心：OTP 算法、otpauth URI、本地保管库、单元测试
  easy2fa-cli/     clap CLI + ratatui 交互式 TUI
  easy2fa-app/     egui 界面（Android / iOS 移动端入口，含扫码页）
  easy2fa-scan/    扫码共享库：rqrr 二维码解码、图片识别，以及桌面 nokhwa / Android Camera2 NDK / iOS AVFoundation 相机采集
src-tauri/         桌面端 Tauri 2 后端：命令、窗口配置、权限、图标、单元测试
ui/                桌面端前端：index.html / styles.css / app.js / logo.svg（零构建）
assets/icon.svg    应用图标源文件（由 cargo tauri icon 生成各尺寸图标）
mobile/android/    无 Java 代码的 NativeActivity Gradle 工程
packaging/         Windows NSIS 安装脚本
scripts/           桌面多架构与移动端打包脚本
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

# 桌面安装包（先 cargo build --release -p easy2fa -p easy2fa-desktop）
./scripts/package-macos-dmg.sh aarch64-apple-darwin arm64  # -> dist/easy2fa-<version>-macos-arm64.dmg
./scripts/package-linux-deb.sh                             # -> dist/easy2fa_<version>_amd64.deb
makensis /DVERSION=<version> /DOUTDIR=dist packaging/windows/easy2fa.nsi  # -> Windows setup.exe

# 旧的多架构二进制收集脚本（输出普通可执行文件到 dist/）
./scripts/build-release.sh
```

### 安装包说明

| 平台 | 产物 | 安装 / 使用方式 |
| --- | --- | --- |
| Android | `easy2fa-<ver>-android.apk` | 直接侧载安装；已在清单声明 `CAMERA` 权限与可选相机特性，首次点 Scan QR 时在应用内请求授权。默认以 Android debug 密钥签名；在仓库配置 `ANDROID_KEYSTORE_PATH`（base64）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 后改用正式密钥 |
| iOS | `easy2fa-<ver>-ios-unsigned.ipa` / `easy2fa-<ver>-ios.ipa` | 未签名 IPA 内含完整 `easy2fa.app`（Info.plist 含 `NSCameraUsageDescription`），需用 Xcode / Sideloadly / AltStore 以开发者证书重签；配置 `IOS_CERT_P12_BASE64`、`IOS_CERT_PASSWORD`、`IOS_PROVISIONING_PROFILE_BASE64`、`IOS_TEAM_ID` 后 Release 流程直接产出已签名 IPA |
| macOS | `easy2fa-<ver>-macos-arm64.dmg` / `-macos-x86_64.dmg` | 挂载 DMG 后将 `easy2fa.app`（内含 Tauri 桌面端 `easy2fa-desktop` 与图标，Info.plist 含 `NSCameraUsageDescription`）拖入 Applications，附带 `easy2fa` CLI（ad-hoc 签名，未做 Apple 公证）；首次使用相机时系统会请求摄像头权限 |
| Linux | `easy2fa_<ver>_amd64.deb` | `sudo apt install ./easy2fa_<ver>_amd64.deb`；运行时需要 `libwebkit2gtk-4.1-0`、`libgtk-3-0`、`librsvg2-2`（已写入 Depends）；另提供 x86_64 / aarch64 静态 CLI tar.gz |
| Windows | `easy2fa-<ver>-windows-x64-setup.exe` | NSIS 安装向导，安装 CLI + Tauri 桌面端、开始菜单与桌面快捷方式（依赖系统自带的 WebView2 Runtime） |

> 鸿蒙（HarmonyOS NEXT）不在当前支持范围内：它不使用 APK，需要基于 DevEco Studio / hvigor 与 ArkTS 或 OpenHarmony NDK 另行开发应用，并由华为开发者证书签名，现有桌面 / 移动代码无法直接打包为 `.hap`。

## 测试

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

`easy2fa-scan` 包含基于生成的二维码图片测试的解码/旋转/预览编码单元测试；`easy2fa-desktop` 后端包含针对保管库快照、手动添加、二维码载荷导入与损坏保管库错误路径的单元测试；前端界面是零依赖静态资源，可直接在浏览器中用模拟数据预览。Linux 上构建 `easy2fa-scan` 需要 `clang` 与 `libclang-dev`（`nokhwa` 的 V4L2 绑定使用）。

## 持续集成与发布

- **CI**（`.github/workflows/ci.yml`）：推送到 `main` 或提交 PR 时运行，包括 `cargo fmt --check`、Ubuntu / macOS / Windows 三平台的 `clippy -D warnings` 与 `cargo test --workspace`（含 Tauri 桌面端）、Linux musl 静态 CLI 构建，以及 Android APK 与 iOS IPA 的构建和校验。
- **Release**（`.github/workflows/release.yml`）：推送 `v*` 标签时自动构建并发布 GitHub Release，产物为各平台安装包：Android APK、iOS IPA、macOS DMG（arm64 / x86_64，Tauri 桌面端）、Linux DEB（Tauri 桌面端 + CLI）、Windows setup.exe（Tauri 桌面端 + CLI），以及 Linux musl 静态 CLI tar.gz。
- 也可在 GitHub 的 Actions 页面手动触发上述工作流。
