// Quarter-annulus thick-wall Lamé cylinder (r_in = 1.0, r_out = 2.0) in first quadrant.
// Structured transfinite recombined Quad4 mesh (CCW orientation -> positive detJ),
// gently graded radially toward the inner pressurized wall.
// Physical groups (dimension 1 curves):
//   "inner"  (tag 1): inner arc (radius r_in)
//   "outer"  (tag 2): outer arc (radius r_out)
//   "y_axis" (tag 3): bottom radial edge on y = 0 (u_y = 0 symmetry)
//   "x_axis" (tag 4): left radial edge on x = 0 (u_x = 0 symmetry)
// Physical surface:
//   "domain" (tag 10): quarter-annulus quad domain

r_in = 1.0;
r_out = 2.0;
lc = 0.06;

Point(1) = {r_in, 0.0, 0.0, lc};
Point(2) = {r_out, 0.0, 0.0, lc};
Point(3) = {0.0, r_out, 0.0, lc};
Point(4) = {0.0, r_in, 0.0, lc};
Point(5) = {0.0, 0.0, 0.0, lc};

Circle(1) = {1, 5, 4};
Circle(2) = {2, 5, 3};
// Curve 3 runs outer (Point 2) -> inner (Point 1); curve 4 runs inner (Point 4) -> outer (Point 3).
Line(3) = {2, 1};
Line(4) = {4, 3};

Curve Loop(1) = {-3, 2, -4, -1};
Plane Surface(10) = {1};

// 80 circumferential x 44 radial gently inner-graded clean quads (3520 quads total).
Transfinite Curve {1, 2} = 81 Using Progression 1;
Transfinite Curve {3} = 45 Using Progression 0.96;
Transfinite Curve {4} = 45 Using Progression 1.0416666666666667;
Transfinite Surface {10} Left;
Recombine Surface {10};

Physical Curve("inner", 1) = {1};
Physical Curve("outer", 2) = {2};
Physical Curve("y_axis", 3) = {3};
Physical Curve("x_axis", 4) = {4};
Physical Surface("domain", 10) = {10};
