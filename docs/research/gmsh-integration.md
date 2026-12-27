# Gmsh 集成机制、许可与 macOS 环境调研

- 日期：2026-12-27
- 范围：Wayfinder map「rust-fem 桌面前后处理器（集成 Gmsh）」的 research 工单
- 环境：macOS 27.3（arm64），Homebrew Gmsh 5.0.0_1，`rust-fem` Phase 1（Gmsh 2.2 ASCII parser、CLI `case.json`、VTU 输出）
- 标记约定：**[事实]** = 本机实测输出或一手来源直接记载；**[推断]** = 基于事实的工程/法务推理，非来源原文

> 来源获取说明：本机 `curl` 访问 `gmsh.info`、`gitlab.onelab.info`、`raw.githubusercontent.com` 在调研时全部超时（20s+ 无响应），但 `web_search` 可检索到官方参考手册与官方 GitLab 文件快照，`crates.io`、`docs.rs`、`api.github.com`、`gnu.org`、`developer.apple.com`、`fossies.org` 可访问。因此 Gmsh 官方 API/许可/构建事实优先取自本机 Homebrew 安装的官方文件（`gmsh.h`、`gmshc.h`、`gmsh.py`、`LICENSE.txt`、`README.txt`、`share/doc/gmsh/*`、`gmsh -info/-help/-help_options` 输出），以及 crates.io 下载的 crate tarball 源码。所有“本机实测”命令见各节引用。

---

## 1. 本机 Gmsh 安装与环境事实

### 1.1 版本与构建特性

- **[事实]** `which gmsh` → `/opt/homebrew/bin/gmsh`（realpath `/opt/homebrew/Cellar/gmsh/5.0.0_1/bin/gmsh`）；`gmsh --version` 输出 `5.0.0-git`。`brew info gmsh` 显示 `stable 5.0.0 (bottled)`，已安装 `5.0.0_1 (441 files, 100.7MB) [Linked]`，许可 `GPL-2.0-or-later`。来源：本机 `gmsh --version`、`brew info gmsh`。
- **[事实]** `gmsh -info` 输出（节选）：`Version: 5.0.0-git`、`License: GNU General Public License`、`Build OS: MacOSARM`、`Build date: 20261218`、`FLTK version: 1.4.5`、`OCC version: 8.0.2`、`Packaged by: brew`。Build options 含 `Fltk`、`OpenCASCADE`、`OpenCASCADE-CAF`、`OpenGL`、`OpenMP[Homebrew]`、`Metis`、`Hxt`、`DomHex`、`Bamg`、`Blossom`、`TetGen/BR`、`Netgen`、`Gmm[contrib]`、`DiscreteCAD`、`DualMesh`、`BoundaryLayers`、`NonConformalRefinement`、`Dlopen`、`Plugin` 等。来源：本机 `gmsh -info`。
- **[事实]** 依赖：`brew info gmsh` 列出 Required (9)：`cairo, fltk, gmp, jpeg-turbo, libpng, metis, opencascade, freetype, libomp`；Homebrew formula（`/opt/homebrew/opt/gmsh/.brew/gmsh.rb`）显示构建参数：
  ```
  -DENABLE_OS_SPECIFIC_INSTALL=OFF -DENABLE_BUILD_LIB=ON -DENABLE_BUILD_SHARED=ON
  -DENABLE_PETSC=OFF -DENABLE_SLEPC=OFF -DENABLE_OCC=ON -DENABLE_CGNS=OFF
  -DENABLE_SYSTEM_CONTRIB=ON
  ```
  即**同时构建了静态库与动态库**，OCC 开启，FLTK 默认开启（formula 未禁用 FLTK）。来源：`/opt/homebrew/opt/gmsh/.brew/gmsh.rb`。

### 1.2 Homebrew 安装布局

- **[事实]** `/opt/homebrew/opt/gmsh -> ../Cellar/gmsh/5.0.0_1`，其中：
  - `bin/gmsh`（20,922,080 bytes）
  - `lib/libgmsh.5.0.0.dylib`（20,460,240 bytes），符号链接 `libgmsh.5.0.dylib -> libgmsh.5.0.0.dylib`、`libgmsh.dylib -> libgmsh.5.0.dylib`
  - `lib/libgmsh.a`（46,163,468 bytes，静态库）
  - `include/gmsh.h`（C++ API，`GMSH_API_VERSION "5.0.0"`）、`include/gmshc.h`（C API，`GMSH_API_VERSION "5.0.0"`）、`include/gmsh.h_cwrap`、`include/gmsh.f90`（Fortran）
  - `lib/gmsh.py`（Python API，v5.0.0）、`lib/gmsh.jl`（Julia API）
  - `libexec/onelab.py`
  - `share/gmsh/gmshConfig.cmake`、`gmshTargets.cmake`（导出 CMake targets `gmsh::lib` STATIC、`gmsh::shared`）
  - `share/doc/gmsh/{README.txt,LICENSE.txt,CREDITS.txt,CHANGELOG.txt,licenses/,examples/,tutorials/}`、`share/man/man1/gmsh.1`
  - **没有 `gmsh.pc`**（`find /opt/homebrew -name "gmsh.pc"` 无结果）
  来源：本机 `ls/ls -la/find`、`gmshConfig.cmake`、`gmshTargets.cmake`、`gmsh.h`、`gmshc.h`、`gmsh.py`。
- **[事实]** Python 模块不在系统 Python 搜索路径中：`python3 -c "import gmsh"` 报 `ModuleNotFoundError`；但 `sys.path.insert(0, "/opt/homebrew/opt/gmsh/lib")` 后 `import gmsh` 成功，`gmsh.lib` 为 `<CDLL '/opt/homebrew/Cellar/gmsh/5.0.0_1/lib/libgmsh.5.0.dylib'>`。来源：本机实测。
- **[事实]** `gmsh.py` 的库查找逻辑：在模块目录及其父目录的 `lib/Lib/bin` 中查找 Darwin 上的 `libgmsh.5.0.dylib`，找不到再退回 `ctypes.util.find_library("gmsh")`。来源：`/opt/homebrew/opt/gmsh/lib/gmsh.py` 第 36–85 行。

### 1.3 动态库/链接形态（macOS 二进制层面）

- **[事实]** 架构与部署目标：`lipo -info` 显示 `bin/gmsh` 与 `libgmsh.5.0.0.dylib` 均为 `Non-fat file ... architecture: arm64`（仅 Apple Silicon）；`otool -l libgmsh` 显示 `LC_BUILD_VERSION platform 1 (macOS) minos 27.0 sdk 27.2`——**该 Homebrew bottle 要求 macOS 27.0+**。`lipo`/`otool` 本机实测。
- **[事实]** `otool -L libgmsh.5.0.0.dylib` 直接依赖包括：`/opt/homebrew/opt/fltk/lib/libfltk{,_gl,_images}.1.4.dylib`、`libpng`、`libjpeg`、`libomp`、`libmetis`、`libfreetype`、**28 个 OpenCASCADE `libTK*.8.0.dylib`**（TKernel/TKMath/TKG2d/TKG3d/TKBRep/TKGeomBase/TKGeomAlgo/TKTopAlgo/TKPrim/TKBO/TKMesh/TKHLR/TKIO 等），以及系统 `OpenGL/Cocoa/CoreFoundation/CoreGraphics` 与 `libc++`。`bin/gmsh` 的 `otool -L` 同样直接依赖 FLTK/OCC/libomp/metis 等（共 46 条依赖行）。
- **[事实]** 依赖闭包体积：对 `libgmsh.5.0.0.dylib` 递归追踪 `/opt/homebrew` 内 dylib，得 40 个（含 `libgmsh.5.0.dylib` 自引用），其中 OCC 28 个、FLTK 3 个，其余为 `libpng/libjpeg/libomp/libmetis/libfreetype/libtbb/libtbbmalloc/libbrotlidec`；闭包合计约 82.6 MB，另加 `libgmsh` 本体 20.5 MB。来源：本机 Python 脚本遍历 `otool -L` 与 `os.path.getsize`。
- **[事实]** 安装名与 rpath：
  - `libgmsh.5.0.0.dylib` 的 `LC_ID_DYLIB` 是绝对路径 `/opt/homebrew/opt/gmsh/lib/libgmsh.5.0.dylib`；该 dylib **没有 `LC_RPATH`**。
  - `bin/gmsh` 有 `LC_RPATH @executable_path/../lib`（Homebrew 注入）。
  - 两者均为 adhoc 签名：`codesign -dv libgmsh.5.0.0.dylib` → `flags=0x2(adhoc)`、`Signature=adhoc`、`TeamIdentifier=not set`。
  来源：本机 `otool -l`、`codesign -dv`。
