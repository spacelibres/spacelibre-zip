# 版本记录

## 0.1.21

- 新增 MacBinary 封装读取、MacBinary III 单文件写入，以及 .sit.bin 中经典 StuffIt、SIT5 的直接读取。单独打开 MacBinary 时资源分支另存为 .rsrc。

## 0.1.20

- 经典 StuffIt 增加 RLE90 读写，按实际大小选择存储、RLE90 或 Huffman。增加连续布局的 SIT5 Arsenic 读取。

## 0.1.19

- 增加 ZPAQ 日志归档最新快照恢复及增量写入，校验数据块、片段散列、索引引用和事务边界。新增上游 LZ77 子集的安全解码。

## 0.1.18

- PNA 增加原生分卷读写，可从任意卷打开。普通归档和固实归档均可选择原生分卷或通用数字分片。

## 0.1.17

- 修复 Windows 主机交叉检查非 Windows 目标时误编译图标资源的问题。macOS 同包提供 Intel 和 Apple Silicon 架构。收录 0.1.16 与 360 压缩的同机测试数据。

## 0.1.16

- FAT12 软盘镜像增加写入。支持带 FAT12 文件系统的 Atari MSA 和 ImageDisk IMD 读写，拒绝不完整的磁道和报告数据错误的扇区。

## 0.1.15

- 新增经典 StuffIt 存储与 Huffman 写入，支持经典归档及部分 StuffIt 5 归档读取。将非空资源分支另存为 .rsrc 文件。

## 0.1.14

- 增加标准 ZPAQ 流式读写，覆盖指定单 CM 模型和无模型存储块。日志归档、其他模型和后处理程序暂不支持。

## 0.1.13

- PNA 增加固实 Deflate 写入和四种固实数据流读取。桌面端与 MCP 均可选固实模式，并可选择性提取或数字分片。格式计数不变。

## 0.1.12

- 新增 PNA 0.0 普通文件与目录的 Rust 读写。写入 Deflate，可读取 Store、Deflate、Zstandard、XZ，检查分块 CRC32。支持通用数字分片，不支持原生跨卷、固实、链接或加密 PNA。

## 0.1.11

- 新增独立的 Rust stdio MCP 服务，支持格式查询、目录分页、完整性测试、压缩分卷与选择性提取。默认只读，限定工作目录。
- 随三平台构建提供 spacelibre-zip Skill 和接入说明，增加真实进程协议与文件往返测试。

## 0.1.10

- 新增 LZOP、LZF、LZFSE、Bzip3 单文件压缩流以及 8 个 TAR、CPIO 组合。四个编码器都支持数字分卷。
- 增加压缩块大小、内容截断和独立 Bzip3 样本检查。Linux 验证加入 lzop 命令行互读。
- 新增[读写矩阵](docs/formats.tsv)、[开源库来源和许可](docs/codec-sources.tsv)、[候选项目检索记录](docs/README.md)。版本测试核对格式注册表和文档。

## 0.1.9

- ZIP 采用有限并发、分区抽样和按原始顺序写入。ESD 复用 LZMS 编码缓冲区。
- 增加 Windows [同机基准测试](benchmarks/README.md)，包含 32 MiB 和 256 MiB 的四组数据及校验方法。

## 0.1.8

- 支持 ZIP64 原生分卷、跨卷偏移转换、自动升级和强制 64 位目录。加入大于 4 GiB 的独立测试。

## 0.1.7

- 支持 SWM 原生资源分卷和 LZMS 固实 ESD 镜像读写。增加 wimlib 互读验证及第三方源码、许可证说明。

## 0.1.6

- 支持数字分片、原生 RAR 分卷和传统 ZIP 分卷。数字分片附卷数、长度与 SHA-256 清单。

## 0.1.5

- 新增 WIM、SquashFS 和 CramFS 文件及目录读写。
