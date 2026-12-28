# 归档与三维资产格式调研 · 0.1.64

本轮从[既有的 1,897 个 GitHub 候选](github-candidates.tsv)和三维、字体、游戏、科学数据等项目补充调查。[56 个仓库快照](model-codec-sources.tsv)记录仓库地址、GitHub 返回的 SPDX、主语言、归档状态及可定位的提交。快照是调查索引，实际依赖版本以 Cargo.lock 为准。空白或 NOASSERTION 表示需要独立核对。仓库许可不自动覆盖示例模型、商标或第三方编码器。

这是有边界的抽样调查。没有全球所有压缩格式的权威清单。仓库数量、扩展名数量和能解码的算法数量分别统计。下面标记已接入、仅能取出成员、尚需研究。优先看有规范、独立样本、可复现互操作测试和有界 Rust 实现的项目。

## 已接入及实测范围

| 对象 | 代码分析和本次结果 | 未覆盖 |
|---|---|---|
| GLB 2.0、VRM 容器 | 对照 [Khronos GLB](https://github.com/KhronosGroup/glTF/blob/main/specification/2.0/Specification.adoc#glb-file-format-specification) 的文件头、块长度、顺序、BIN 填充，使用固定名称提取。见[样本和结果](model-support.md) | 外部依赖收集、材质渲染、动画、角色语义 |
| Google Draco | [decode.cc](https://github.com/google/draco/blob/main/src/draco/compression/decode.cc) 区分网格和点云。接入 [Baozi](https://github.com/Latias94/baozi) 0.4.0 及 [draco-core](https://github.com/Filyus/draco-rust) 2.5.1 的受限三角网格解码路径。保留原始 DRC，可导出 OBJ | 独立 .drc、点云、Draco 编码、所有预测和量化组合 |
| EXT_meshopt_compression | [顶点解码](https://github.com/zeux/meshoptimizer/blob/master/src/vertexcodec.cpp) 需要顶点数、步幅和编码版本。通过 Rust 导入器解析缓冲视图和过滤器，复验 BrainStem | KHR 变体待独立验收。meshoptimizer 是独立项目 |
| 3MF、KMZ、USDZ、ZAE、IFCZIP、FCStd、3DXML、3TZ、SLPK | 以 ZIP 成员访问。对照 [lib3mf](https://github.com/3MFConsortium/lib3mf/blob/master/Source/Model/Reader/NMR_ModelReader_3MF.cpp)，OPC 关系、XML 模型和纹理引用是容器之上的解析工作 | 写入时的布局、对齐、清单和依赖语义。当前不提供这些专用包的创建 |
| Unity .unitypackage | TAR + Gzip 入口，保留 GUID 目录、asset 和 pathname | 不改名、不导入工程，不等于 UnityFS 资源包 |

## Google 公开项目

| 项目 | 当前可用范围 | 后续独立验收 |
|---|---|---|
| [Brotli](https://github.com/google/brotli/blob/master/c/dec/decode.c) | 已有 br、tar.br、cpio.br 读写。上游流式接口按输入和输出缓冲区推进 | 跨窗口、字典、截断及内存峰值。单独的 br 流不能代替字体还原 |
| [Snappy](https://github.com/google/snappy/blob/main/snappy.cc) | 已有 sz、tar.sz、cpio.sz 读写 | 裸块和 framed 流分开验证，检查校验值、跳过块和输出上限 |
| [Zopfli](https://github.com/google/zopfli/blob/master/src/zopfli/deflate.c) | 新增 [Rust Zopfli](https://github.com/zopfli-rs/zopfli) 0.8.4。Gzip、tar.gz、cpio.gz 的 9 档进行额外编码搜索，输出标准 Gzip。默认仍为 6 档。见[回归测试](../tests/zopfli.rs) | 固定语料比较速度、峰值内存和压缩比。只计作写入策略 |
| [WOFF2](https://github.com/google/woff2/blob/master/src/woff2_dec.cc) | 待实现。Brotli 解压后仍要重建 glyf、loca、hmtx 等表 | 先验收静态单字体，再验收集合、可变字体、校验和及授权边界 |
| [Brunsli](https://github.com/google/brunsli/blob/master/c/dec/brunsli_decode.cc) | 待实现。需重建 JPEG 扫描、量化表和元数据 | 原 JPEG 按字节还原，分别验证渐进式与基线图像 |
| [Guetzli](https://github.com/google/guetzli/blob/master/guetzli/processor.cc)、[Jpegli](https://github.com/google/jpegli/blob/main/lib/jpegli/decode.cc) | JPEG 编码优化或编解码器，不能当作新增的独立归档格式。Guetzli 仓库已归档 | 仅考虑独立的图像优化功能，禁止默认对归档输入做有损转换 |
| [Pik](https://github.com/google/pik)、[Wuffs](https://github.com/google/wuffs) | 前者作为历史参考，后者是解码工具链。均未直接纳入内核 | 评估 JPEG XL 时另查现行规范与 libjxl 样本 |

## 下一批验证顺序

1. **模型交换和纹理**。先做独立 DRC、GLTF 本地资源集合、KTX2、Basis Universal。使用 [KTX-Software](https://github.com/KhronosGroup/KTX-Software) 与 [basis_universal](https://github.com/BinomialLLC/basis_universal) 生成独立的多级纹理样本，验收层、面、块、转码和内存上限。外部依赖解析限定在用户选择的目录。
2. **点云与地理场景**。对照 [laz-rs](https://github.com/laz-rs/laz-rs) 的块索引和顺序解码入口，先做 LAZ→LAS，覆盖比例、偏移、点字段、VLR 和尾部变长数据。3TZ 的索引、[3D Tiles](https://github.com/CesiumGS/3d-tiles) 的 B3DM、I3DM、PNTS、CMPT 及 [I3S](https://github.com/Esri/i3s-spec) 的节点和几何分别测试。
3. **工程和游戏资源**。USDZ 内部的 USDA、USDC 需要 [OpenUSD](https://github.com/PixarAnimationStudios/OpenUSD) 的场景合成语义。Alembic 需区分 Ogawa 和 HDF5。对 UnityFS、Valve VPK、MPQ、Unreal Pak 先处理公开、未加密的样本。参考 [ValveResourceFormat](https://github.com/ValveResourceFormat/ValveResourceFormat) 将 VPK 目录提取和内部资源块类型解析分开验收。
4. **科学数据、字体和历史归档**。分别建立 HDF5、NetCDF、Zarr、Parquet、OpenVDB、OpenEXR、WOFF2、ZIM、StuffIt X 等只读样本组。科学数据保留维度、数据类型和元数据，按块读取，不无条件展开整个数据集。参考 [libarchive](https://github.com/libarchive/libarchive)、[XADMaster](https://github.com/MacPaw/XADMaster)、[ancient](https://github.com/temisu/ancient) 交叉核对历史变体。

每项合入前至少要有基准输入、独立输出、损坏与截断测试、路径和资源限制、选择性提取、取消和清理测试。写入需第三方工具重新读取。没有通过验证的能力不填入可用列表。