- **[事实]** 导出符号：`nm -gU libgmsh.5.0.0.dylib` 同时导出 C API 符号（`_gmshInitialize`、`_gmshModelOccAddBox`、`_gmshModelMeshGenerate`、`_gmshFltkRun`、`_gmshWrite`）与 C++ API 符号（如 `__ZN4gmsh10initializeEiPPcbb`、`__ZN4gmsh4fltk10initializeEv`、`__ZN4gmsh5model4mesh8generateEi`）。来源：本机 `nm -gU`。
- **[事实]** 静态库 `/opt/homebrew/opt/gmsh/lib/libgmsh.a` 为 45 MB 的 `ar archive`（同样为 arm64 构建产物）；`gmshTargets.cmake` 导出 `gmsh::lib`（STATIC）与 `gmsh::shared`（SHARED）。来源：`file`、`gmshTargets.cmake`。

---

## 2. Gmsh 官方 API 与集成选项

### 2.1 官方 API 家族（一手头文件/模块）

- **[事实]** Gmsh 官方 API 覆盖：C++、C、Python、Julia、Fortran、JavaScript（JavaScript 需 Emscripten/WebAssembly 构建）。**官方没有 Rust API**。来源：`README.txt`（“through the C++, C, Python, Julia, Fortran and JavaScript API”；“The JavaScript Gmsh API needs Gmsh compiled to WebAssembly with Emscripten”）、`gmsh.h`/`gmshc.h`/`gmsh.py` 头部注释。
- **[事实]** 各 API 由同一 master 定义生成：`gmsh.h`/`gmshc.h`/`gmsh.py` 均注明 “Do not edit this file directly: it is automatically generated by `api/gen.py`”。Python/C/C++/Julia/Fortran 共享同一套树状命名（`gmsh::model::occ::addBox` / `gmshModelOccAddBox` / `gmsh.model.occ.addBox`）。来源：`gmsh.h`、`gmshc.h`、`gmsh.py`。
- **[事实]** 版本：当前本机头文件 `GMSH_API_VERSION "5.0.0"`（MAJOR 5, MINOR 0, PATCH 0）；`gmsh.py` `__version__ = "5.0.0"`。来源：`gmsh.h` 第 18–21 行、`gmshc.h`、`gmsh.py`。

### 2.2 C++ API（`gmsh.h`）

- **[事实]** 设计定位：“By design, the Gmsh C++ API is purely functional, and only uses elementary types from the C++ standard library.” 头文件包含 `<vector>`、`<string>`、`<utility>`、`<functional>`；提供 `gmsh::initialize(int argc=0, char** argv=0, ...)`、`gmsh::isInitialized()`、`gmsh::finalize()`、`gmsh::open/merge/write/clear`，以及命名空间 `option`、`model`、`model::occ`、`model::geo`、`model::mesh`、`view`、`graphics`、`fltk`、`onelab`、`logger`、`parser`、`plugin`。来源：`/opt/homebrew/opt/gmsh/include/gmsh.h`。
- **[事实]** C++ API 使用 `std::function` 回调（`setSizeCallback`、`setMetricCallback`），并直接使用 STL 容器；集成到 Rust 若走 C++ API 需要 C++17 编译器与 C++ ABI 兼容（CHANGELOG 5.0.0 写明 Gmsh 要求 C++17）。来源：`gmsh.h` 第 1867–1907 行；`CHANGELOG.txt` 5.0.0 行（“Gmsh now requires C++17, CMake 3.10, FLTK 1.4.0 and PETSc 3.12”）。
- **[事实]** `gmsh::graphics::drawInCurrentContext(width, height, scale=1.)` 文档明确：在当前线程已绑定的 OpenGL 3.3（或 OpenGL ES 3.0）上下文中绘制场景，“without the graphical user interface of Gmsh: this allows to embed the Gmsh graphics in a window created by another toolkit”；要求 OpenGL 3.3/ES 3.0 或更高（或 `General.Shaders=0` 的兼容上下文），会修改 GL 状态，同一时刻只能有一个这样的上下文被绘制。来源：`gmsh.h` 第 4860–4890 行；`gmsh.py` `class graphics`。

### 2.3 C API（`gmshc.h`）

- **[事实]** “By design, the Gmsh C API is purely functional, and only uses elementary C types.” 所有函数通过 `int *ierr` 返回错误状态；`GMSH_API` 宏处理导出可见性。头文件中 `GMSH_API` 出现约 449 次。来源：`/opt/homebrew/opt/gmsh/include/gmshc.h`。
- **[事实]** 内存所有权：`gmshc.h` 注释“All the functions in the Gmsh C API that return arrays allocate the necessary memory with `gmshMalloc()`. These arrays should be deallocated with `gmshFree()`.” 来源：`gmshc.h` 第 50–53 行。
- **[事实]** `gmshInitialize(argc, argv, readConfigFiles, run, ierr)`：文档说明必须在任何其它 API 调用之前调用；若 `run` 未设置，初始化会把选项 `General.AbortOnError` 设为 2、`General.Terminal` 设为 1；`gmshFinalize` 在用完后必须调用。来源：`gmshc.h`、`gmsh.h` 第 68–90 行、`gmsh.py` `initialize`。
- **[事实]** C API 暴露 OCC：`gmshc.h` 中 `gmshModelOcc*` 出现 72 次（含 `gmshModelOccAddBox`、`gmshModelOccSynchronize` 等）。来源：`rg -c gmshModelOcc gmshc.h`。
- **[事实]** C API 与 C++ API 都在 `libgmsh.5.0.0.dylib` 中导出（见 §1.3 `nm` 结果）。

### 2.4 Python API（`gmsh.py`）

- **[事实]** 基于 `ctypes.CDLL` 加载 `libgmsh`，不依赖编译扩展；可选 numpy 数组支持；`initialize(argv=[], readConfigFiles=True, run=False, interruptible=True)` 在 `interruptible=True` 时用 `signal.signal(signal.SIGINT, signal.SIG_DFL)` 临时设置 SIGINT 处理，`finalize()` 恢复。来源：`gmsh.py` 第 299–360 行。
- **[事实]** 本机 Python API 可在进程内直接驱动 Gmsh 5.0.0：实测脚本 `gmsh.initialize(argv=["gmsh"], readConfigFiles=False)` → `gmsh.model.add` → `gmsh.model.occ.add_box` → `synchronize` → `addPhysicalGroup(2, ..., tag=1, name="domain")` → `mesh.generate(2)` → `option.setNumber("Mesh.MshFileVersion", 2.2)` + `Mesh.Binary=0` → `write("api_v22.msh")`，输出为 `2.2 0 8`；再设回 `4.2` 输出 `4.2 0 8`；`getPhysicalGroups()` 返回 `[(2,1)]`，`getPhysicalName(2,1)` 返回 `domain`。来源：本机实测（`PYTHONPATH`/`sys.path` 指向 `/opt/homebrew/opt/gmsh/lib`）。

### 2.5 内置 FLTK GUI

- **[事实]** Homebrew 构建启用 FLTK 1.4.5（`gmsh -info`）；`gmsh::fltk` 命名空间提供 `initialize/finalize/wait/update/awake/lock/unlock/run/isAvailable/selectEntities/selectElements/selectViews/pick/...`。来源：`gmsh.h` 第 4889–5005 行；`gmshc.h` `gmshFltk*`。
- **[事实]** 线程约束：`fltk::initialize`、`finalize`、`wait`、`update`、`run` 文档均注明 “Can only be called in the main thread”；`update` 注 “use `awake("update")` to trigger an update of the user interface from another thread”；`lock()`/`unlock()` 用于阻塞当前线程直到可安全修改 UI。来源：`gmsh.h` 第 4896–4956 行；`gmsh.py` 对应 docstring。
- **[事实]** `fltk::run(optionFileName="")` 会运行 FLTK 事件循环（反复 `wait()`），可阻塞直到窗口关闭。`fltk::isAvailable()` 可检测 UI 是否仍可用（如窗口被关闭）。来源：`gmsh.py` `class fltk`。
- **[事实]** 在 API/文档中**没有**把 FLTK 窗口嵌入其他 GUI 工具包（如 AppKit/NSWindow）的原生句柄接口；官方提供的“嵌入其他工具包窗口”路径是 `gmsh::graphics::drawInCurrentContext`（需要调用方自建并绑定 OpenGL 3.3/ES 3.0 上下文，且 Gmsh FLTK GUI 控件不会出现）。来源：`gmsh.h` `graphics` 与 `fltk` 命名空间对比。

### 2.6 其它 API 能力（与前后处理器相关）

