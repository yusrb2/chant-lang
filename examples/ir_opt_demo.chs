# Demonstrates Chant V0.9 Typed IR Optimization Passes:
# 1) Constant Folding & Algebraic Simplification
# 2) Immutable Constant Propagation
# 3) Dead Branch & Unused Binding Elimination (DCE)

base_price: 20
tax_rate: 3
unused_secret: 999
debug_mode: false

calc 2 + [base_price] * [tax_rate] -> [computed]
label: "Chant"
tagline: "[label] IR: [computed]"

if [debug_mode] is true:
    show "DEAD DEBUG TRACE: [unused_secret]"
else:
    show "[tagline]"

mut runtime_val: 10
runtime_val += 5
calc [runtime_val] + 0 -> [keep_plus_zero]
calc [runtime_val] * 1 -> [keep_mul_one]
calc [runtime_val] * 0 -> [always_zero]
show "Runtime identities: [keep_plus_zero], [keep_mul_one], [always_zero]"
