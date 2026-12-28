// 2D PlaneStrain Quad4 single-edge notched tension (SENT) plate:
// 1.0 m x 0.5 m, structured 20 x 10 Quad4 mesh, mid-plane edge crack
// x in [0, 0.25] at y = 0.25 exposed as the Physical Curve "crack".
// Physical group names match examples/sent_phase_field_2d/case.json.
Point(1) = {0, 0, 0, 0.05};
Point(2) = {1, 0, 0, 0.05};
Point(3) = {1, 0.25, 0, 0.05};
Point(4) = {1, 0.5, 0, 0.05};
Point(5) = {0, 0.5, 0, 0.05};
Point(6) = {0, 0.25, 0, 0.05};
Point(7) = {0.25, 0.25, 0, 0.05};

Line(1) = {1, 2};
Line(2) = {2, 3};
Line(3) = {3, 4};
Line(4) = {4, 5};
Line(5) = {5, 6};
Line(6) = {6, 1};
Line(7) = {7, 3};
Line(8) = {6, 7};

// Lower and upper half-plates share the mid-plane curves (crack + ligament).
Curve Loop(1) = {1, 2, -7, -8, 6};
Plane Surface(1) = {1};
Curve Loop(2) = {8, 7, 3, 4, 5};
Plane Surface(2) = {2};

Transfinite Curve {1, 4} = 21;
Transfinite Curve {2, 3, 5, 6} = 6;
Transfinite Curve {8} = 6;
Transfinite Curve {7} = 16;

Transfinite Surface {1} = {1, 2, 3, 6};
Transfinite Surface {2} = {6, 3, 4, 5};
Recombine Surface {1, 2};

Physical Curve("bottom", 1) = {1};
Physical Curve("right", 2) = {2, 3};
Physical Curve("top", 3) = {4};
Physical Curve("left", 4) = {5, 6};
Physical Curve("crack", 5) = {8};
Physical Point("origin", 6) = {1};
Physical Surface("domain", 10) = {1, 2};