- **[事实]** 网格直接构造/读取：`gmsh::model::mesh::addNodes`、`addElements`、`addElementsByType`、`setNodes`、`getNodes`、`getElements`、`getElementsByType`、`removeElements`、`clear`、`reclassifyNodes` 等。`addNodes` 文档说明 `nodeTags` 唯一且严格为正，`coord` 为长度 3×节点数的扁平坐标数组；`nodeTags` 为空时自动分配 tag。来源：`gmsh.h` 第 900–1300 行；`gmsh.py` `addNodes` docstring。
- **[事实]** Physical Group API：`gmsh::model::getPhysicalGroups`、`getEntitiesForPhysicalGroup`、`getPhysicalGroupsForEntity`、`addPhysicalGroup(dim, tags, tag=-1)`、`removePhysicalGroups`、`setPhysicalName`、`getPhysicalName`、`getPhysicalGroupsEntities`；`gmsh::model::mesh::getNodesForPhysicalGroup` 可直接取某物理组上的节点。来源：`gmsh.h` 第 259–335 行、1016–1022 行；`gmsh.py` 对应 docstring。
- **[事实]** 后处理视图 API：`gmsh::view::add`、`addModelData`、`write`、`setVisibilityPerWindow` 等；`gmsh::view::write` 按文件扩展名决定导出格式。来源：`gmsh.h` `namespace view`（约 4360–4710 行）。
- **[事实]** 没有进度/取消 API：`gmsh.h` 中没有 progress/cancel 回调（仅 `setSizeCallback`/`setMetricCallback`）；日志能力是 `gmsh::logger::{write,start,get,stop,getWallTime,getCpuTime,getMemory,getTotalMemory,getLastError}`。`General.AbortOnError` 选项取值为 `0: no, 1: abort meshing, 2: throw an exception unless in interactive mode, 3: throw an exception always, 4: exit`（API 初始化默认设为 2）。来源：`gmsh.h` 第 5165–5225 行；`gmsh -help_options` 输出 `General.AbortOnError`。
- **[事实]** 内置多线程由 OpenMP 驱动，由 `General.NumThreads`（以及 `Mesh.MaxNumThreads1D/2D/3D`）控制；`gmsh -info` 显示本机构建含 `OpenMP[Homebrew]`。来源：`gmsh -help_options` 的 `General.NumThreads` 说明；`gmsh -info`。

---

## 3. Rust 生态中的 Gmsh 绑定 / FFI 方案

### 3.1 crates.io 检索结果（截至 2026-12-27）

**[事实]** `crates.io` API `q=gmsh` 返回的直接相关 crates（名称、最新版本、更新时间、下载量、说明）：

| crate | 最新版本 | 发布/更新时间 | 总下载 | license | 说明 |
|---|---|---|---|---|---|
| `gmsh-sys` | 0.1.2 | 2019-11-19 | 5,902 | non-standard（LICENSE.txt） | Low-level bindings to the Gmsh API |
| `rgmsh` | 0.1.2 | 2019-11-19 | 4,470 | non-standard（LICENSE.txt） | Unofficial, opinionated Rust bindings to the Gmsh API |
| `gmsh_ffi` | 0.2.2 | 2026-10-11 | 181 | LGPL-2.1 | Safe Rust FFI bindings to the Gmsh SDK |
| `sys-gmsh` | 0.1.1 | 2025-07-07 | 871 | GPL-2.0-or-later | Bindings for the GMSH C library |
| `mshio` | 0.4.2 | 2020-06-25 | 413,919 | MIT | Parser for the Gmsh MSH file format version 4.1 |

来源：`https://crates.io/api/v1/crates?q=gmsh` 与各 crate 的 `/api/v1/crates/<name>`、`/versions`、`/dependencies`（本机 `curl` 实测）。

### 3.2 各方案细节

#### `gmsh-sys` 0.1.2

- **[事实]** bindgen 生成的 C API 绑定，API 版本 `GMSH_API_VERSION b"4.4"`（`bindings.rs` 头）；`build.rs` 优先读取环境变量 `GMSH_LIB_DIR`，否则用 `pkg-config` 探测 `gmsh >= 4.4`，最后 `cargo:rustc-link-lib=gmsh`。**不下载 SDK、不生成绑定**（绑定随 crate 发布）。来源：crate tarball `gmsh-sys-0.1.2/{Cargo.toml,build.rs,src/lib.rs,src/bindings.rs}`。
- **[事实]** README：需要自备 `libgmsh` SDK；Linux 需设置 `LD_LIBRARY_PATH`；Windows 因为 Gmsh 由 MinGW 构建，建议使用 `x86_64-pc-windows-gnu` target，否则会链接失败。来源：`gmsh-sys-0.1.2/README.md`。
- **[事实]** 维护状态：crate 最后发布 2019-11-19；GitHub `mxxo/gmsh-sys` 仓库 `archived: true`，`pushed_at: 2019-11-19`，`updated_at: 2023-01-28`，只读归档。来源：crates.io API；`api.github.com/repos/mxxo/gmsh-sys`。
- **[事实]** macOS 可用性：本机 Homebrew 无 `gmsh.pc`，`pkg-config` 探测会失败，需 `GMSH_LIB_DIR=/opt/homebrew/opt/gmsh/lib`；且链接的是 4.4 时期绑定，与 5.0.0 头文件存在 API 版本差。来源：本机 `find`；crate 源码。**[推断]** 对 5.0.0 新符号/签名变化无保证，不建议直接用于新项目。

#### `rgmsh` 0.1.2

- **[事实]** 基于 `gmsh-sys 0.1.2` 的高层封装（`Cargo.toml` 依赖 `gmsh-sys = "0.1.2"`），作者同为 Max Orok；2019-11-19 最后发布。来源：`rgmsh-0.1.2/Cargo.toml`、crates.io API。
- **[事实]** README：需要 `GMSH_LIB_DIR` 指向 SDK 的 `/lib` 目录，并设置 `LD_LIBRARY_PATH`；明确警告 “Gmsh is a shared resource, and Rust tests run in parallel by default, so `cargo test` alone will crash. Run the tests using `cargo test -- --test-threads=1`”。Windows 同样要求 MinGW target。来源：`rgmsh-0.1.2/README.md`。
- **[事实]** GitHub 仓库 `mxxo/gmsh-rs` 元数据未能取到（API 返回空）；crate 内文档链接指向 `https://github.com/mxxo/gmsh-rs`。**[推断]** 长期未维护（自 2019 无新版本）。

#### `sys-gmsh` 0.1.1

- **[事实]** 2025-07-07 发布；`Cargo.toml` 声明 `license = "GPL-2.0-or-later"`，`edition = "2024"`，`repository = "https://github.com/TileHalo/gmsh-rs"`；`lib.rs` 内嵌 bindgen 生成的 `gmsh.h` C API 绑定（`GMSH_API_VERSION b"4.12.1"`），`include!` 已注释；`Cargo.toml` 声明 `bindgen 0.72` 为构建依赖，但实际检查到的 `build.rs` **只做链接路径处理，没有调用 bindgen**。来源：`sys-gmsh-0.1.1/{Cargo.toml,build.rs,src/lib.rs}`。
- **[事实]** `build.rs`：优先 `GMSH_LIB_DIR`，否则 `pkg-config` 探测 `gmsh >= 4.4`，最后 `cargo:rustc-link-lib=gmsh`（与 `gmsh-sys` 同一套模板，注释写明取自 `mxxo/gmsh-sys` 并现代化）。来源：`sys-gmsh-0.1.1/build.rs`。
- **[事实]** README 写明：“Currently, only Linux is supported. The library package of GMSH (`libgmsh`, `libgmsh-dev` or similar) should be installed.” GitHub `TileHalo/gmsh-rs`：`pushed_at 2025-07-07`，0 stars，无 license 元数据（crate 内标注 GPL-2.0-or-later）。来源：`sys-gmsh-0.1.1/README.md`；crates.io API；`api.github.com/repos/TileHalo/gmsh-rs`。
- **[推断]** 对 macOS 未声明的支持；如采用需自行验证链接与 rpath（Homebrew 无 pkg-config 文件，必须 `GMSH_LIB_DIR`），且同样存在 4.12.1 绑定 vs 5.0.0 库的版本错配。

#### `gmsh_ffi` 0.2.2

