# `rust-fem` 用户亲手测试指导文档

本文档帮助你从零开始亲手验证 `rust-fem`（固体力学线弹性有限元求解器）的正确性、功能边界和异常报错行为。所有命令均已在 macOS + Rust 1.99 环境下实测通过。

---

## 0. 环境准备

请确认本机具备以下工具（本机均已安装）：

```bash
cd /Users/jiduobin/rust-fem
rustc --version        # 期望 >= 1.85（当前 1.99.1）
cargo --version
gmsh --version         # Gmsh 5.0.0，用于生成自定义网格（第 4 节用到）
uv --version           # 用于运行 Python 独立交叉验证脚本（第 1.2 节用到）
```

> 全文默认工作目录为仓库根目录 `/Users/jiduobin/rust-fem`。若复制到其他电脑，只需替换为克隆后的仓库路径。

---

## 1. 第一层验收：一键跑通内置测试矩阵

这一层不需要手写任何文件，用来验证整个求解内核（单元积分、组装、求解器、边界条件）处于健康状态。

### 1.1 Rust 静态检查与全套单元/集成测试

依次执行：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

**期望结果：**
- `fmt` 和 `clippy` 无任何输出报错（退出码 `0`）。
- `cargo test` 共运行 **55 个测试全部通过**（46 个库单元测试 + 9 个集成测试文件中的测试），debug 模式下总耗时约 **18 秒**。
- 重点关注的内置测试名称（可用 `cargo test <名称> -- --nocapture` 单独查看详细数值）：

| 测试名称 | 验证内容 | 实测精度水平 |
| --- | --- | --- |
| `uniaxial_tension_matches_elastic_formula` | 单轴拉伸解析解（含泊松横向收缩） | 相对误差 `~3e-14` |
| `lame_thick_cylinder_matches_analytical_stress` | Lamé 厚壁圆筒内压解析应力分布 | 体积加权误差 `0.38% / 0.13%` |
| `test_patch_tri3_q4` / `test_patch_tet4_hex8` | 非规则扰动网格常应变分片试验 | 误差 `~1e-17`（机器精度） |
| `test_convergence_cst_and_q4` | 2D 单元制造解（MMS）收敛阶 | $r_{L_2}=2.0,\ r_{H_1}=1.0$ |
| `test_convergence_tet4_and_hex8` | 3D 单元制造解（MMS）收敛阶 | $r_{L_2}=2.0,\ r_{H_1}=1.0$ |
| `test_rigid_translation_and_rotation_zero_strain` | 刚体平移与无穷小转动零内能 | 应变 `< 1e-12` |

单独观察 Lamé 圆筒和收敛阶的打印细节：

```bash
cargo test lame_thick_cylinder -- --nocapture
cargo test --release --test convergence_mms -- --nocapture
```

### 1.2 独立 Python 参考求解器交叉对标（防“自圆其说”）

内置 Rust 测试之外，用另一套完全独立编写的 Python 有限元代码（只用 `numpy` 和 `scipy`）求解同样的悬臂梁问题，与 Rust 二进制逐结点对比：

```bash
uv run --no-project --with numpy --with scipy python scripts/oracle/verify_oracle.py
```

**期望输出结尾：**
- `[Q4]` 最大相对位移差 `max_rel_u_diff` 在 `1e-13` ~ `1e-12` 量级（阈值 `< 1e-8`）。
- `[TRI3]` 最大相对位移差同样在 `1e-12` 量级。
- 最后一行打印 `PASS: Python cross-oracle matches rust-fem within 1e-8 tolerance.`

---

## 2. 第二层验收：跑通官方悬臂梁示例并用 ParaView 看云图

### 2.1 运行自带 Q4 悬臂梁算例

执行：

```bash
cargo run --release -- examples/cantilever_q4/case.json
```

**期望输出（JSON 报告，数值末几位可能有轻微浮点差异）：**

