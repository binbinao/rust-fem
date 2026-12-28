// 3D notched block phase-field fracture example: 1.0 m x 0.5 m x 0.5 m,
// structured Hex8 mesh split into four boxes so the mid-height crack plane
// x in [0, 0.25], z = 0.25 is an internal Physical Surface named "crack".
// Physical group names match examples/notched_block_phase_field_3d/case.json.

// Geometry points (x=0, 0.25, 1.0; y=0, 0.5; z=0, 0.25, 0.5)
Point(1) = {0, 0, 0, 0.125};
Point(2) = {0, 0, 0.25, 0.125};
Point(3) = {0, 0, 0.5, 0.125};
Point(4) = {0, 0.5, 0, 0.125};
Point(5) = {0, 0.5, 0.25, 0.125};
Point(6) = {0, 0.5, 0.5, 0.125};
Point(7) = {0.25, 0, 0, 0.125};
Point(8) = {0.25, 0, 0.25, 0.125};
Point(9) = {0.25, 0, 0.5, 0.125};
Point(10) = {0.25, 0.5, 0, 0.125};
Point(11) = {0.25, 0.5, 0.25, 0.125};
Point(12) = {0.25, 0.5, 0.5, 0.125};
Point(13) = {1, 0, 0, 0.125};
Point(14) = {1, 0, 0.25, 0.125};
Point(15) = {1, 0, 0.5, 0.125};
Point(16) = {1, 0.5, 0, 0.125};
Point(17) = {1, 0.5, 0.25, 0.125};
Point(18) = {1, 0.5, 0.5, 0.125};

// Curves
Line(1) = {1, 7};
Line(2) = {7, 13};
Line(3) = {2, 8};
Line(4) = {8, 14};
Line(5) = {3, 9};
Line(6) = {9, 15};
Line(7) = {4, 10};
Line(8) = {10, 16};
Line(9) = {5, 11};
Line(10) = {11, 17};
Line(11) = {6, 12};
Line(12) = {12, 18};
Line(13) = {1, 4};
Line(14) = {2, 5};
Line(15) = {3, 6};
Line(16) = {7, 10};
Line(17) = {8, 11};
Line(18) = {9, 12};
Line(19) = {13, 16};
Line(20) = {14, 17};
Line(21) = {15, 18};
Line(22) = {1, 2};
Line(23) = {2, 3};
Line(24) = {4, 5};
Line(25) = {5, 6};
Line(26) = {7, 8};
Line(27) = {8, 9};
Line(28) = {10, 11};
Line(29) = {11, 12};
Line(30) = {13, 14};
Line(31) = {14, 15};
Line(32) = {16, 17};
Line(33) = {17, 18};

// Surfaces
Curve Loop(1) = {13, 24, -14, -22};
Plane Surface(1) = {1};
Curve Loop(2) = {14, 25, -15, -23};
Plane Surface(2) = {2};
Curve Loop(3) = {16, 28, -17, -26};
Plane Surface(3) = {3};
Curve Loop(4) = {17, 29, -18, -27};
Plane Surface(4) = {4};
Curve Loop(5) = {19, 32, -20, -30};
Plane Surface(5) = {5};
Curve Loop(6) = {20, 33, -21, -31};
Plane Surface(6) = {6};
Curve Loop(7) = {1, 26, -3, -22};
Plane Surface(7) = {7};
Curve Loop(8) = {3, 27, -5, -23};
Plane Surface(8) = {8};
Curve Loop(9) = {2, 30, -4, -26};
Plane Surface(9) = {9};
Curve Loop(10) = {4, 31, -6, -27};
Plane Surface(10) = {10};
Curve Loop(11) = {7, 28, -9, -24};
Plane Surface(11) = {11};
Curve Loop(12) = {9, 29, -11, -25};
Plane Surface(12) = {12};
Curve Loop(13) = {8, 32, -10, -28};
Plane Surface(13) = {13};
Curve Loop(14) = {10, 33, -12, -29};
Plane Surface(14) = {14};
Curve Loop(15) = {1, 16, -7, -13};
Plane Surface(15) = {15};
Curve Loop(16) = {2, 19, -8, -16};
Plane Surface(16) = {16};
Curve Loop(17) = {3, 17, -9, -14};
Plane Surface(17) = {17};
Curve Loop(18) = {4, 20, -10, -17};
Plane Surface(18) = {18};
Curve Loop(19) = {5, 18, -11, -15};
Plane Surface(19) = {19};
Curve Loop(20) = {6, 21, -12, -18};
Plane Surface(20) = {20};

// Volumes (left-lower, left-upper, right-lower, right-upper)
Surface Loop(1) = {1, 3, 7, 11, 15, 17};
Volume(1) = {1};
Surface Loop(2) = {2, 4, 8, 12, 17, 19};
Volume(2) = {2};
Surface Loop(3) = {3, 5, 9, 13, 16, 18};
Volume(3) = {3};
Surface Loop(4) = {4, 6, 10, 14, 18, 20};
Volume(4) = {4};

// Transfinite structured Hex8 mesh
Transfinite Curve {1, 3, 5, 7, 9, 11} = 3;
Transfinite Curve {2, 4, 6, 8, 10, 12} = 7;
Transfinite Curve {13, 14, 15, 16, 17, 18, 19, 20, 21} = 5;
Transfinite Curve {22, 24, 26, 28, 30, 32, 23, 25, 27, 29, 31, 33} = 3;

Transfinite Surface {1} = {1, 4, 5, 2};
Transfinite Surface {2} = {2, 5, 6, 3};
Transfinite Surface {3} = {7, 10, 11, 8};
Transfinite Surface {4} = {8, 11, 12, 9};
Transfinite Surface {5} = {13, 16, 17, 14};
Transfinite Surface {6} = {14, 17, 18, 15};
Transfinite Surface {7} = {1, 7, 8, 2};
Transfinite Surface {8} = {2, 8, 9, 3};
Transfinite Surface {9} = {7, 13, 14, 8};
Transfinite Surface {10} = {8, 14, 15, 9};
Transfinite Surface {11} = {4, 10, 11, 5};
Transfinite Surface {12} = {5, 11, 12, 6};
Transfinite Surface {13} = {10, 16, 17, 11};
Transfinite Surface {14} = {11, 17, 18, 12};
Transfinite Surface {15} = {1, 7, 10, 4};
Transfinite Surface {16} = {7, 13, 16, 10};
Transfinite Surface {17} = {2, 8, 11, 5};
Transfinite Surface {18} = {8, 14, 17, 11};
Transfinite Surface {19} = {3, 9, 12, 6};
Transfinite Surface {20} = {9, 15, 18, 12};
Recombine Surface {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20};

Transfinite Volume {1} = {1, 7, 10, 4, 2, 8, 11, 5};
Transfinite Volume {2} = {2, 8, 11, 5, 3, 9, 12, 6};
Transfinite Volume {3} = {7, 13, 16, 10, 8, 14, 17, 11};
Transfinite Volume {4} = {8, 14, 17, 11, 9, 15, 18, 12};

Physical Surface("bottom", 1) = {15, 16};
Physical Surface("top", 2) = {19, 20};
Physical Surface("crack", 3) = {17};
Physical Volume("domain", 10) = {1, 2, 3, 4};
