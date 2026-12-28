// Two stacked 1 m x 1 m 2D blocks with separate (coincident) interface nodes.
// Lower block [0,1] x [0,1] is the master body; upper block [0,1] x [1,2] is
// the slave body. The interface at y = 1 uses distinct points/lines so the
// master top edge (`master-top`) and slave bottom edge (`slave-bottom`) are
// independent boundary physical groups suitable for an explicit contact pair.
// Each block is 1 Quad4 element wide (x) and 2 Quad4 elements high (y).
// Physical group names match examples/contact_compression_2d/case.json.
lc = 0.5;

// Lower (master) block, counter-clockwise.
Point(1) = {0, 0, 0, lc};
Point(2) = {1, 0, 0, lc};
Point(3) = {1, 1, 0, lc};
Point(4) = {0, 1, 0, lc};
// Upper (slave) block, counter-clockwise; points 5/6 duplicate 4/3 coordinates.
Point(5) = {0, 1, 0, lc};
Point(6) = {1, 1, 0, lc};
Point(7) = {1, 2, 0, lc};
Point(8) = {0, 2, 0, lc};

Line(1) = {1, 2};
Line(2) = {2, 3};
Line(3) = {3, 4};
Line(4) = {4, 1};
Curve Loop(1) = {1, 2, 3, 4};
Plane Surface(1) = {1};

Line(5) = {5, 6};
Line(6) = {6, 7};
Line(7) = {7, 8};
Line(8) = {8, 5};
Curve Loop(2) = {5, 6, 7, 8};
Plane Surface(2) = {2};

Transfinite Curve {1, 3, 5, 7} = 2;
Transfinite Curve {2, 4, 6, 8} = 3;
Transfinite Surface {1};
Transfinite Surface {2};
Recombine Surface {1};
Recombine Surface {2};

Physical Curve("bottom", 1) = {1};
Physical Curve("top", 2) = {7};
Physical Curve("left", 3) = {4, 8};
Physical Curve("right", 4) = {2, 6};
Physical Curve("master-top", 5) = {3};
Physical Curve("slave-bottom", 6) = {5};
Physical Surface("master-domain", 10) = {1};
Physical Surface("slave-domain", 20) = {2};
