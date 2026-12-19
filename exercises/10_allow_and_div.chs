# Exercise 10: Scoped #[allow] Discipline (P060)
# Fix: Replace `#[allow(all)]` with a specific `W...` code like `#[allow(W001)]`.
#[allow(all)]
task helper(unused_arg: NUMBER) -> NUMBER:
    return 42

v: NUMBER = call helper(1)
show "[v]"
