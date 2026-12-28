# 4C-02: Contact topology, AABB broad-phase, and NTS gap/projection

**Status:** ready-for-agent

**Blocked by:** 4C-01

**What to build:**
Implement reference-geometry contact surface extraction from `MeshTopology` (2D Line2 edges, 3D Tri3/Quad4 faces; outward master normals), deterministic AABB broad-phase over reference master geometry with a documented search margin, and narrow-phase NTS projection/gap computation for candidate slave boundary nodes.

**Acceptance criteria:**
- [ ] Master/slave boundary cells resolve to master segments/faces and unique slave nodes; unsupported surface topologies or missing owner orientation return structured errors.
- [ ] AABB broad phase returns a deterministic candidate set and passes near-miss/overlap fixtures; no new heavy geometry dependency is added to core.
- [ ] NTS projection/gap follows the documented clamped closest-point convention, uses reference master normal, and returns penetration/gap for interior and boundary/corner cases.
- [ ] Contact pair data structures are independent per pair and deterministic; no self-contact or automatic global pairing occurs.
- [ ] Unit tests cover broad-phase parity vs brute force on fixtures, projection/gap geometry, orientation, and malformed meshes.
