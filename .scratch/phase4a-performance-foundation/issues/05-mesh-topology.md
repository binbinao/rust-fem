# 4A-05: `MeshTopology` and unified boundary integration

**Status:** ready-for-agent

**Blocked by:** 4A-02

**What to build:**
Add a derived `MeshTopology` index beside `Mesh` with node↔cell adjacency, face/edge→owner domain cell(s), boundary outward normals, face/edge characteristic sizes, and duplicate-node detection. Route existing boundary quadrature/traction integration through the shared topology helpers. Do not mutate `Mesh`.

**Acceptance criteria:**
- [ ] Topology correctly resolves node→cells, boundary edge/face owners, outward normals, and edge/face sizes on 2D/3D fixtures; ambiguous/missing owners return structured errors for callers that require ownership.
- [ ] Duplicate-node queries are deterministic and tested.
- [ ] Existing boundary traction/load integration produces the same results within existing test tolerances, using shared topology where applicable.
- [ ] Original `Mesh` nodes/cells/physical groups remain unchanged; existing tests and Python oracle pass.
- [ ] Topology API is suitable for future shell surface/contact queries without adding a second mesh adjacency implementation.
