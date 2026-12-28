# 06: 独立 Python 非线性 cross-oracle

**What to build:** 扩展现有独立 Python cross-oracle，使用 `numpy`/`scipy` 从零实现 J2 线性各向同性硬化单轴循环参考与 Neo-Hookean 单轴参考，并与 Rust 的公共 API/CLI 结果进行独立数值交叉验证；原有线性 cross-oracle 保持通过且命令可复现。

**Blocked by:** 03 — 自适应载荷步、cutback 状态回滚与失败诊断；05 — Neo-Hookean 有限应变求解与 CLI

**Status:** ready-for-agent

验收标准：

- [ ] 现有独立 Python oracle 脚本扩展为覆盖 Phase 2 非线性验证，不依赖 Rust 私有实现或内部数据结构；使用 `uv run --no-project --with numpy --with scipy python ...` 可运行。
- [ ] Python 参考独立实现 J2 返回映射/线性各向同性硬化循环加载（加载、卸载、再加载）与 Neo-Hookean 单轴解析参考，并与 Rust 输出在明确容差内交叉比较；不匹配时脚本失败（非零退出）。
- [ ] 覆盖至少 J2 单轴循环与 Neo-Hookean 单轴；沿用现有脚本的 `.msh` 独立解析/线性 FEM 回归，使原有线性 oracle 断言继续通过。
- [ ] oracle 运行命令与预期行为在示例或 README 文档中可查；不引入默认测试对 GPU/Gmsh 的依赖。
