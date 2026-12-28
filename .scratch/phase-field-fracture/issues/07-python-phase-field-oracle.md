# 07: 独立 Python Phase-Field Cross-Oracle

**What to build:** 扩展独立 Python oracle，使 Phase-Field Fracture 的最终结果由另一套独立实现交叉验证：Python 侧独立装配小型 2D Quad4 AT2 相场模型，完成体积-偏量能量拆分、历史场、交错求解与边界/初始裂纹处理，并与 Rust API/CLI 的最终位移、伤害与反力在显式容差内比较；现有线性与 Phase 2 oracle 检查保持通过。

**Blocked by:** 04 — Phase-Field 自适应载荷步、cutback 与状态回滚

**Status:** ready-for-agent

验收标准：

- [ ] `scripts/oracle/verify_oracle.py` 可独立运行 Phase-Field 参考实现，不调用 Rust 内部材料/相场私有模块；测试使用已提交网格或脚本临时生成的最小 Q4 网格。
- [ ] Python 与 Rust 结果对显式容差比较：至少覆盖最终 `u_full`、`nodal_damage`、反力/反力总和与载荷步/最大伤害一致性；比较失败时脚本非零退出并打印差异。
- [ ] 独立参考至少覆盖一个含初始裂纹的 2D Q4 案例或等效的解析/非裂纹案例，并验证压缩不产生虚假损伤与卸载不愈合（可在材料点/求解层验证）。
- [ ] 线性 Q4/Tri3 与 Phase 2 J2/Neo-Hookean oracle 检查全部回归通过；oracle 运行命令与预期行为写入文档（由示例/文档任务完成）。
- [ ] 测试默认不依赖 GPU/Gmsh；Python 依赖仍通过 `uv run --no-project --with numpy --with scipy` 获取。
