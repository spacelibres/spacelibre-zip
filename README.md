# spacelibre ZIP

[![Desktop](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml/badge.svg)](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml)

面向 Windows、macOS 和 Linux 的原生桌面压缩工具。应用、界面和压缩处理使用 Rust 编写，使用 eframe / egui 绘制界面。使用时无需安装 7-Zip、WinRAR 或 WebView。

**简体中文 · 繁體中文 · English · 日本語**

## 快速使用

- 拖入一个支持的压缩包，或按 Ctrl+O（macOS 使用 ⌘O）。也可以把文件路径作为启动参数。
- 单击文件夹进入目录，单击文件或勾选复选框进行多选。按 Ctrl+F 搜索整个压缩包，Ctrl+A 选择当前列表。点击路径返回根目录。
- 点击「全部解压」或「解压选中项」，再选择目标位置。程序会新建同名子文件夹，遇到重名自动编号。点击「测试压缩包」可读取并检查内容，无需解压到磁盘。
- 新建 ZIP 可按 Ctrl+N，或直接拖入普通文件和文件夹。可选仅存储、快速、标准或极限模式，也可用 AES-256 加密文件内容。ZIP 文件名仍然可见。请选择尚不存在的输出文件名。
- 在窗口右上角切换语言和主题。偏好和最近 16 条路径保存在系统配置目录下的 `spacelibre-zip/settings.json`，可以清空历史记录。密码不会写入此文件。

| 格式 | 浏览、测试、解压 | 创建 |
| --- | --- | --- |
| ZIP | 支持 | 支持 |
| 7Z、单卷 RAR | 支持 | — |
| TAR、TAR.GZ、TGZ | 支持 | — |

支持范围受各解码器和压缩算法限制。当前版本不支持分卷、修改已有压缩包或系统右键菜单集成。测试会读取文件并执行格式提供的校验，普通 TAR 没有文件内容校验和。解压保留目录结构，不还原所有权、时间戳和执行权限。

## 构建

安装 Rust stable 和对应平台的原生构建工具。Windows 使用 MSVC 和 Windows SDK，macOS 使用 Xcode Command Line Tools。Linux 使用 X11 或 Wayland，文件选择器需要桌面门户。Debian / Ubuntu 可安装 `build-essential pkg-config libxkbcommon-dev libwayland-dev libgl1-mesa-dev libx11-dev xdg-desktop-portal fonts-noto-cjk`，并启用匹配的桌面门户后端。中文和日文使用系统字体。

```sh
cargo test --locked
cargo build --release --locked
cargo run --release --locked -- example.zip
```

构建结果在 `target/release/spacelibre-zip`，Windows 文件名以 `.exe` 结尾。也可以从 [Desktop 工作流](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml)下载成功构建的二进制产物。Unix 平台解包后如有需要，执行 `chmod +x spacelibre-zip`。构建产物未经代码签名。

## 实现与限制

- `src/archive.rs` 提供读写和校验。ZIP 使用 zip，7Z 使用 sevenz-rust2，RAR 使用 rars，TAR 系列使用 tar 和 flate2。
- 每个任务最多处理 200,000 个条目和 64 GiB 声明的未压缩数据。程序检查可移植相对路径，拒绝不安全路径、大小写重名和不支持的链接。解压先写入临时目录，完成后再移动到目标位置。大文件处理可取消，部分解码阶段可能延迟响应。
- `src/i18n.rs` 集中管理四种语言。底层错误详情和系统原生对话框可能使用不同语言。
- `assets/` 中的标志与色板来自 [spacelibre VI](https://github.com/spacelibres/vi/tree/b9d766e3eb4dd8cef87d97f5792703ecab24a2b2/skills/spacelibre-vi/assets)。界面使用六套浅色主题，全彩标志的星球与轨道分别使用辅助色和主色。修改样式后可用 `cargo run --features preview` 配合 `EFRAME_SCREENSHOT_TO` 指定 PNG 路径完成本地截图检查。

## English

A native Rust desktop archive manager for Windows, macOS and Linux. Drop one archive to browse, test or extract it. Drop regular files or directories to create a ZIP. The UI supports English, Simplified Chinese, Traditional Chinese and Japanese. Choose a language in the top-right menu. ZIP writing supports optional AES-256 encryption. 7Z, single-volume RAR, TAR and TAR.GZ/TGZ are read-only. Run `cargo build --release --locked` with stable Rust. See the [CI builds](https://github.com/spacelibres/spacelibre-zip/actions) for platform artifacts.

## License

Code licensed under [MIT](LICENSE). The spacelibre name and logos identify the project. See the linked VI source for brand assets.