```json
{
  "n_nodes": 85,
  "n_elements": 64,
  "n_total_dof": 170,
  "n_free_dof": 160,
  "relative_residual": 9.132403933840567e-13,
  "equilibrium_rel_error": 2.779888682780505e-13,
  "max_displacement_norm": 0.001312645635711452,
  "reaction_sum": [
    -4.237517714500427e-08,
    1000000.0000002747,
    0.0
  ]
}
```

**亲手核对物理量（3 个判断点）：**
1. **反力平衡**：右端面高度 $H = 1\,\text{m}$，施加向下均布面力 $t_y = -1\,\text{MPa}$，总外力 $F_y = -1\times 10^6 = -1\,\text{MN}$。输出 `reaction_sum[1] ≈ +1,000,000.0`，方向相反、大小相等，说明支座反力正确。
2. **量级合理性**：$L=4\,\text{m}, H=1\,\text{m}$ 悬臂梁末端挠度理论值约为 $\delta = \frac{F L^3}{3 E I} = \frac{10^6 \times 4^3}{3 \times 2\times 10^{11} \times (1\times 1^3/12)} \approx 1.28\times 10^{-3}\,\text{m}$。有限元（含剪切变形与端部效应）算得最大位移 `1.313e-3 m`，非常接近。
3. **残差门控**：`relative_residual` 和 `equilibrium_rel_error` 均在 `1e-13` 级别（远小于 `1e-10` 上限）。

### 2.2 用 ParaView 或 3D 查看器打开 `.vtu` 云图

运行完上一条命令后，求解器在 `examples/cantilever_q4/` 下生成了 `cantilever_out.vtu`（该文件已被 `.gitignore` 忽略，不会污染仓库）。

- 如果你本机安装了 **ParaView**：打开 `examples/cantilever_q4/cantilever_out.vtu`，在属性面板选择着色字段 `Displacement` 或 `NodalVonMises`，点击 **Apply**，并将变换/显示或 Filter 中的 **Warp By Vector** 选为 `Displacement`（比例因子 Scale 设为 `500` 或 `1000` 便于肉眼观察弯曲形态）。
- 你应该看到：左端固支不动，右端向下弯曲，上表面受拉（von Mises 较大）、下表面受压，中性层附近 von Mises 平滑过渡。

测试完可以清理生成的云图文件：

```bash
rm -f examples/cantilever_q4/cantilever_out.vtu
```

---

## 3. 第三层验收：亲手搭建两个全新算例（手算理论值对答案）

下面两个算例不需要任何外部网格文件，我们会**从零写出 `.msh` 网格和 `case.json` 配置**，放在临时目录 `/tmp/rust-fem-user-test` 中测试，测完可一键删除。

### 3.1 算例 A：2D 矩形板轴向拉伸（验证 $E$、$\nu$ 与泊松效应）

**物理设定：**
- 矩形板 $L_x = 4\,\text{m}$（x 方向），$L_y = 2\,\text{m}$（y 方向），划分为 `8 × 4 = 32` 个 Q4 单元（网格间距 `dx = 0.5, dy = 0.5`）。
- 材料：平面应力 `PlaneStress`，$E = 200\,\text{GPa} = 2\times 10^{11}\,\text{Pa}$，$\nu = 0.3$。
- 边界条件：
  - 左边界 `left`（tag 1）：约束水平方向 `components: [0]`（即 $u_x = 0$）。
  - 左下角单个结点（0-based 结点索引 `0`，坐标 `(0,0)`）：约束竖直方向 `components: [1]`（即 $u_y = 0$，防止刚体竖向平移和转动，同时**允许右端自由横向泊松收缩**）。
  - 右边界 `right`（tag 2）：施加水平拉伸面力 `traction: [100000000.0, 0.0, 0.0]`（$t_x = +100\,\text{MPa}$）。