- **[事实]** 2026-07-12 首发布，2026-10-11 更新到 0.2.2；总下载 181（recent 158）；`Cargo.toml` 声明 `license = "LGPL-2.1"`、`links = "gmsh"`、`description = "Safe Rust FFI bindings to the Gmsh SDK"`；无 `repository`/`homepage` 字段。来源：crates.io API；`gmsh_ffi-0.2.2/Cargo.toml`。
- **[事实]** 绑定来源：`src/bindings.rs` 由 bindgen 0.72.1 从 **Gmsh SDK 4.15.2 的 `gmshc.h`** 生成（`GMSH_API_VERSION b"4.15.2"`），随 crate 发布（构建时不跑 bindgen，因此不需要 libclang）。`src/gmsh.rs` 提供与官方 Python API 同构的树状接口：`Gmsh`、`Model`、`Occ`、`OccMesh`、`Geo`、`Mesh`、`View`、`Fltk`、`Option`、`Parser`、`Algorithm`、`Graphics`、`Logger`、`Plugin`、`Onelab` 等，共 383 个 `pub fn`，覆盖 OCC 几何、物理组、网格、视图、FLTK、ONELAB。来源：`gmsh_ffi-0.2.2/src/{bindings.rs,gmsh.rs,lib.rs}`。
- **[事实]** 构建脚本行为（`build.rs`）：
  - `GMSH_VERSION = "4.15.2"`（固定，不跟随系统已装 Gmsh 5.0.0）；
  - 首次构建时用 `curl -L -f` 从 `https://gmsh.info/bin/{Linux,Windows,MacOSX}/...` 下载对应 SDK 压缩包（macOS arm64 为 `gmsh-4.15.2-MacOSARM-sdk.tgz`），解压到 `$XDG_CACHE_HOME/gmsh-sdk/<版本>/<os>-<arch>/`（默认 `~/.cache`）；仅校验文件大小 ≥ 5 MB，**未做校验和/签名验证**；
  - `docs.rs` 环境下跳过下载与链接；
  - 链接 `dylib=gmsh`；macOS 下把 SDK `libgmsh.dylib` 复制到 `OUT_DIR/gmsh-lib`，用 `install_name_tool -id @rpath/libgmsh.dylib` 改写 install name，并复制到宿主可执行文件输出目录，链接参数加 `-Wl,-rpath,@loader_path`（Linux 用 `$ORIGIN`，Windows 链接 `gmsh.dll.lib`）；
  - 暴露 `GMSH_SDK_BIN` 环境变量为 `gmsh_ffi::gmsh_bin()`（指向 SDK 自带 GUI 可执行文件）。
  来源：`gmsh_ffi-0.2.2/build.rs` 与 `src/lib.rs`。
- **[事实]** 包装层用 `check_err!` 宏读取 `gmshLoggerGetLastError` 构造 `GmshError`；`Gmsh::initialize`/`finalize`/`Drop` 管理全局初始化与终结；未实现 `unsafe impl Send/Sync`，也没有内部互斥锁。来源：`gmsh_ffi-0.2.2/src/gmsh.rs` 第 35–250 行；`rg "unsafe impl|Send|Sync|Mutex"` 无匹配。
- **[事实/限制]** 本机网络访问 `gmsh.info` 超时（见文首），意味着该 crate 在当前网络环境下首次 `cargo build` 的 SDK 下载步骤会失败，除非已有缓存；且下载的是 4.15.2，与本机 `/opt/homebrew/opt/gmsh` 的 5.0.0 不同版本，而 crate 没有提供“使用系统 libgmsh / 本机 5.0.0”的构建开关。来源：本机 `curl` 实测；`build.rs`。
- **[事实]** 许可声明注意：crate 自身代码声明 `LGPL-2.1`，但其链接的 Gmsh SDK 为 GPL（见 §6）；分发链接后的二进制仍需满足 Gmsh 的 GPL 条款。来源：`Cargo.toml`；`LICENSE.txt`。

#### `mshio` 0.4.2（非 Gmsh FFI，但与本项目 mesh I/O 相关）

- **[事实]** MIT 许可；解析 Gmsh MSH **4.1**（ASCII 与二进制）的 `Entities`、`Nodes`、`Elements` 段；其它段静默忽略；**不支持写出**；最后发布 2020-06-25；依赖 `nom 5.1`、`num 0.3`、`thiserror 1.0`。来源：`mshio-0.4.2/README.md`、`Cargo.toml`。
- **[事实]** `mshio` 明确只支持 4.1，不支持 4.2（Gmsh 5.0 新增 4.2 revision，见 §4.1）。来源：README 标题 “version 4.1”；`CHANGELOG.txt`。

---

## 4. Gmsh 网格格式（2.2 vs 4.x）、Physical Group API 与 parser 演进选项

### 4.1 格式事实（本机实测 + 官方文档）

- **[事实]** 本机 Gmsh 5.0.0 默认写出 MSH **4.2 ASCII**：`gmsh c.geo -2 -o v42.msh` 产生 `$MeshFormat 4.2 0 8`。来源：本机实测；`gmsh -help_options` 显示 `Mesh.MshFileVersion = 4.2; // Version of the MSH file format to use`、`Mesh.Binary = 0`（ASCII）。
- **[事实]** 4.2 文件段落：`$MeshFormat`、`$PhysicalNames`、`$Entities`、`$Nodes`、`$Elements`。其中 `$Entities` 首先给出 4 类实体计数（如 `4 4 1 0` = 4 points/4 curves/1 surface/0 volumes）并逐实体列出几何/物理信息；`$Nodes` 计数行在 4.2 中有 4 个整数（如 `9 30 1 30`）；`$Elements` 按“dim, entity tag, element type, count”分块，元素行**不再携带 physical tag**，而是归属于实体。来源：本机 `v42.msh` 内容。
- **[事实]** 2.2 文件段落：`$MeshFormat`、`$PhysicalNames`、`$Nodes`、`$Elements`；每个元素行格式为 `elm-id type-code num-tags physical-tag elementary-tag node...`，physical tag 与 elementary tag 直接编码在元素行上；节点行 `id x y z`。来源：本机 `v22.msh` 内容；Gmsh 官方参考手册 §MSH 文件格式（`gmsh.info/doc/texinfo/gmsh.html`，web_search 可见条目 [4][6]）。
- **[事实]** `CHANGELOG.txt` 5.0.0：“new revision 4.2 of the MSH format, with mesh edges and faces, embedded entities and the option to save only the local partitioned BRep”。来源：`/opt/homebrew/opt/gmsh/CHANGELOG.txt` 第 20–23 行。
- **[事实]** 命令行格式选择：`gmsh --help` 的 `-format string` 支持 `msh1, msh2, msh22, msh3, msh4, msh40, msh41, msh42, msh, ...`；`-bin` 为二进制；`-setnumber Mesh.MshFileVersion 2.2` 可设置输出格式版本。来源：本机 `gmsh --help`、`gmsh -help_options`。
- **[事实]** 降级转换实测：
  - `gmsh default.msh -format msh22 -o out22.msh -save`（输入 4.2）成功输出 `$MeshFormat 2.2 0 8` 的 ASCII 2.2 文件，保留 `$PhysicalNames`（`1 2 "bottom"`、`2 1 "domain"`）与元素 physical tag。来源：本机实测。
  - `gmsh t.msh -convert` 输出 `t_new.msh`，头为 `4.2 1 8`（**二进制 MSH 4.2**），不是 2.2。`gmsh --help` 对 `-convert` 的说明也是 “Convert the mesh and the views of each file into a binary MSH 4.2 file (name_new.msh), then exit”。来源：本机实测与 `--help`。
- **[事实]** API 内写入格式由选项控制（已实测）：`gmsh.option.setNumber("Mesh.MshFileVersion", 2.2)` + `Mesh.Binary=0` → `write` 输出 2.2 ASCII；设回 4.2 → 4.2 ASCII。来源：§2.4 实测。

### 4.2 MSH 2.2 的物理组陷阱（本机实测）

以下行为直接影响现有 `rust-fem` 2.2 parser（它按元素行读取单个 `physical_tag`）：

- **[事实]** 当模型只给部分实体定义了 physical group 时，默认 `Mesh.SaveAll=0` 会让 MSH 2.2 **只写出属于 physical group 的元素**：实测仅给一条边界线定义 `Physical Line("bottom")`，2.2 输出的 `$Elements` 只有 3 个边界线单元，面单元全部缺失；设置 `Mesh.SaveAll=1` 后输出 42 个单元（并额外包含点单元 type 15）。来源：本机实测（`partial.msh` vs `saveall.msh`）；`gmsh -help_options` 对 `Mesh.SaveAll` 的说明：“Save all elements, even if they don't belong to physical groups (for some mesh formats, this removes physical groups altogether)”。
- **[事实]** 同一实体同时属于两个 physical group 时，MSH 2.2 会**重复写出元素**：实测 `Physical Surface("left")={1}; Physical Surface("right")={1};` 输出 28 个元素，其中出现节点完全相同、仅 physical tag 不同的重复行（如 `1 2 2 1 1 6 3 9` 与 `2 2 2 2 1 6 3 9`）。来源：本机实测（`dup.msh`）。
- **[事实]** 相关选项 `Mesh.PreserveNumberingMsh2 = 0`，说明为 “Preserve node and element numbering in MSH2 format (will break meshes with multiple physical groups for a single elementary entity)”——即 MSH2 结构性限制（一元素一 physical tag）；`Mesh.PartitionOldStyleMsh2`、`Mesh.CreateTopologyMsh2` 等也是 MSH2 兼容相关选项。来源：`gmsh -help_options`。
- **[推断]** 若 GUI 允许“部分命名/部分物理组”并直接写 2.2 给现有 parser，未分组区域会静默丢失或重复单元；必须显式设置 `Mesh.SaveAll=1` 并在 parser 侧去重/校验，或改用 MSH 4.x。

### 4.3 现有 `rust-fem` parser 范围（来自仓库源码）

