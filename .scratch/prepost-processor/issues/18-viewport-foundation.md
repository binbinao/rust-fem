# 18: Classic CAE 3D 视口：网格渲染、相机与拾取基础

**What to build:** 打开带 Mesh 的 Analysis Case 后，用户可以在 Classic CAE 中央视口中通过 egui_wgpu/wgpu 查看 3D/2D 网格表面，使用 orbit/pan/zoom/fit view 导航，并拾取物理组面或节点以产生选择/高亮事件，供后续 Model 与 Results 工作流使用。

**Blocked by:** 17 — GUI 工作区、Classic CAE 外壳与 Analysis Case 打开/保存/Material 编辑

**Status:** ready-for-agent

验收标准：

- [ ] `viewport` 深模块通过 `egui_wgpu::CallbackTrait` 在同一 RenderPass 内 `draw_indexed` 渲染 Mesh 表面（3D Tet4 外边界三角面、2D 域单元三角化）；窄接口只暴露场景设置、视口交互事件与清除/聚焦选择等能力，隐藏 wgpu 细节。
- [ ] 支持 3D 旋转/平移/缩放/适配视图；2D 网格进入时自动适配 XY 包围盒并默认顶视，交互与 3D 一致。
- [ ] 网格替换时按参考（未变形）表面三角化一次性构建 CPU BVH（parry3d TriMesh 语义）；模型阶段支持边界单元/面拾取映射到物理组、节点拾取（显示 0-based 节点索引）与选择高亮；拾取事件回传 `AppState` 选择状态。
- [ ] 视口不直接修改 `ProjectState`；所有状态变更经 `AppState` 命令，后台/渲染线程不跨线程调用 egui；Mesh 保持只读。
- [ ] 纯投影、相机、拾取数学函数有确定单元测试（无 GPU）；至少提供一个 opt-in 的 wgpu/视觉冒烟或快照入口验证基本渲染不崩溃，默认 `cargo test --workspace` 不依赖 GPU。
- [ ] 无新 `MULTI_DRAW_INDIRECT`、LOD、视锥裁剪或 GPU ID-buffer 依赖；不崩溃、不 panic；fmt/clippy/test 通过。
