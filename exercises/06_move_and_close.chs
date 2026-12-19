# Exercise 06: Move Semantics & #[must_close] (E018 / W013)
# Fix: Clone `[h]` before moving or close each handle via `defer call close([h])`.
#[must_close]
task open_handle() -> NUMBER:
    return 1

task close(h: NUMBER):
    show "closed=[h]"

h: NUMBER = call open_handle()
h2: NUMBER = [h]
show "[h] [h2]"
call close([h2])