- **[事实]** `src/mesh/gmsh.rs` 的 `read_gmsh_22`/`read_gmsh_22_str`：
  - 只接受 `$MeshFormat` 版本 **2.2** 且 `file_type = 0`（ASCII）；4.x 或二进制直接返回 `FemError::GmshParse`（测试 `rejects_unsupported_gmsh_4_1_or_corrupt_indices` 明确断言 4.1 被拒）；
  - 解析 `$PhysicalNames`（要求名称带引号）、`$Nodes`（1-based 正整数节点 ID、有限坐标、重复检测，映射为稠密 0-based 索引）、`$Elements`（元素类型 `15,1,2,3,4,5` → Point/Line2/Tri3/Quad4/Tet4/Hex8；每个元素取第一个 tag 作为 `physical_tag`；其它类型如 Hex20 返回错误）；
  - 其它未知 section 会被跳过（`skip_block`），但不会读取 `$Entities`；
  - 由单元最大维度与 physical group 维度推断 2D/3D，仅支持 2/3 维。
  来源：`src/mesh/gmsh.rs` 第 41–292 行及测试。

### 4.4 Physical Group API（官方）

- **[事实]** 模型级 API：`addPhysicalGroup(dim, tags, tag=-1, name="")`（tag<0 自动分配，返回 tag）、`setPhysicalName(dim, tag, name)`、`getPhysicalName(dim, tag)`、`getPhysicalGroups(dim=-1)`（返回 `(dim, tag)` 列表）、`getEntitiesForPhysicalGroup(dim, tag)`、`getPhysicalGroupsForEntity(dim, tag)`、`removePhysicalGroups`。来源：`gmsh.h` 第 259–335 行；`gmsh.py` docstring（第 854–1062 行）。
- **[事实]** 内置 CAD（`.geo`）与 OCC 也各自有 `model.geo.addPhysicalGroup` / `model.occ` 实体级概念；OCC 建模后需 `synchronize()`，之后用模型级 `addPhysicalGroup` 绑定物理组（实测流程：`occ.add_box` → `occ.synchronize` → `model.addPhysicalGroup` → `mesh.generate`）。来源：`gmsh.h` 第 2824–2840 行；本机 Python 实测。
- **[事实]** API 也提供不落盘直接取网格：`model.mesh.getNodes`、`getElements`、`getElementsByType`、`getNodesForPhysicalGroup`；以及反向构造：`addNodes`、`addElements`、`addElementsByType`。来源：`gmsh.h` 第 900–1300 行。

### 4.5 兼容/演进选项对比

| 方案 | 做法 | 基于事实的利弊 | 风险/推断 |
|---|---|---|---|
| A. 保持 2.2 契约，由 Gmsh 强制写 2.2 | 调用方/集成层设置 `Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=1`；或 CLI `-format msh22` / `-setnumber` | 现有 parser 零改动即可读（已实测 2.2 ASCII 可由 CLI 与 API 写出；parser 支持的类型 15/1/2/3/4/5 与 Gmsh 一阶网格一致） | 实测部分物理组会丢单元、重复物理组会重复单元；`SaveAll=1` 会额外写点/线/面单元，parser 需能容忍/过滤；MSH2 一元素只能一个 physical tag（`PreserveNumberingMsh2` 说明） |
| B. 用 Gmsh 做格式转换（读任意输入 → 写 2.2） | 子进程 `gmsh in.msh -format msh22 -o out.msh -save`（已实测 4.2→2.2 成功），或 API `open/merge` + `option` + `write` | 输入格式（4.2/STEP/geo 等）由 Gmsh 解码，rust-fem 继续只维护 2.2 parser | 需要 Gmsh 可执行文件/库；转换环节要控制上述 SaveAll/重复组；每次转换是额外 I/O |
| C. 升级 parser 支持 MSH 4.x | 自行实现 4.1/4.2 parser，或引入 `mshio` 0.4.2（MIT，但仅 4.1 解析、只读、2020 后无更新） | 4.x 是 Gmsh 默认格式（5.0 默认 4.2）；实体/物理组表达更规范；`mshio` 只覆盖 4.1 | 4.2 为 5.0 新增（含 edges/faces/embedded entities，`$Nodes` 头 4 个整数），`mshio` 不支持；本仓库已有手写 2.2 parser 与测试，升级需处理 `$Entities`、实体→物理组映射、4.2 新计数格式；若仍需 MSH2 兼容则长期双 parser |
| D. 不落盘，直接经 API 交换网格 | 在进程内/通过桥接调用 `getNodes/getElements/getNodesForPhysicalGroup`，或反向 `addNodes/addElements` 把 rust-fem 网格交给 Gmsh 做后处理/可视化 | 避免文件格式问题；physical group 按 API 语义直接获取；`gmsh.h` 提供完整读写 API | 与 Gmsh 强耦合（进程内需链接 GPL 库；子进程不适用）；需要自建 IPC/序列化或用 Python/C 桥；对现有 `case.json` + 2.2 mesh 工作流改动大 |

---

## 5. 进程内调用 Gmsh API vs 子进程调用 `gmsh` CLI

### 5.1 线程安全

- **[事实]** Gmsh API 是**进程级全局状态**：`gmshInitialize` “must be called before any call to the other functions in the API”，`gmshFinalize` 用完后调用；没有 per-instance 上下文句柄。来源：`gmshc.h`、`gmsh.h`、`gmsh.py`。
- **[事实]** FLTK 函数明确限定主线程（`initialize/finalize/wait/update/run` “Can only be called in the main thread”），并提供 `awake/lock/unlock` 供其它线程通知/加锁更新 UI。来源：`gmsh.h` 第 4896–4956 行。
- **[事实]** 官方示例给出的并行模式：
  - `examples/api/multi_thread.py` 注释：“when Gmsh is compiled with OpenMP support the meshing pipeline is multi-threaded; the number of threads is governed by the `General.NumThreads` option (cf. multi_process.py for parallel meshing of independent models)”；脚本只做一次 `initialize/finalize`，在单个模型上设 `General.NumThreads=5`。
  - `examples/api/multi_process.py`：用 `multiprocessing.Process` 为每个独立模型各起一个进程，每个进程内单独 `gmsh.initialize() ... gmsh.finalize()`，注释“to mesh independent entities you can of course run multiple independent Gmsh processes as well (cf. multi_thread.py for actual parallel mesh generation)”。
  来源：Fossies 镜像的官方 `gmsh-4.15.2-source/examples/api/multi_thread.py`、`multi_process.py`（`https://fossies.org/linux/gmsh/examples/api/...`）。
- **[事实]** `rgmsh` README 警告同一进程并行测试会 crash，需要 `--test-threads=1`（§3.2）。Gmsh 邮件列表历史回复（2010）也称 Gmsh 不是线程安全（`http://www.geuz.org/pipermail/gmsh/2010/005200.html`，二手且年代久远）。来源：`rgmsh-0.1.2/README.md`；Geuzaine 邮件列表归档。
- **[推断]** 虽然 5.0 在局部（如 MathEval 字段）宣称 thread-safe（`CHANGELOG.txt`），但官方仍以“单进程内单实例 + 进程级 initialize/finalize + OpenMP 内部并行”为主轴；在同一个 Rust 进程内从多个线程并发调用 Gmsh API 没有文档保证，必须自行串行化（Mutex/专用线程），或像官方示例那样多进程。

### 5.2 崩溃隔离与错误处理

- **[事实]** 进程内：Gmsh 是 C++ 库（含 OCC 8.0.2、FLTK 1.4.5）。C API 以 `ierr` 返回错误（Python 层据此抛异常），`AbortOnError` 选项有 `4: exit` 取值（若被设置为 4，会直接退出宿主进程）；C++ 异常/abort/段错误无法被 Rust FFI 安全捕获。来源：`gmshc.h`；`gmsh -help_options`；`gmsh.py` `initialize`。
- **[事实]** 子进程：`gmsh` CLI 有退出码，崩溃只影响子进程；`-v int` 控制 verbosity，`-log filename` 可落日志，`-nopopup` 避免脚本弹窗；批处理参数包括 `-0/-1/-2/-3`、`-o`、`-format`、`-save`、`-parse_and_exit`、`-setnumber/-setstring`、`-string`、`-new/-merge/-open`、`-convert`、`-listen` 等。来源：`gmsh --help`。
- **[事实]** 取消/进度：C API 没有进度回调或取消函数（§2.6）；Python 封装只通过 `initialize(interruptible=True)` 把 SIGINT 设为 `SIG_DFL`（让 Ctrl-C 能中断进程）。子进程取消可以直接 kill 子进程并按需读取 stdout/stderr 或 `-log` 文件做进度推断。来源：`gmsh.py` 第 299–360 行；`gmsh.h` logger 与 callback 检查；`gmsh --help`。

### 5.3 macOS 应用包（app bundle）内的动态库依赖与分发复杂度

