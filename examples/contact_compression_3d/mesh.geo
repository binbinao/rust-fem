// Two stacked 1 m x 1 m x 1 m 3D Hex8 blocks with separate (coincident)
// interface nodes at z = 1. Lower block [0,1]^2 x [0,1] is the master body;
// upper block [0,1]^2 x [1,2] is the slave body. The interface uses distinct
// points/faces so the master top face (`master-top`) and slave bottom face
// (`slave-bottom`) are independent boundary physical groups for an explicit
// contact pair. Each block is 1 Hex8 element across x and y, 2 elements high
// in z. Physical group names match examples/contact_compression_3d/case.json.
lc = 0.5;

// Lower (master) block corners z = 0 and z = 1.
Point(1) = {0, 0, 0, lc};
Point(2) = {1, 0, 0, lc};
Point(3) = {1, 1, 0, lc};
Point(4) = {0, 1, 0, lc};
Point(5) = {0, 0, 1, lc};
Point(6) = {1, 0, 1, lc};
Point(7) = {1, 1, 1, lc};
Point(8) = {0, 1, 1, lc};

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

Transfinite Curve {1, 3, 5, 7} = 2;
Transfinite Curve {2, 4, 6, 8} = 2;
Transfinite Curve {9, 10, 11, 12} = 3;
Transfinite Surface {1, 2, 3, 4, 5, 6};
Recombine Surface {1, 2, 3, 4, 5, 6};
Transfinite Volume {1};

// Upper (slave) block corners z = 1 and z = 2; points 13..16 duplicate 5..8
// coordinates so the two blocks share no topological interface entities.
Point(13) = {0, 0, 1, lc};
Point(14) = {1, 0, 1, lc};
Point(15) = {1, 1, 1, lc};
Point(16) = {0, 1, 1, lc};
Point(17) = {0, 0, 2, lc};
Point(18) = {1, 0, 2, lc};
Point(19) = {1, 1, 2, lc};
Point(20) = {0, 1, 2, lc};

Line(13) = {13, 14};
Line(14) = {14, 15};
Line(15) = {15, 16};
Line(16) = {16, 13};
Line(17) = {17, 18};
Line(18) = {18, 19};
Line(19) = {19, 20};
Line(20) = {20, 17};
Line(21) = {13, 17};
Line(22) = {14, 18};
Line(23) = {15, 19};
Line(24) = {16, 20};

Curve Loop(7) = {13, 14, 15, 16};
Curve Loop(8) = {17, 18, 19, 20};
Curve Loop(9) = {13, 22, -17, -21};
Curve Loop(10) = {-15, 23, 19, -24};
Curve Loop(11) = {-16, 24, 20, -21};
Curve Loop(12) = {14, 23, -18, -22};
Plane Surface(7) = {7};
Plane Surface(8) = {8};
Plane Surface(9) = {9};
Plane Surface(10) = {10};
Plane Surface(11) = {11};
Plane Surface(12) = {12};
Surface Loop(2) = {7, 8, 9, 10, 11, 12};
Volume(2) = {2};

Transfinite Curve {13, 15, 17, 19} = 2;
Transfinite Curve {14, 16, 18, 20} = 2;
Transfinite Curve {21, 22, 23, 24} = 3;
Transfinite Surface {7, 8, 9, 10, 11, 12};
Recombine Surface {7, 8, 9, 10, 11, 12};
Transfinite Volume {2};

Physical Surface("bottom", 1) = {1};
Physical Surface("top", 2) = {8};
Physical Surface("left", 3) = {5, 11};
Physical Surface("right", 4) = {6, 12};
Physical Surface("front", 5) = {3, 9};
Physical Surface("back", 6) = {4, 10};
Physical Surface("master-top", 7) = {2};
Physical Surface("slave-bottom", 8) = {7};
Physical Volume("master-domain", 10) = {1};
Physical Volume("slave-domain", 20) = {2};
