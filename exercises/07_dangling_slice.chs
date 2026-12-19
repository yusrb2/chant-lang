# Exercise 07: Anti-Dangling Stack Slice (W006)
# Fix: Change return type to `-> TEXT` instead of returning a `SLICE` to a local interpolated buffer.
task make_label(name: TEXT) -> SLICE:
    buf: TEXT = "user:[name]"
    return [buf]

lbl: SLICE = call make_label("chant")
show "[lbl]"
