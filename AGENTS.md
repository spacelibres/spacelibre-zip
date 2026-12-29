# SpaceLibre ZIP 编译规则

## 编译完成必须清理

- 在仓库根目录执行 `cargo latest verify` 完成发布前的测试和构建。只构建时执行 `cargo latest`。只检查或只测试时执行 `cargo latest check` 或 `cargo latest test`。
- 每轮本地产品构建只保留一套最新成功的结果，即 `target/release/spacelibre-zip` 和 `target/release/spacelibre-zip-mcp`。Windows 文件名带 `.exe`。不按日期、提交号或版本号留本地副本。单独测试和检查不得替换它们。
- 编译、测试成功或失败后，必须清理本轮依赖、增量缓存、临时二进制、调试符号和打包临时文件。构建器在 `target/.zip-build/work` 中工作，结束后删除该目录。若遇到强制中断，下次调用先恢复未完成的替换并清理残留。上一轮的可用结果必须保留到本轮成功。
- 特殊交叉编译、基准、示例、发布验收或其他工具如需直接调用 Cargo，必须单独分配本轮专用的 `CARGO_TARGET_DIR` 和 `CARGO_BUILD_BUILD_DIR`，并在退出时清理。临时日志、下载和解包验证也放入本轮专用目录，不能长期堆在 `target` 下。构建器自身的编译产物用 `cargo clean --manifest-path tools/build/Cargo.toml` 在验收结束后清除。
- 同一工作区不得并行发布两套结果。清理前核对目录归属，禁止整目录清空本地 `target`、跟随符号链接、操作其他工作区或清理仍被使用的文件。保护源码、用户数据、测试样本、安装目录以及正式的 GitHub Releases 和官网发布历史。
- GitHub 托管构建机在上传产物后清理，失败时也执行清理。任务间传递的临时产物只保留一天。正式发布的包、签名和增量更新不受此限制。
- 完成前检查上一轮工作目录已移除、最终文件与本次任务相符，遇到清理失败时明确报告残留位置。