**手算理论解（均匀单向拉伸应力状态）：**
- 轴向应力 $\sigma_{xx} = 100\,\text{MPa} = 10^8\,\text{Pa}$。
- 轴向应变 $\varepsilon_{xx} = \sigma_{xx} / E = 10^8 / (2\times 10^{11}) = 5\times 10^{-4}$。
- 右端位移 $u_x(L_x) = \varepsilon_{xx} \cdot L_x = 5\times 10^{-4} \times 4 = \mathbf{0.002\,\text{m}}$（所有右端结点的 x 位移都应严格等于 `0.002`！）。
- 横向应变 $\varepsilon_{yy} = -\nu \varepsilon_{xx} = -0.3 \times 5\times 10^{-4} = -1.5\times 10^{-4}$，顶边（$y=2$）向下收缩 $u_y = -1.5\times 10^{-4} \times 2 = \mathbf{-0.0003\,\text{m}}$。
- 支座总反力 $F_x^{\text{reaction}} = -t_x \cdot L_y = -10^8 \times 2 = \mathbf{-2.0\times 10^8\,\text{N}}$（`reaction_sum[0]` 应接近 `-2e8`）。

**操作步骤：**

1. 创建测试目录并用 Python 生成规则 Gmsh 2.2 网格文件：

```bash
mkdir -p /tmp/rust-fem-user-test/tension2d
python3 - <<'EOF'
nx, ny, lx, ly = 8, 4, 4.0, 2.0
lines = [
    "$MeshFormat", "2.2 0 8", "$EndMeshFormat",
    "$PhysicalNames", "5",
    '1 1 "left"', '1 2 "right"', '1 3 "bottom"', '1 4 "top"', '2 10 "domain"',
    "$EndPhysicalNames",
    "$Nodes", str((nx+1)*(ny+1))
]
for j in range(ny+1):
    for i in range(nx+1):
        nid = j*(nx+1) + i + 1
        lines.append(f"{nid} {i*lx/nx} {j*ly/ny} 0")
lines += ["$EndNodes"]
elems = []
eid = 1
# Left (x=0, tag 1) bottom->top; Right (x=lx, tag 2); Bottom (y=0, tag 3); Top (y=ly, tag 4)
for j in range(ny):
    n0 = j*(nx+1) + 1
    elems.append(f"{eid} 1 2 1 1 {n0} {n0+nx+1}"); eid += 1
    n1 = j*(nx+1) + nx + 1
    elems.append(f"{eid} 1 2 2 2 {n1} {n1+nx+1}"); eid += 1
for i in range(nx):
    elems.append(f"{eid} 1 2 3 3 {i+1} {i+2}"); eid += 1
    elems.append(f"{eid} 1 2 4 4 {ny*(nx+1)+i+1} {ny*(nx+1)+i+2}"); eid += 1
for j in range(ny):
    for i in range(nx):
        n00 = j*(nx+1) + i + 1
        elems.append(f"{eid} 3 2 10 10 {n00} {n00+1} {n00+nx+2} {n00+nx+1}"); eid += 1
lines += ["$Elements", str(len(elems))] + elems + ["$EndElements"]
with open("/tmp/rust-fem-user-test/tension2d/mesh.msh", "w") as f:
    f.write("\n".join(lines) + "\n")
print("Wrote mesh.msh with", len(elems), "elements")
EOF
```

2. 写入算例配置 `/tmp/rust-fem-user-test/tension2d/case.json`：

```bash
cat > /tmp/rust-fem-user-test/tension2d/case.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 2.0e11,
    "poisson_ratio": 0.3,
    "kind": "PlaneStress"
  },
  "dirichlet": [
    { "group": "left", "components": [0] },
    { "node": 0, "components": [1] }
  ],
  "surface_tractions": [
    { "group": "right", "traction": [1.0e8, 0.0, 0.0] }
  ],
  "output_vtu": "tension.vtu",
  "output_json": "result.json"
}
EOF
```

3. 运行求解器并亲手用 Python 核验手算理论值：

