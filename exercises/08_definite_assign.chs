# Exercise 08: Definite Assignment Analysis (E019)
# Fix: Assign `out` in an `else:` branch too so every path initializes `out`.
task pick(flag: FLAG) -> NUMBER:
    out: NUMBER
    if [flag]:
        out = 10
    return [out]

r: NUMBER = call pick(true)
show "[r]"
