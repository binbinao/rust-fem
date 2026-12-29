// 3D shallow circular arch rib (snap-through buckling-mode demonstration).
// Centreline radius R = 0.75 m, half-angle 35 deg (span ~0.86 m, rise ~0.136 m),
// radial depth h = 0.025 m, out-of-plane width b = 0.10 m.
// Physical group names match examples/shallow_arch_buckling_3d/case.json.
SetFactory("OpenCASCADE");
R = 0.75;
h = 0.025;
b = 0.10;
theta = 35 * Pi / 180;
a0 = -theta;

Point(1) = {(R - h/2)*Cos(a0), (R - h/2)*Sin(a0), 0};
Point(2) = {(R + h/2)*Cos(a0), (R + h/2)*Sin(a0), 0};
Point(3) = {(R + h/2)*Cos(theta), (R + h/2)*Sin(theta), 0};
Point(4) = {(R - h/2)*Cos(theta), (R - h/2)*Sin(theta), 0};

Circle(1) = {0, 0, 0, R - h/2, -theta, theta};
Circle(2) = {0, 0, 0, R + h/2, -theta, theta};
Line(3) = {1, 2};
Line(4) = {3, 4};
Curve Loop(1) = {1, -4, -2, -3};
Plane Surface(1) = {1};

// Extrude the annular-sector cross-section out of plane to form the 3D arch.
// out[] = {top surface (6), volume (1), inner face (2), right end (3), outer face (4), left end (5)}.
out[] = Extrude {0, 0, b} { Surface{1}; Layers{5}; };

Physical Surface("left_support", 1) = {5};
Physical Surface("right_support", 2) = {3};
Physical Volume("domain", 10) = {1};

Mesh.MeshSizeMin = 0.006;
Mesh.MeshSizeMax = 0.012;