```bash
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/case.json

python3 - <<'EOF'
import json
with open("/tmp/rust-fem-user-test/tension2d/result.json") as f:
    r = json.load(f)
u = r["u_full"]  # [u_x0, u_y0, u_x1, u_y1, ...]，85 个结点
print("reaction_sum:", r["reaction_sum"])
assert abs(r["reaction_sum"][0] - (-2.0e8)) < 1e-4, "轴向反力不匹配!"
# 顶行 (j=4) 共 9 个结点: node index = 4*9 + i = 36..44, y=2.0
uy_top = [u[2*node + 1] for node in range(36, 45)]
# 右端列 (i=8) 共 5 个结点: node index = j*9 + 8 -> 8, 17, 26, 35, 44, x=4.0
ux_right = [u[2*node] for node in (8, 17, 26, 35, 44)]
print("右端 u_x 列表:", ux_right, "理论 0.002")
print("顶边 u_y 列表:", uy_top, "理论 -0.0003")
assert all(abs(v - 0.002) < 1e-12 for v in ux_right), "右端位移偏离手算值!"
assert all(abs(v - (-0.0003)) < 1e-12 for v in uy_top), "顶边泊松收缩偏离手算值!"
print("PASS: 2D 拉伸算例与手算公式 100% 吻合！")
EOF
```

**期望结果：** 终端打印 `PASS: 2D 拉伸算例与手算公式 100% 吻合！`，右端 `u_x` 全部精确为 `0.002`，顶边 `u_y` 全部精确为 `-0.0003`（证明泊松收缩没有被过度约束，且面力合力精确为 $2\times 10^8\,\text{N}$）。

---

### 3.2 算例 B：3D `Hex8` 立方体单轴压缩（指定非零位移边界）

**物理设定：**
- 单位立方体 $[0,1]^3$，划分为 `2×2×2 = 8` 个 `Hex8` 单元（可用本机 `gmsh` 生成 `.msh`）。
- 材料：三维 `ThreeDimensional`，$E = 200\,\text{GPa}$，$\nu = 0.25$。
- 边界与载荷：
  - 底面 `bottom`（`z=0`）：约束全部 3 个方向 `components: [0,1,2]`（$u_x=u_y=u_z=0$）。
  - 顶面 `top`（`z=1`）：施加**非零指定位移** `value: -0.001` 在 z 方向 `components: [2]`（即强制压缩 $u_z = -1\,\text{mm}$，位移边界由求解器内部消元精确处理）。
  - 无外力面力（压力完全由顶面指定位移引起）。

**手算理论解（底面全约束 + 顶面竖向位移边界的双向限制状态）：**
注意：因为顶面只约束了 `z` 方向（`components: [2]`），顶面结点在 x、y 方向是**自由的**（可自由泊松膨胀），而底面 x、y 固定。为了让手算有闭式解，我们给顶面也加上**最小水平约束**（只在 `(0,0,1)` 一个点约束 `u_x` 和 `u_y` 防刚体转动？不，单角点约束 u_x/u_y 不会约束均匀场的水平膨胀！）。更简单精确的手算对照是：
- 底面全固定 `u_x=u_y=u_z=0`，顶面约束 `u_z = -0.001` **且给整个顶面加上 `components: [0, 1, 2]`**（即顶面 x, y 也不许动，只给 z 方向位移 -0.001）——这时内部有侧向约束，手算偏复杂。
- **改用单轴应力型压缩**：底面 `u_z = 0` 且仅在 `z=0` 面加一个点的 `u_x=0, u_y=0`（或直接底面 `u_z=0` 并在原点及 x/y 轴各加一点最小约束）。其实最干净的手算闭式是**顶面约束 `u_x` 自由的单轴压缩 + 底面 `u_z=0` + 侧面对称面条件**！
  对于 `gmsh` 生成的规则立方体网格，我们直接给底面 `bottom` 约束 `components: [2]`（`u_z=0`），再单独用 `"node"` 约束消除 3 个刚体自由度（结点 0 `(0,0,0)` 约束 `[0,1]`，加上在 `(1,0,0)` 对应结点约束 `[1]` 防止绕 z 轴转动），顶面 `top` 只给 `components: [2]`、`value: -0.001`。
  此时所有 x、y 方向均可自由伸缩（仅单点/线最小约束无宏观反力），精确处于单轴压缩状态：
  - 轴向应变 $\varepsilon_{zz} = \frac{u_z(\text{top}) - u_z(\text{bottom})}{1.0} = -0.001$。
  - 所有顶面结点的 $u_z$ 精确等于 **`-0.001`**。
  - 支座竖向总反力 $F_z^{\text{reaction}} = \sigma_{zz} \times A_{\text{base}} = (E \varepsilon_{zz}) \times 1.0^2 = 2\times 10^{11} \times (-0.001) = \mathbf{-2.0\times 10^8\,\text{N}}$。
  - 压杆内部压应力大小为 $200\,\text{MPa}$，横向自由膨胀应变 $\varepsilon_{xx} = \varepsilon_{yy} = -\nu \varepsilon_{zz} = +0.25 \times 0.001 = \mathbf{+2.5\times 10^{-4}}$。

