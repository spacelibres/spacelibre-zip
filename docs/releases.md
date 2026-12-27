# GitHub 版本与下载

[最新版](https://github.com/spacelibres/spacelibre-zip/releases/latest)用于日常下载。[历史版本](https://github.com/spacelibres/spacelibre-zip/releases)按标签区分。首次补发从 v0.1.48 开始。v0.1.51 起每次推送 main 都会触发[构建与发布](../.github/workflows/desktop.yml)。

v0.1.54 已取消。自 v0.1.55 起，每个版本页面列出变更、三个[离线安装包](install.md)、三个便携包、启动文件、SHA-256 清单、提交和测试记录。Windows x64 与 Linux x64 对应 Intel 或 AMD 64 位处理器。macOS Universal 包含 arm64 与 x86_64 两种架构。每个 ZIP 内有桌面应用、MCP、Skill、版本和许可文件。下载开发源码可使用 GitHub 的 Source code 链接。历史版本请核对同页的校验清单，避免混用不同版本。

## 发布步骤

1. 每个可独立验收的提交递增 Cargo.toml 补丁版本，同步 Cargo.lock、CHANGELOG.md 和功能说明。推送前跑本地发布版测试与互读。
2. Desktop 工作流验证 Windows、Linux 和 macOS 后才允许发布。拉取请求、标签推送和手动测试没有发布权限。macOS 默认在 Intel 主机上测试，另行交叉编译并检查通用二进制文件的两种架构。
3. [Rust 发布工具](../tools/release/src/main.rs)读取该次运行的 main 提交和变更说明，核对三个产物的来源、摘要、包内程序、VERSION 版本标记、文档和许可。安装包只使用该提交的 GitHub Actions 成品，包含逐字节相同的便携 ZIP。macOS 保留原有双架构可执行文件，打包时检查 Unix 执行权限。
4. 创建带注释的 `vX.Y.Z` 标签并上传至草稿。用 ZIP_CHANNEL_ED25519 签署 SHA256SUMS.txt。核对八个附件的名称、状态和 GitHub 返回的 SHA-256，再公开发行。已有版本和标签不可覆盖。补发旧版时保留较高版本的 Latest 标记。
5. 在 Releases 查看本版下载表，核对最新版本、提交和下载文件。若构建失败，不把失败的提交标记为可下载。若中途上传失败，先核对已有资产，重新运行失败的发布任务。已上传的同名文件必须校验一致。

[官网镜像](../tools/site/README.md)只在发布签名与全部文件通过验证后切换。私钥仅提交给 GitHub Actions 的仓库机密，仓库根目录的 release.pub 是 32 字节原始 Ed25519 公钥。只有正式发布任务需要签名密钥，本地预览不生成签名。

## 手工核对

从已签出的仓库根目录执行以下命令，将 RUN_ID 替换成 main 推送对应的 Desktop 运行编号。默认仅校验并在 `target/releases` 生成预览。工具使用 Git、GitHub CLI 和当前账号的仓库权限。

```sh
cargo test --locked --manifest-path tools/release/Cargo.toml
cargo run --locked --manifest-path tools/release/Cargo.toml -- RUN_ID
```

只有执行已授权的补发或恢复时才在最后追加 `--publish`。如果版本或摘要冲突，保留现有发布并查明原因，在新的补丁版本修正。