- **[事实]** Homebrew 的 `libgmsh.5.0.0.dylib` 依赖 40 个 Homebrew dylib（含 28 个 OCC、3 个 FLTK，闭合约 82.6 MB），且其 `LC_ID_DYLIB` 与所有依赖路径都是绝对 `/opt/homebrew/opt/...`；`gmsh` 可执行文件本身也直接链接 FLTK/OCC/libomp/metis 等。仅靠复制单个 dylib 或依赖用户机器上的 Homebrew 布局都无法让 `.app` 自包含。来源：§1.3 本机 `otool`/闭包统计；`LC_ID_DYLIB`/`otool -L`。
- **[事实]** 该 Homebrew bottle 为 arm64-only、`minos 27.0`、adhoc 签名（§1.3）。若要分发给更低版本 macOS 或 Intel 用户，需要自建 Gmsh 或使用官方 SDK 的对应架构构建。来源：`lipo -info`、`otool -l`、`codesign -dv`。
- **[事实]** macOS 动态库解析与打包要求：
  - `man dyld`：`@executable_path/`、`@loader_path/`（每个二进制相对自身路径解析）、`@rpath/`（由 `LC_RPATH` 列表解析）；安装路径以 `@rpath` 开头的 dylib 由链接时的 `-rpath` 定位。
  - Apple “Placing content in a bundle”：macOS app 中动态库属于 code content，必须放在 `Contents/Frameworks/`；放错位置可导致代码签名/公证问题。
  - `man codesign`：`--deep` 自 macOS 13.0 起弃用；嵌套代码（frameworks/helpers 等）需位于 `Contents/Frameworks` 等标准位置并分别签名。
  来源：本机 `man dyld`、`man codesign`；Apple 文档 “Placing content in a bundle”（`https://developer.apple.com/documentation/bundleresources/placing-content-in-a-bundle`，表格行 `framework, dynamic library | macOS | Contents/Frameworks/`）。
- **[事实]** `gmsh_ffi` 的 macOS 打包策略（可参考的实现）：把 `libgmsh.dylib` 的 install name 改为 `@rpath/libgmsh.dylib`，复制到可执行文件所在目录，并在最终二进制加 `-Wl,-rpath,@loader_path`；其构建脚本只复制 `libgmsh` 自身，不复制 OCC/FLTK（因为它下载官方 SDK 4.15.2，**[推断]** 官方 SDK 的 dylib 预期自带/静态包含其依赖或只依赖系统库——这一点本机无法验证，因为 `gmsh.info` 不可达）。来源：`gmsh_ffi-0.2.2/build.rs` 第 330–380 行。
- **[事实]** Gmsh 官方构建支持禁用 FLTK/OCC 等组件（`README.txt`：“you could run cmake -DENABLE_FLTK=0 .. to build a version of Gmsh without the FLTK graphical interface”；“Support for boolean operations ... requires OpenCASCADE 6.9 or higher”）。来源：`/opt/homebrew/opt/gmsh/README.txt`。
- **[推断]** 自包含分发有两档成本：
  1) 依赖用户自行安装 Homebrew Gmsh：最省事，但要求用户有 Homebrew + macOS 27 arm64，且每次升级可能破坏 ABI/路径；
  2) 打包进 `.app`：需把 gmsh 可执行文件与全部依赖 dylib（子进程形态）或 libgmsh + 全部依赖（进程内形态）放进 `Contents/MacOS` / `Contents/Frameworks`，用 `install_name_tool` 改写为 `@loader_path`/`@rpath`，逐个签名并公证；或自建精简 Gmsh（如禁用 FLTK，甚至禁用 OCC，若只需网格生成 + 2.2 输出）并静态/动态集成，体积与签名工作量显著下降但需要构建流水线。

### 5.4 对比结论表

| 维度 | 进程内（C/C++ API / FFI / Python 嵌入） | 子进程（`gmsh` CLI） |
|---|---|---|
| 线程安全 | 全局 initialize/finalize + 主线程 FLTK 约束；官方并行示例用进程；需自行串行化（[推断] 并发调用无保证） | 每进程天然隔离；可并行多个进程（官方 `multi_process.py`）；单进程内 OpenMP 可用 `General.NumThreads` |
| 崩溃隔离 | Gmsh/OCC/FLTK 崩溃或 `AbortOnError=4` 会拖垮宿主 | 子进程崩溃仅返回非零退出码，宿主可恢复 |
| 进度/取消 | 无进度/取消回调；只能靠 logger 轮询；Python 层 SIGINT 仅设默认处理 | 可流式读 stdout/stderr 或 `-log`；取消可 kill 进程；`-v` 控制日志级别 |
| macOS 打包 | 需 libgmsh + 40 dylib（Homebrew 形态 82.6 MB 闭包）或官方 SDK；安装名/签名/公证工作 | 需 `gmsh` 可执行文件 + 同样依赖或 SDK；可单独放 `Contents/MacOS`，仍需签名/公证 |
| GUI 集成 | 可用 `fltk.run()` 在主线程起独立 FLTK 窗口；或用 `graphics.drawInCurrentContext` 画进自己的 OpenGL 3.3 上下文（无 Gmsh 控件） | 直接启动 `gmsh` GUI 作为独立窗口/进程；宿主 UI 不受 FLTK 影响 |
| 交互能力 | 完整 API（model/mesh/occ/view/physical/option/logger），可实时读写内存网格 | CLI/`.geo` 脚本/`-string` + 文件输入输出；无法直接共享内存对象 |
| 许可耦合 | 链接 Gmsh → GPL 组合（见 §6） | 独立程序调用边界更清晰（见 §6）；但若随 app 分发 Gmsh 二进制仍需履行 GPL 分发义务 |

来源：上述各小节引用；表格为对事实的汇总。

---

## 6. Gmsh 许可证与集成/分发方式的影响

### 6.1 Gmsh 自身许可（一手文本）

- **[事实]** `/opt/homebrew/Cellar/gmsh/5.0.0_1/LICENSE.txt` 开头原文：
  > “Gmsh is provided under the terms of the GNU General Public License (GPL), Version 2 or later, with the following exception: The copyright holders of Gmsh give you permission to combine Gmsh with code included in the standard release of Netgen ..., METIS ..., OpenCASCADE ..., and ParaView ..., as well as the Blossom IV and Concorde codes in contrib/blossom ..., contrib/BoundaryLayers, contrib/discreteCADModeler, contrib/DualMesh, contrib/NonConformalRefinement and contrib/webapp under their respective licenses...”
  例外仅涉及与这些第三方组件组合时按各自 license 处理，**并未**给出“允许闭源/专有程序链接 Gmsh”的例外。来源：`LICENSE.txt` 第 1–22 行。
- **[事实]** `README.txt`：“Gmsh ... is distributed under the terms of the GNU General Public License, Version 2 or later, with an exception to allow for easier linking with external libraries.” Homebrew formula `license "GPL-2.0-or-later"`。来源：`README.txt`；`gmsh.rb`；`brew info gmsh`。
- **[事实]** 打包元数据存在不一致：Homebrew 安装的 `lib/gmsh-5.0.0.dev20261218.dist-info/METADATA` 写 `License: AGPLv3+` 与 `Classifier: License :: OSI Approved :: GNU Affero General Public License v3 or later (AGPLv3+)`，而同一安装中的 `LICENSE.txt`、`README.txt`、`gmsh -info`、Homebrew formula 均为 GPL-2.0-or-later。来源：本机 `METADATA` 与 `LICENSE.txt` 对比。**[推断]** 应以发行包内 `LICENSE.txt` 为准（或让法务确认打包元数据是否陈旧），但这是需要记录的许可不确定点。
- **[事实]** Gmsh 构建启用的 contrib 组件各有许可（`share/doc/gmsh/licenses/README.txt`）：`hxt` 为 “GNU General Public License (GPL) v. 2 or later, with exception for linking with Gmsh under Gmsh license”；`BoundaryLayers`、`discreteCADModeler`、`DualMesh`、`NonConformalRefinement`、`webapp` 为 AGPL v3 or later；`metis` Apache 2.0；`eigen` MPL 2.0（少数文件 BSD/Apache）；`Netgen` LGPL 2.1；`MathEx` LGPL 2.1 or later（静态链接例外）；`gmm` LGPL 3+；`bamg` LGPL 2.1+；`voro++` BSD；`tinyxml2` Zlib；`blossom` 学术使用限制（仅限 Gmsh 系统内使用）。本机 `gmsh -info` 的 Build options 含 Hxt、Blossom、BoundaryLayers、DiscreteCAD、DualMesh、NonConformalRefinement、Metis、OpenCASCADE、Fltk、Gmm。来源：`share/doc/gmsh/licenses/README.txt`；`gmsh -info`。

### 6.2 OpenCASCADE 与 FLTK 许可