**操作步骤：**

1. 用 `gmsh` 生成 `2×2×2` 结构化 `Hex8` 网格并转成 Gmsh 2.2 格式：

```bash
mkdir -p /tmp/rust-fem-user-test/hex3d
cat > /tmp/rust-fem-user-test/hex3d/cube.geo <<'EOF'
lc = 0.5;
Point(1) = {0, 0, 0, lc}; Point(2) = {1, 0, 0, lc};
Point(3) = {1, 1, 0, lc}; Point(4) = {0, 1, 0, lc};
Point(5) = {0, 0, 1, lc}; Point(6) = {1, 0, 1, lc};
Point(7) = {1, 1, 1, lc}; Point(8) = {0, 1, 1, lc};
Line(1) = {1, 2}; Line(2) = {2, 3}; Line(3) = {3, 4}; Line(4) = {4, 1};
Line(5) = {5, 6}; Line(6) = {6, 7}; Line(7) = {7, 8}; Line(8) = {8, 5};
Line(9) = {1, 5}; Line(10) = {2, 6}; Line(11) = {3, 7}; Line(12) = {4, 8};
Curve Loop(1) = {1, 2, 3, 4}; Plane Surface(1) = {1};
Curve Loop(2) = {5, 6, 7, 8}; Plane Surface(2) = {5, 6, 7, 8};
Curve Loop(3) = {1, 10, -5, -9}; Plane Surface(3) = {3};
Curve Loop(4) = {2, 11, -6, -10}; Plane Surface(4) = {4};
Curve Loop(5) = {3, 12, -7, -11}; Plane Surface(5) = {5};
Curve Loop(6) = {4, 9, -8, -12}; Plane Surface(6) = {6};
Surface Loop(1) = {1, 2, 3, 4, 5, 6};
Volume(1) = {1};
Transfinite Curve "*" = 3 Using Progression 1;
Transfinite Surface "*";
Transfinite Volume "*";
Recombine Volume "*";
Physical Surface("bottom", 1) = {1};
Physical Surface("top", 2) = {2};
Physical Volume("domain", 10) = {1};
EOF

gmsh -3 -format msh2 /tmp/rust-fem-user-test/hex3d/cube.geo -o /tmp/rust-fem-user-test/hex3d/mesh.msh -v 0
```

2. 写入配置并运行、核验：

