# 模型包与 GLB 2.0

从 0.1.64 起，打开单个 GLB 可查看文件列表。能解码的静态三角网格会自动进入预览。拖动旋转、滚轮缩放、双击重置。选择「查看文件」后可勾选部分资源提取。所有计算都在本机完成，无需外部渲染器。

## 解包结果

| 可能出现的文件 | 内容 |
|---|---|
| `scene.json` | 原始 JSON 块，保留填充与声明 |
| `buffer.bin` | 内嵌 BIN 按声明长度截取，不包含尾部对齐填充 |
| `scene.gltf` | 将首个内嵌缓冲区指向同目录的 buffer.bin。依赖外部图片、缓冲区时不生成，不自动下载关联文件 |
| `images/0.png` 等 | 根据图片 bufferView 取出的原始字节。扩展名按声明的 MIME 类型决定，未知类型用 bin。无图像转码 |
| `draco/0-0.drc` | 对应网格及图元的原始 Draco 数据，含义见 [KHR_draco_mesh_compression](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_draco_mesh_compression) |
| `geometry.obj` | 可选。将静态放置变换应用到解码后的顶点和面。只包含 v 和 f，不含材质、动画、骨骼变形和贴图坐标 |
| `chunks/` | 可选的未知扩展块，文件名由序号和类型生成 |

预览使用深度缓冲和主题色光照。适用于检查几何轮廓，不还原原版材质。原始场景保留压缩扩展，OBJ 才是展开后的静态几何。VRM 以 GLB 容器读取，不求解角色表情或姿态。支持三角形、三角带和三角扇。单个输入最多 128 MiB，JSON 最多 4 MiB，导入限制 75 万顶点、50 万个三角形。超过几何预算的模型可尝试提取其原始资源。输入中引用的 URI 可能由其他软件访问，打开导出的场景前应确认资源来源。

## 其他容器

3MF、KMZ、USDZ、ZAE、IFCZIP、FCStd、3DXML、3TZ、SLPK 以 ZIP 成员方式访问，支持选择提取，沿用路径检查和链接拒绝策略。3MF 和 KMZ 原有 ZIP 别名现在有单独的只读查询入口。清单增加的是包类型，不增加压缩算法数量。Unity 的 .unitypackage 使用 tar.gz 读取，保留原始成员和路径映射文件。不会运行项目脚本或自动重建 Unity 工程。

不校验 USDZ 对齐规则、IFC 语义、场景索引或 CAD 拓扑。非 ZIP 变体、特定加密方式可能无法打开。ZIP 测试核对成员读取，不保证模型软件能载入。GLB 测试检查容器、可提取资源范围和读出长度，不等同于 [glTF-Validator](https://github.com/KhronosGroup/glTF-Validator) 合规认证。

## 复验

[测试源码](../tests/models.rs) 覆盖平移、选择性提取、错误长度、异常索引、外部引用和 9 类模型包的合成 ZIP。外部样本来自 [Khronos 样本库](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models)，未经再分发。将以下文件放在同一目录，设置环境变量 GLB_SAMPLES 后运行 `cargo test --release --locked --test models -- --include-ignored --nocapture`。

| 输入 | 来源 | 实测顶点 / 三角形 |
|---|---|---|
| Box.glb | Box/glTF-Binary | 24 / 12 |
| Box.gltf、Box.bin | Box/glTF-Draco，测试仅将两块封装为 GLB | 24 / 12 |
| BoxTextured.glb | BoxTextured/glTF-Binary | 24 / 12 |
| Duck.glb | Duck/glTF-Binary，另提取了 images/0.png | 2399 / 4212 |
| CesiumMilkTruck.glb | CesiumMilkTruck/glTF-Binary | 4823 / 3624 |
| Avocado.glb | Avocado/glTF-Binary | 406 / 682 |
| Meshopt-EXT.gltf、Meshopt-EXT.bin | BrainStem/glTF-Meshopt-EXT 的 BrainStem.gltf 和 BrainStem.bin 改名，封装为 GLB | 34084 / 61666 |

EXT_meshopt_compression 样本的指数滤波会造成浮点边界舍入。导入时保留结构检查，浮点极值相对容差设为 0.0001。没有将该结果外推到 KHR_meshopt_compression、所有 Draco 编码器或所有模型包。

## 第三方模型包样本

将下列原始 Git blob 保存到 GLB_SAMPLES 目录，文件名取路径最后一段。测试先完整解包，再把指定成员的 SHA-256 与 Windows bsdtar 独立导出的结果比对。以下五份均一致，嵌套 USDZ 只取出内层包。

| GitHub 仓库及路径 | Git blob | 条目数 | 对比的成员 |
|---|---|---:|---|
| 3MFConsortium/3mf-samples · examples/beam lattice/pyramid.3mf | 28ea966fadd0ba96662f795aa70cda5bcbb5a262 | 3 | 3D/3dmodel.model |
| 3MFConsortium/lib3mf · SDK/Examples/Files/Helix.3mf | 3404cf99a4e33b5c89ef841893e3413722c19d95 | 5 | 3D/3dmodel.model |
| PixarAnimationStudios/OpenUSD · pxr/bin/usdfixbrokenpixarschemas/testenv/testUsdzMaterialBindingAPI/baseline/backup.usdz | ae784356d5e86746497bcdebd0f6169d1e1fa1b8 | 1 | anchored_refs.usdz |
| IfcOpenShell/IfcOpenShell · src/bonsai/test/files/basic.ifczip | f10a42a71708032f204b19a9e61b695992808144 | 1 | export.ifc |
| FreeCAD/FreeCAD · data/examples/EngineBlock.FCStd | baae50e63e08adc927498353a14e012efa3e9b41 | 161 | Document.xml |