- **[事实]** OpenCASCADE 8.0.2：`README.md` 写明 “Open CASCADE Technology is free software ... under the terms of the GNU Lesser General Public License version 2.1 ..., with a special exception defined in `OCCT_LGPL_EXCEPTION.txt`”，并注明“Alternatively, Open CASCADE Technology may be used under the terms of the Open CASCADE commercial license or a contractual agreement.” `brew info opencascade` 标注 `License: LGPL-2.1-only`。来源：`/opt/homebrew/Cellar/opencascade/8.0.2/README.md`；`brew info opencascade`。
- **[事实]** `OCCT_LGPL_EXCEPTION.txt` 内容：作为 LGPL 2.1 的例外，允许 “object code (i.e. not a source) form of a ‘work that uses the Library’ ... incorporate material from a header file that is part of the Library”，条件是 “give prominent notice in supporting documentation ...”。该例外只覆盖头文件内联/模板材料的对象码，不是一般性的专有链接豁免。来源：`/opt/homebrew/Cellar/opencascade/8.0.2/share/doc/opencascade/OCCT_LGPL_EXCEPTION.txt`。
- **[事实]** FLTK 1.4.5：`brew info fltk` 标注 `License: LGPL-2.0-only WITH FLTK-exception`；`COPYING` 为 “FLTK License”，基于 LGPL 附加若干例外，包括例外 3：“Static linking of applications and widgets to the FLTK library does not constitute a derivative work and does not require the author to provide source code for the application or widget...”。来源：`brew info fltk`；`/opt/homebrew/Cellar/fltk/1.4.5/COPYING`。
- **[推断]** 若在 macOS 上与 Homebrew `libgmsh.dylib` 动态链接，OCC/FLTK 作为其动态依赖随 Gmsh 一起分发；它们的 LGPL 条款要求允许用户替换/重链接这些库（动态链接天然满足，但需保留许可声明与库文件可替换性），而 Gmsh 本体的 GPL 义务仍是主导因素。若自建 Gmsh 并静态链接 OCC/FLTK，需同时满足 LGPL 重链接要求与 FLTK 静态链接例外。

### 6.3 GPL 对不同集成/分发方式的影响（依据 GNU 官方 FAQ）

以下为 GNU 项目官方 FAQ（`https://www.gnu.org/licenses/gpl-faq.html`，本机 `curl` 抓取原文）的直接表述（**[事实]**），随后给出 **[推断]** 的应用分析：

- **[事实]** `#GPLStaticVsDynamic`：“Linking a GPL covered work statically or dynamically with other modules is making a combined work based on the GPL covered work. Thus, the terms and conditions of the GNU General Public License cover the whole combination.”
- **[事实]** `#LinkingWithGPL`：“If you link a GPL-covered program with your code, you must release your program under a license compatible with the GPL ... The combination itself is then available under those GPL versions.”
- **[事实]** `#GPLPlugins`：“A main program that uses simple fork and exec to invoke plug-ins and does not establish intimate communication between them results in the plug-ins being a separate program.” 但“If the main program dynamically links plug-ins, and they make function calls to each other and share data structures, we believe they form a single combined program ... Using shared memory to communicate with complex data structures is pretty much equivalent to dynamic linking.”
- **[事实]** `#GPLOutput` / `#WhatCaseIsOutputGPL`：“when a program translates its input into some other form, the copyright status of the output inherits that of the input it was generated from”；“The output of a program is not, in general, covered by the copyright on the code of the program.”
- **[事实]** `#GPLInProprietarySystem`：“You cannot incorporate GPL-covered software in a proprietary system.”

**[推断] 对三种集成方式的影响（不构成法律意见，分发前应经法务确认）：**

1. **直接链接 `libgmsh` dylib/静态库（进程内 C/C++ API、Rust FFI 如 `gmsh_ffi`/`gmsh-sys`/`sys-gmsh`）**
   - 依 FSF FAQ `#GPLStaticVsDynamic` 与 `#LinkingWithGPL`，动态链接与静态链接同样构成 combined work，整个应用需按 GPL-2.0-or-later 兼容许可发布并提供对应源码。
   - Gmsh 的 linking exception 仅针对 Netgen/METIS/OCC/ParaView 等第三方代码组合，不豁免应用本身；因此闭源桌面应用**不能**直接链接 Gmsh（除非取得版权方另行商业授权，Gmsh 未见官方商业授权说明）。
   - 当前 `rust-fem` 工作树根目录没有 `LICENSE` 文件，`Cargo.toml` 也没有 `license` 字段（**[事实]** 实测），即当前默认“保留所有权利”；若要走进程内链接路线，必须先明确项目许可并采用 GPL 兼容方案（例如整体 GPL-2.0-or-later），且注意 `Apache-2.0` 与 `GPL-2.0-only` 不兼容、与 `GPL-2.0-or-later`（可选 GPLv3）才兼容（**[推断]**，按 FSF 兼容性列表）。
2. **子进程调用 `gmsh` CLI（简单 fork/exec + 文件/命令参数，不共享复杂内存结构）**
   - 依 `#GPLPlugins`，“simple fork and exec” 且无“intimate communication”时，Gmsh 被视为独立程序，调用方不因此被要求 GPL（**[推断]**）。
   - 边界情形：若通过共享内存/复杂数据结构/双向私有协议与 Gmsh 进程紧密耦合，FAQ 认为可能构成单一组合程序；文件交换与命令行参数是最保守的隔离方式（**[推断]**）。
   - 若把 `gmsh` 可执行文件及其依赖库打包进 `.app` 分发，仍是在分发 GPL 程序：必须随附 GPL 许可文本、提供 Corresponding Source（或书面源码提供要约），并满足 Gmsh 及其 contrib 组件（含 AGPL 组件如 BoundaryLayers/DualMesh 等，若构建包含）的许可义务（**[推断]**，依据 GPL 分发条款与 `licenses/README.txt`）。
   - 若只依赖用户自行安装的 Homebrew Gmsh，则分发义务主要在 Homebrew Gmsh 分发方；应用侧只需不链接 Gmsh（**[推断]**）。
3. **仅使用 Gmsh 的输出（如把 Gmsh 当转换器/网格生成器，读其输出的 `.msh`/`.vtu` 文件）**
   - 依 `#GPLOutput`/`#WhatCaseIsOutputGPL`，程序输出（网格文件等）通常不继承程序代码的 GPL；输出继承的是输入数据的版权状态。调用方读取输出文件不构成链接，因此对调用方代码许可无 GPL 传染（**[推断]**）。
   - 注意：若把 Gmsh 的源码/脚本片段（`Gmsh` 标准库脚本、`onelab.py` 等）复制进自己的分发物，则这些副本仍受 GPL 约束（**[推断]**）。

### 6.4 许可相关行动要点

- **[事实]** Gmsh 为 GPL-2.0-or-later（`LICENSE.txt`），不是 LGPL；FLTK 为 LGPL-2.0 + FLTK exception；OCC 为 LGPL-2.1 + OCCT exception（且可商业授权）。
- **[推断]** 若 `rust-fem` 桌面前处理器目标是闭源/商业分发：应选择**子进程调用 + 文件交换**（或仅将 Gmsh 作为用户可选的外部工具，不随包捆绑），避免进程内链接 `libgmsh`/`gmsh_ffi`；若接受 GPL 开源分发：可进程内链接，并把 OCC/FLTK 的动态链接与许可声明一并处理。
- **[推断]** 需要法务确认的两点：Python wheel 元数据 `AGPLv3+` 与 `LICENSE.txt` `GPL-2.0-or-later` 的差异；以及自建/打包 Gmsh 时启用的 AGPL 组件（BoundaryLayers/DualMesh/NonConformalRefinement/webapp）是否可接受。

---

## 7. Implications for decision tickets

> 以下每条明确标注 [事实]（基于前文来源/实测）或 [推断]（决策建议）。

1. **[事实]** 本机环境固定为 Homebrew Gmsh 5.0.0_1（`5.0.0-git`）、arm64-only、macOS 27.0+、含 OCC 8.0.2 + FLTK 1.4.5，产出 `libgmsh.5.0.0.dylib`（20.5 MB）+ `libgmsh.a`（45 MB）+ 头文件 `gmsh.h`/`gmshc.h` + `gmsh.py`；无 `gmsh.pc`；libgmsh 的 40 个 Homebrew 运行时依赖闭包约 82.6 MB。
   **[推断]** 决策票应明确“是否只支持 macOS arm64 / 自建 Gmsh / 依赖用户自装 Homebrew”这一分发前提；若需支持 Intel 或旧版 macOS，Homebrew bottle 不可直接用，必须另建 Gmsh。

2. **[事实]** 官方没有 Rust API；Rust 生态现有方案均不理想：`gmsh-sys`/`rgmsh`（2019，已归档/陈旧，4.4 绑定）、`sys-gmsh`（2025，4.12.1 绑定，README 声明仅 Linux）、`gmsh_ffi`（2026，绑定 4.15.2，构建期从 gmsh.info 下载 SDK、无校验和、无系统库开关，且与 5.0.0 版本不匹配，仅 181 次下载）。
   **[推断]** 若选择进程内 FFI，不应直接依赖现成 crate 的默认行为；更可控的路径是：在仓库内以本地 `gmshc.h`（5.0.0）生成最小 bindgen 绑定（或手写所需 C 函数绑定）并自行管理链接路径/rpath，且锁定 Gmsh 版本；或者使用子进程避免 FFI 绑定维护。

