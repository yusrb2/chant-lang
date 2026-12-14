# Chant Mentor Guardrails Demo
# Run `chant check examples/guard_demo.chs` to inspect all 6 mentor diagnostics.

# 1. Strict Type Lock (TEXT + NUMBER forbidden)
label: "Score: "
count: 10
calc [label] + [count] -> [bad_sum]

# 2. Immutability by Default (`++` on immutable variable)
count++

# 3. Boolean Condition Enforcement (NUMBER cannot be used as `if` condition)
if [count]:
    show "Not a boolean flag"

# 4. Mandatory `or` Guard (`ask` missing `or stop/skip`)
ask "Enter command:" -> [raw_cmd]

# 5. Complexity Depth Limit (> 3 nested blocks)
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            if [ok] is true:
                show "Too deeply nested"

# 6. Command Injection Shield (tainted `ask` input passed directly to `run`)
ask "Folder name:" -> [folder] or stop "Folder required"
run "ls [folder]" or stop "Command failed"

# 7. LIST Strict Type Lock (adding TEXT into LIST<NUMBER> forbidden)
mut nums: [1, 2]
add "oops" to [nums]

# 8. LIST Immutability by Default (mutating non-mut list forbidden)
frozen: ["a", "b"]
add "c" to [frozen]

# 9. Mandatory `or` Guard on File I/O & Capture
read text from "/tmp/missing.txt" into [raw_doc]
write "data" to "/tmp/out.txt"
capture lines from "uname -a" into [sys_lines]

# 10. Command Injection Shield on Tainted File Read -> `run`
read text from "/tmp/untrusted.txt" into [file_cmd] or stop "Read failed"
run "echo [file_cmd]" or stop "Run failed"

# 11. Mandatory `or` Guard on `arg` & Tainted CLI Arg -> `run`
arg 1 into [unsafe_arg]
arg 2 into [cli_cmd] or stop "Missing arg 2"
run "echo [cli_cmd]" or stop "Run failed"
