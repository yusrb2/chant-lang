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
