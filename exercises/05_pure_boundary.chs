# Exercise 05: Purity Boundary (E014 / E016)
# Fix: Remove `show` from `add_one` so `const` compile-time evaluation only calls pure tasks.
task add_one(x: NUMBER) -> NUMBER:
    show "debug [x]"
    return [x] + 1

const RES: NUMBER = call add_one(4)
show "[RES]"