3. **[事实]** 现有 parser 只接受 Gmsh 2.2 ASCII（类型 15/1/2/3/4/5，单 physical tag/元素，拒绝 4.x/二进制/高阶）；Gmsh 5.0 默认写 4.2；本机实测 `gmsh in.msh -format msh22 -o out.msh -save` 及 API `Mesh.MshFileVersion=2.2` 都能输出合法 2.2；但默认 `Mesh.SaveAll=0` 会在“部分物理组”时丢弃未分组元素，重复物理组会在 2.2 产生重复元素。
   **[推断]** 短期最小改动方案：集成层强制 Gmsh 输出 `Mesh.MshFileVersion=2.2`、`Mesh.Binary=0`、`Mesh.SaveAll=1`（或要求全模型 physical group），并让 parser 做元素去重与点/线/面非目标单元过滤；同时加一条“4.x 文件报清晰错误/可选自动转换”的 UX。中期若要让用户直接打开 Gmsh 默认输出，应升级 parser 支持 4.1/4.2（`mshio` 仅覆盖 4.1、只读，4.2 需自研或等待更新）。

4. **[事实]** 进程内与子进程在许可、线程安全、崩溃隔离、进度/取消、macOS 打包上差异显著（§5、§6）：进程内链接 Gmsh 构成 GPL combined work（FSF FAQ）；官方并行示例用多进程；C API 无进度/取消回调；Homebrew `libgmsh` 依赖 40 个绝对路径 dylib 且 adhoc 签名。
   **[推断]** 建议决策票优先采用**子进程调用 `gmsh` CLI（文件/命令交互）**作为默认架构：满足 GPL 隔离、崩溃隔离、可 kill 取消、可通过 stdout/`-log` 展示进度，并让 Rust 应用无需维护 C FFI 绑定；只有在项目明确采用 GPL 兼容许可、且需要实时内存网格/`graphics.drawInCurrentContext` 嵌入渲染时，才考虑进程内 FFI。

5. **[事实]** Gmsh 自带 FLTK GUI 只能在其主线程运行（`fltk.run()` 阻塞事件循环），没有把 FLTK 嵌入其它 GUI 工具包窗口的 API；但官方 `gmsh::graphics::drawInCurrentContext` 明确支持“把 Gmsh 图形嵌入其它工具包创建的窗口”（需调用方 OpenGL 3.3/ES 3.0 上下文，且不含 Gmsh 控件）。
   **[推断]** 决策票在 GUI 方案上应区分两种集成度：
   - 轻量集成：把 `gmsh` 作为独立 GUI 程序启动/切回（简单、许可与崩溃隔离好，但 UI 不统一）；
   - 深度集成：进程内嵌入 + `drawInCurrentContext` 自绘视口（需要 GPL 许可 + OpenGL 集成 + 单线程串行化，成本高）。
   不建议假设可以把 Gmsh FLTK 面板嵌入 Tauri/egui/Slint/AppKit 窗口。

6. **[事实]** 许可：Gmsh `LICENSE.txt` 为 GPL-2.0-or-later + 仅针对 Netgen/METIS/OCC/ParaView 等的组合例外；OCC 为 LGPL-2.1 + OCCT header exception（可商业授权）；FLTK 为 LGPL-2.0 + FLTK 静态链接例外；Python 包 METADATA 另写 AGPLv3+（与 LICENSE.txt 不一致）；当前 `rust-fem` 仓库未声明 LICENSE。
   **[推断]** 决策票需先回答“项目是否以 GPL-2.0-or-later 开源发布”：
   - 若否（闭源/未定/兼容 MIT 等）：只能走子进程/输出文件边界，不可链接 `libgmsh`/`gmsh_ffi`；
   - 若是：可进程内集成，但仍需保留 Gmsh/OCC/FLTK 及其 contrib 组件（含 AGPL 组件）的许可与源码分发合规；无论如何，若把 Gmsh 二进制打进 `.app`，都需把 GPL 文本、源码获取方式与（动态库形式下的）可替换性纳入安装包与公证流程。

7. **[事实]** macOS `.app` 打包要求动态库放 `Contents/Frameworks/` 并签名；`@loader_path`/`@rpath` 语义见 `man dyld`；`codesign --deep` 已弃用，嵌套代码需分别签名。
   **[推断]** 决策票应把“分发形态”单列：若采用子进程 + 捆绑 Gmsh，需要产出 `Contents/MacOS/gmsh` + `Contents/Frameworks/*.dylib`（改写 install name 为 `@loader_path/../Frameworks/...`）、签名与公证脚本；若采用系统已装 Gmsh，则定义探测逻辑（`which gmsh`、版本检查、`gmsh -info` 解析 OCC/FLTK 可用性）与缺失时的引导 UI。

---

## 来源清单

**本机文件/命令（Homebrew Gmsh 5.0.0_1，macOS 27.3 arm64，2026-12-27 实测）**

- `/opt/homebrew/opt/gmsh/include/gmsh.h`（C++ API v5.0.0）
- `/opt/homebrew/opt/gmsh/include/gmshc.h`（C API v5.0.0）
- `/opt/homebrew/opt/gmsh/lib/gmsh.py`（Python API v5.0.0）
- `/opt/homebrew/opt/gmsh/lib/gmsh-5.0.0.dev20261218.dist-info/METADATA`
- `/opt/homebrew/opt/gmsh/LICENSE.txt`、`README.txt`、`CHANGELOG.txt`
- `/opt/homebrew/opt/gmsh/share/doc/gmsh/licenses/README.txt`、`CREDITS.txt`
- `/opt/homebrew/opt/gmsh/.brew/gmsh.rb`（Homebrew formula）
- `/opt/homebrew/opt/gmsh/share/gmsh/gmshConfig.cmake`、`gmshTargets.cmake`
- `/opt/homebrew/Cellar/opencascade/8.0.2/README.md`、`share/doc/opencascade/OCCT_LGPL_EXCEPTION.txt`
- `/opt/homebrew/Cellar/fltk/1.4.5/COPYING`
- 命令输出：`gmsh --version`、`gmsh -info`、`gmsh --help`、`gmsh -help_options`、`brew info gmsh`、`brew info opencascade`、`brew info fltk`、`otool -L/-l`、`nm -gU`、`lipo -info`、`codesign -dv`、`man dyld`、`man dlopen`、`man codesign`
- 临时目录实测：2.2/4.2 文件写出与转换、partial/duplicate physical group 行为、Python API 进程内调用、依赖闭包统计

**crates.io / GitHub（2026-12-27 抓取）**

- `https://crates.io/api/v1/crates?q=gmsh`、`/api/v1/crates/{gmsh-sys,rgmsh,sys-gmsh,gmsh_ffi,mshio}` 及 `/versions`、`/dependencies`
- crate tarball 源码：`gmsh-sys-0.1.2`、`rgmsh-0.1.2`、`sys-gmsh-0.1.1`、`gmsh_ffi-0.2.2`、`mshio-0.4.2`（Cargo.toml、build.rs、README、src/*）
- `https://api.github.com/repos/mxxo/gmsh-sys`、`https://api.github.com/repos/TileHalo/gmsh-rs`
- `https://docs.rs/gmsh_ffi/0.2.2/gmsh_ffi/`

**官方文档 / 标准 / 许可证**

- Gmsh Reference Manual（5.0.0 / 4.15.2）：`https://gmsh.info/doc/texinfo/gmsh.html`、`https://gmsh.info/dev/doc/texinfo/gmsh.html`、`http://www.gmsh.info/doc/texinfo/gmsh.txt`
- Gmsh 官方 GitLab：`https://gitlab.onelab.info/gmsh/gmsh/`（`api/gmsh.h`、`api/gmshc.h`、`api/gmsh.py`、`api/gen.py`、`examples/api/multi_thread.py`、`examples/api/multi_process.py`）；本机访问超时，示例文本经 Fossies 镜像 `https://fossies.org/linux/gmsh/examples/api/` 读取（源包 gmsh-4.15.2-source），参考手册条目经 web_search 检索
- GNU GPL FAQ：`https://www.gnu.org/licenses/gpl-faq.html`（锚点 `#GPLStaticVsDynamic`、`#LinkingWithGPL`、`#GPLPlugins`、`#GPLOutput`、`#WhatCaseIsOutputGPL`、`#GPLInProprietarySystem`）
- Apple Developer Documentation：“Placing content in a bundle”：`https://developer.apple.com/documentation/bundleresources/placing-content-in-a-bundle`（及 JSON 数据源 `https://developer.apple.com/tutorials/data/documentation/bundleresources/placing-content-in-a-bundle.json`）

**仓库文件（本工单 worktree）**

- `src/mesh/gmsh.rs`（2.2 parser 及其测试）
- `Cargo.toml`（未声明 license 字段）
