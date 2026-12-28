// 1 m x 1 m flat Quad4 shell plate in the z = 0 plane (3D reference coordinates),
// 8 x 8 structured mesh. Quad4 node ordering is counter-clockwise in the x-y plane,
// so the element local positive normal is +z (direction of positive shell.pressure).
// Physical group names match examples/shell_plate_quad4/case.json.
lc = 0.125;
Point(1) = {0, 0, 0, lc};
Point(2) = {1, 0, 0, lc};
Point(3) = {1, 1, 0, lc};
Point(4) = {0, 1, 0, lc};
Line(1) = {1, 2};
Line(2) = {2, 3};
Line(3) = {3, 4};
Line(4) = {4, 1};
Curve Loop(1) = {1, 2, 3, 4};
Plane Surface(1) = {1};
Transfinite Curve {1, 3} = 9;
Transfinite Curve {2, 4} = 9;
Transfinite Surface {1};
Recombine Surface {1};
Physical Curve("bottom", 1) = {1};
Physical Curve("right", 2) = {2};
Physical Curve("top", 3) = {3};
Physical Curve("left", 4) = {4};
Physical Surface("domain", 10) = {1};
