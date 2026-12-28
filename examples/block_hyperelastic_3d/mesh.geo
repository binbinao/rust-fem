// 1 m x 1 m x 1 m 3D Neo-Hookean block, 4 x 4 x 4 structured Hex8 mesh.
// Physical group names match examples/block_hyperelastic_3d/case.json.
Point(1) = {0, 0, 0, 0.25};
Point(2) = {1, 0, 0, 0.25};
Point(3) = {1, 1, 0, 0.25};
Point(4) = {0, 1, 0, 0.25};
Point(5) = {0, 0, 1, 0.25};
Point(6) = {1, 0, 1, 0.25};
Point(7) = {1, 1, 1, 0.25};
Point(8) = {0, 1, 1, 0.25};

Line(1) = {1, 2};
Line(2) = {2, 3};
Line(3) = {3, 4};
Line(4) = {4, 1};
Line(5) = {5, 6};
Line(6) = {6, 7};
Line(7) = {7, 8};
Line(8) = {8, 5};
Line(9) = {1, 5};
Line(10) = {2, 6};
Line(11) = {3, 7};
Line(12) = {4, 8};

Curve Loop(1) = {1, 2, 3, 4};
Curve Loop(2) = {5, 6, 7, 8};
Curve Loop(3) = {1, 10, -5, -9};
Curve Loop(4) = {-3, 11, 7, -12};
Curve Loop(5) = {-4, 12, 8, -9};
Curve Loop(6) = {2, 11, -6, -10};
Plane Surface(1) = {1};
Plane Surface(2) = {2};
Plane Surface(3) = {3};
Plane Surface(4) = {4};
Plane Surface(5) = {5};
Plane Surface(6) = {6};
Surface Loop(1) = {1, 2, 3, 4, 5, 6};
Volume(1) = {1};

Transfinite Curve {1, 3, 5, 7} = 5;
Transfinite Curve {2, 4, 6, 8} = 5;
Transfinite Curve {9, 10, 11, 12} = 5;
Transfinite Surface {1, 2, 3, 4, 5, 6};
Recombine Surface {1, 2, 3, 4, 5, 6};
Transfinite Volume {1};

Physical Surface("left", 1) = {5};
Physical Surface("right", 2) = {6};
Physical Point("origin", 3) = {1};
Physical Point("y_axis", 4) = {4};
Physical Volume("domain", 10) = {1};