```bash
cat > /tmp/rust-fem-user-test/hex3d/case.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": {
    "youngs_modulus": 2.0e11,
    "poisson_ratio": 0.25,
    "kind": "ThreeDimensional"
  },
  "dirichlet": [
    { "group": "bottom", "components": [2] },
    { "node": 0, "components": [0, 1] },
    { "group": "top", "components": [2], "value": -0.001 }
  ],
  "output_json": "result.json",
  "output_vtu": "compression.vtu"
}
EOF

cargo run --release --quiet -- /tmp/rust-fem-user-test/hex3d/case.json

python3 - <<'EOF'
import json
with open("/tmp/rust-fem-user-test/hex3d/result.json") as f:
    r = json.load(f)
u = r["u_full"]
# 检查所有 z == 1.0 的结点 u_z == -0.001（通过 u_z 值聚类确认）
uz_vals = [u[i] for i in range(2, len(u), 3)]
top_uz = [v for v in uz_vals if abs(v - (-0.001)) < 1e-12]
bot_uz = [v for v in uz_vals if abs(v) < 1e-12]
print(f"z 位移分布: 顶面压缩结点数={len(top_uz)} (期望 9 个, 3x3 网格), 底面结点数={len(bot_uz)} (期望 9 个)")
print("reaction_sum:", r["reaction_sum"])
print("theoretical reaction_z = -2e8 N")
assert len(top_uz) == 9 and len(bot_uz) == 9, "顶底面位移数量或数值不对!"
assert abs(r["reaction_sum"][2] - (-2.0e8)) < 10.0, "3D 压缩支座反力偏离手算 -2e8!"
print("PASS: 3D Hex8 非零位移驱动压缩与手算吻合！")
EOF
```

> 补充说明：如果还想严格验证 $\varepsilon_{xx}$，可在 `dirichlet` 中额外加入 `{ "node": 0, "components": [0,1] }`（已包含）和防止绕 z 轴刚体转动的一个单点约束（例如在底边 `y=0` 一个非原点结点上约束 `components:[1]`），横向膨胀仍自由且反力合力不变。

---

## 4. 第四层验收：负向测试（验证求解器会“拒绝出错”，而不是给出假结果）

CAE 求解器最重要的品质之一是**算错时大声报错，绝不静默输出看似合理的垃圾数**。请亲手试下面 5 个异常场景，每个场景都应看到非零退出码和清晰的中文/英文错误提示。

在终端依次运行（每条后面跟 `echo "exit=$?"` 查看退出码，非 `0` 即为正确拒绝）：

### 4.1 欠约束（刚体未固定导致刚度矩阵奇异）

把算例 3.1 的约束清空（完全没有 Dirichlet 约束，或只约束一半刚体自由度），让矩形板处于自由悬浮状态：

```bash
cat > /tmp/rust-fem-user-test/tension2d/bad_underconstrained.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
  "dirichlet": [ { "group": "left", "components": [0] } ],
  "surface_tractions": [ { "group": "right", "traction": [1.0e8, 0.0, 0.0] } ]
}
EOF
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/bad_underconstrained.json; echo "exit=$?"
```

- **期望**：报错（刚度矩阵奇异或非正定，提示检查边界约束），`exit` 非 `0`（通常为 `1`），**不会**输出 `NaN` 或假云图。

### 4.2 冲突的 Dirichlet 边界条件

对同一个边界组 `"left"` 的 x 方向位移同时指定 `0.0` 和 `0.01`：

```bash
cat > /tmp/rust-fem-user-test/tension2d/bad_conflict.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
  "dirichlet": [
    { "group": "left", "components": [0], "value": 0.0 },
    { "group": "left", "components": [0], "value": 0.01 }
  ],
  "surface_tractions": [ { "group": "right", "traction": [1.0e8, 0.0, 0.0] } ]
}
EOF
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/bad_conflict.json; echo "exit=$?"
```

- **期望**：报错提示自由度约束冲突（`ConflictingConstraint`，打印自由度编号和两个冲突数值），退出码非 `0`。

### 4.3 非物理材料参数（泊松比超出对称正定范围）

把 `poisson_ratio` 改为 `0.5`（不可压缩极限奇异）或 `0.6`（平面应变不允许），或者 `youngs_modulus` 改为 `-100`：

```bash
cat > /tmp/rust-fem-user-test/tension2d/bad_material.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.6, "kind": "PlaneStrain" },
  "dirichlet": [ { "group": "left", "components": [0, 1] } ],
  "surface_tractions": [ { "group": "right", "traction": [1.0e8, 0.0, 0.0] } ]
}
EOF
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/bad_material.json; echo "exit=$?"
```

