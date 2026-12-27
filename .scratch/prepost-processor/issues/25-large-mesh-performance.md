# 25: 大网格性能与后台准备（100k 域单元目标）

**What to build:** 大规模网格（首版目标 100,000 域单元）在加载、旋转/平移/缩放、结果字段/缩放切换与节点拾取时保持可交互；网格解析与视图准备在后台执行并显示阶段文本，GPU 缓冲超阈值自动分块，超大/分配失败给非阻塞警告或可恢复错误，并能在目标硬件上通过性能验收基准。

**Blocked by:**
- 19 — 通过 Gmsh 导入 `.msh` 并持久化到项目
- 23 — Results 云图与变形显示（字段、缩放、色标、报告、完整性守卫）
- 24 — 节点探针与 Max/Min 极值节点定位

**Status:** resolved

验收标准：

- [ ] `.msh` 解析与视图准备（3D 外表面/2D 域三角化、结果字段缓存、参考几何 BVH）在后台 `jobs` 中执行，UI 显示不确定进度与阶段文本（如 `Loading mesh…`、`Building picking index…`），不伪造百分比；本地 mesh 准备不新增取消语义；CPU 准备完成后再在渲染线程上传 GPU 缓冲。
- [ ] GPU 数据采用节点索引顶点缓冲 + 独立标量/位移缓冲；单缓冲超过保守 64 MiB 时分块为多 buffer 并多次 `draw_indexed`（不依赖 `MULTI_DRAW_INDIRECT`）；创建/上传前检查所需尺寸与设备 limits；超限或分配失败返回结构化错误诊断并保留原场景，不 panic、不静默丢数据。
- [ ] 软警告阈值：超过 500,000 域单元或估算 GPU 数据超过 128 MiB 时产生非阻塞 `Large mesh` 警告诊断，允许继续渲染；不设任意硬上限（设备/分配上限除外）。
- [ ] BVH 仍在 Mesh 替换时按参考表面一次性构建，字段切换/变形缩放/deformed 开关不重建；Results 节点拾取保持屏幕空间最近节点扫描；不新增 LOD、视锥裁剪、单元隐藏、网格简化、分块流式加载或异步着色器编译优化。
- [ ] 在 Apple M1 Pro 32 GB / macOS 27 arm64 上用合成 100,000 域单元网格执行本地/release 基准：旋转/平移/缩放 60 fps 目标（最低 ≥30 fps）、字段切换/缩放变更 ≤100 ms、节点拾取 ≤50 ms、BVH 构建 ≤500 ms；基准作为显式 local/release 运行项记录，不进入默认 `cargo test --workspace`。
- [ ] 默认 L1/L2 测试继续不依赖 GPU/Gmsh；后台准备/状态机有真实线程 L1 测试；软警告、分块与超限错误路径有纯逻辑测试；实现不逐帧分配内存、不阻塞 UI 线程。

## Benchmark record

- Hardware/environment: Apple M1 Pro, 32 GB RAM, arm64, macOS 27.3 (Build 26C62).
- Synthetic mesh: `structured_quad(316, 317)` → 100,172 domain cells, 100,806 nodes, 200,344 triangles; 2D result over all nodes.
- Explicit local/release command (not part of default `cargo test --workspace`):
  `cargo test -p rust-fem-gui --release --offline large_mesh_benchmark -- --ignored --nocapture`
- Release measurements:
  - View preparation + reference BVH build (`prep_ms`): 72.31 ms (target ≤500 ms)
  - Background result cache preparation (`cache_ms`): 1.32 ms
  - Field switch (`field_switch_ms`): 0.000 ms (target ≤100 ms)
  - Deformation scale change (`scale_ms`): 0.000 ms (target ≤100 ms)
  - Results node pick (`pick_ms`, 20-run average): 0.842 ms (target ≤50 ms)
  - Orbit/pan/zoom render loop at 1280×800 (`fps`, 30 frames): 1110.7 fps (target 60 fps, minimum ≥30 fps)
- Opt-in GPU buffer-path tests (also ignored by default):
  - `viewport_gpu_draws_mesh_offscreen`
  - `viewport_gpu_chunked_and_packed_paths_offscreen` (packed vertex batches, index-chunk `draw_indexed`, and preserved scene after failed sync)
