// 4 m x 1 m plane-strain J2 plastic cantilever beam, 16 x 4 structured Quad4 mesh.
// Physical group names match examples/cantilever_plastic_2d/case.json.
Point(1) = {0, 0, 0, 0.25};
Point(2) = {4, 0, 0, 0.25};
Point(3) = {4, 1, 0, 0.25};
Point(4) = {0, 1, 0, 0.25};
Line(1) = {1, 2};
Line(2) = {2, 3};
Line(3) = {3, 4};
Line(4) = {4, 1};
Curve Loop(1) = {1, 2, 3, 4};
Plane Surface(1) = {1};
Transfinite Curve {1, 3} = 17;
Transfinite Curve {2, 4} = 5;
Transfinite Surface {1};
Recombine Surface {1};
Physical Curve("bottom", 1) = {1};
Physical Curve("right", 2) = {2};
Physical Curve("top", 3) = {3};
Physical Curve("left", 4) = {4};
Physical Surface("domain", 10) = {1};