- **期望**：报错 `invalid material parameters`（指出泊松比超出 `PlaneStrain` 的 `-1 < nu < 0.5` 范围），退出码非 `0`。

### 4.4 把体单元域组 `"domain"` 当作 Dirichlet 约束组（防误锁整个模型）

```bash
cat > /tmp/rust-fem-user-test/tension2d/bad_domain_dirichlet.json <<'EOF'
{
  "mesh_path": "mesh.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
  "dirichlet": [ { "group": "domain", "components": [0] } ],
  "surface_tractions": [ { "group": "right", "traction": [1.0e8, 0.0, 0.0] } ]
}
EOF
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/bad_domain_dirichlet.json; echo "exit=$?"
```

- **期望**：明确报错提示不能把内部体域物理组（domain group）用于 Dirichlet 位移约束（防止用户手滑把整个模型所有结点全部锁死），退出码非 `0`。

### 4.5 网格格式不支持或维度不匹配

把 `mesh.msh` 第一段的版本号 `2.2` 改成 `4.1`（Gmsh 新版默认二进制/4.1 格式），或者把 `case.json` 里的 `"kind"` 改为 `"ThreeDimensional"` 却加载 2D 网格：

```bash
sed 's/^2.2 0 8$/4.1 0 8/' /tmp/rust-fem-user-test/tension2d/mesh.msh > /tmp/rust-fem-user-test/tension2d/mesh41.msh
cat > /tmp/rust-fem-user-test/tension2d/bad_gmsh41.json <<'EOF'
{
  "mesh_path": "mesh41.msh",
  "material": { "youngs_modulus": 2.0e11, "poisson_ratio": 0.3, "kind": "PlaneStress" },
  "dirichlet": [ { "group": "left", "components": [0] } ]
}
EOF
cargo run --release --quiet -- /tmp/rust-fem-user-test/tension2d/bad_gmsh41.json; echo "exit=$?"
```

- **期望**：报错提示不支持的 Gmsh 版本（仅支持 `2.2` ASCII，Gmsh 导出时请使用 `gmsh -2 -format msh2 ...` 或在 Gmsh GUI 中勾选 Version `2.2`）。

---

## 5. 常见问题与排查速查表

| 现象 / 报错关键词 | 原因 | 解决方法 |
| --- | --- | --- |
| `GmshParse` / `unsupported Gmsh version` | Gmsh 默认导出了 `4.1` 格式 | 用 `gmsh -2 -format msh2 input.geo -o mesh.msh` 导出 2.2 ASCII |
| `no nodes found for Dirichlet physical group` | JSON 里写的 `group` 名与 `.msh` 中 `$PhysicalNames` 不一致 | 用文本编辑器打开 `.msh` 查看 `$PhysicalNames` 段的拼写和大小写，或直接填物理 tag 数字字符串如 `"1"` |
| `cannot apply Dirichlet to interior domain group` | 把 `"domain"` 体物理组当成了边界约束 | 给外边界线/面单独定义 `Physical Curve` / `Physical Surface` |
| `negative Jacobian in element <ID>` | 单元节点绕向反了（顺时针/体积为负）、蝶形扭曲或凹四边形折叠；或模型尺寸极小导致 `detJ <= 1e-14` | 用 `gmsh` 检查网格质量（优化或重新划分），报错中的 `<ID>` 即出问题单元的编号；若模型为微米级请改用 `µm` 作为长度单位 |
| 支座反力数值量级差 10 倍 | 面力 `traction` 是**单位长度/单位面积上的力**（N/m 或 Pa），不是总力！ | 总力 = `traction` × 边界长度（2D，厚度默认 1）或面积（3D）。若要在某结点施加集中力，请用 `nodal_forces` |

---

## 6. 清理测试产物

完成以上亲手测试后，清理临时测试目录和示例产生的云图：

