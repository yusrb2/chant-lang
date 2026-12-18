# Static polymorphism using enum + exhaustive match + UFCS method sugar.

enum ShapeKind:
    CIRCLE
    RECTANGLE
    TRIANGLE

# Computes shape area statically without virtual dispatch.
# @param kind Shape variant
# @param a Radius, width, or base
# @param b Unused for circle, height for rectangle/triangle
# @return Area (>= 0)
# @pure
task area(kind: ShapeKind, a: NUMBER, b: NUMBER) -> NUMBER:
    pi: 3.141592653589793
    match [kind]:
        ShapeKind.CIRCLE -> return [pi] * [a] * [a]
        ShapeKind.RECTANGLE -> return [a] * [b]
        ShapeKind.TRIANGLE -> return 0.5 * [a] * [b]

c_area: ShapeKind.CIRCLE.area(3.0, 0.0)
r_area: ShapeKind.RECTANGLE.area(4.0, 5.0)
t_area: ShapeKind.TRIANGLE.area(6.0, 4.0)
show "circle=[c_area] rect=[r_area] tri=[t_area]"