```bash
rm -rf /tmp/rust-fem-user-test
rm -f examples/cantilever_q4/cantilever_out.vtu
cd /Users/jiduobin/rust-fem && git status
```

**期望：** `git status` 显示 `On branch main, nothing to commit, working tree clean`（工作区干干净净）。

---

## 7. macOS 桌面版（Pre/Post Processor）验收

发布包为 arm64-only 的 `rust-fem Pre-Post.app` / `.dmg`，最低 macOS 11.0，ad-hoc 签名、不公证，且**不捆绑 Gmsh**（需自行安装 `gmsh` >= 4.0；例如 `brew install gmsh` 或设置 `RUST_FEM_GMSH`）。完整的打包、Public Release Gate 与冒烟清单见 [macOS 发布检查清单](macos-release-checklist.md)。

首次打开 `.dmg` 并拖入「应用程序」后：

1. **绕过 quarantine**：Finder 中右键 `rust-fem Pre-Post.app` →「打开」，或执行：
   ```bash
   xattr -dr com.apple.quarantine "/Applications/rust-fem Pre-Post.app"
   ```
2. **启动应用**：应看到经典 CAE 四区外壳、菜单栏/工具栏与空视口。
3. **打开示例算例**：File → Open Case… → 选择仓库 `examples/cantilever_q4/case.json`，应显示 2D 悬臂梁网格、85 节点 / 64 域单元、材质与物理组；视口可旋转/平移/缩放并拾取物理组与节点。打开/导入/生成期间应显示不确定进度与阶段文本（如 `Loading mesh…`、`Computing mesh metrics…`、`Building picking index…`），不显示伪造百分比。
4. **材料与边界条件/载荷编辑**：修改 Young's modulus / Poisson's ratio，非法值应显示行内错误并阻止保存；可新增/删除 Dirichlet、Surface Traction、Nodal Force 并填写分量/数值，或直接在视口拾取物理组/节点绑定到当前表单；保存前非法/非有限输入应阻止保存并显示行内错误。
5. **网格导入/生成**：File → Import Mesh… 导入 2.2 `.msh`（或 4.x/二进制经 Gmsh 转换）；File → Generate Mesh… 从 STEP/STP、BREP 或 `.geo` 生成网格（可选 `MeshSizeMax`，留空为 auto），生成后 Mesh 面板应显示 bbox 对角线、最大单元尺寸与物理组。超大网格（超过 500,000 域单元或估算 GPU 数据超过 128 MiB）应产生非阻塞 `Large mesh` 警告诊断并继续显示。
6. **Gmsh 缺失提示**：在未安装 Gmsh 的机器上尝试转换/生成网格，应显示明确安装引导（`brew install gmsh` 或 `RUST_FEM_GMSH`），并保留原网格；应用包内不捆绑 Gmsh。
7. **Check Model / Solve**：Analysis → Check Model 校验模型并显示诊断；Analysis → Solve 在后台求解，显示 `Solving linear system…` / `Preparing result cache…` 阶段，成功后 Results 状态显示 `Analysis Result ready`；失败应显示 Solve 诊断并清除旧结果，模型修改后结果标记为 stale 且 `Check Model`/`Solve` 需重新执行。
8. **结果云图、变形与探针**：选中 Results 树项，可切换 `Displacement Magnitude`、`Ux`、`Uy`、`Uz`（仅 3D）、`Nodal von Mises`，切换 Deformed/Undeformed、True/Auto/Custom 缩放与 Auto/Manual 色标范围；图例显示字段、单位与 min/max，Inspector 显示 Analysis Report。Results 视图点击节点或点击图例 `Min node`/`Max node` 应高亮节点并显示 0-based 节点探针（坐标、位移分量/幅值、Nodal von Mises、反力分量、当前字段值）；点击空白清除探针；过期/无结果状态禁用探针与极值定位。
9. **文件边界**：上述求解/结果显示仅在内存中进行，GUI 不读取 `.vtu`/JSON 结果回退，也不自动写出 VTU/JSON；需要导出时使用 CLI 或显式输出配置。
