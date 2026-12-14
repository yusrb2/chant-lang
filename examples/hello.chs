# Chant V0.1 starter script demonstrating all 4 core types,
# left-to-right flow arrows, math, control flow, and mandatory guards.

app: "Chant"
tax: 0.11
active: true
tags: ["fast", "tiny", "safe"]

mut visits: 1
visits += 1
visits++

ask "Enter your name:" -> [user] or stop "Name is required"
if [user] is empty -> stop "Name cannot be empty"

ask "Enter your age:" -> [raw_age] or stop "Age is required"
to number [raw_age] -> [age] or stop "Age must be a valid number"

calc [age] + [visits] * 2 -> [score]

if [age] >= 18 and [active] is true:
    show "Access granted for [user] on [app]!"
else:
    show "Minor account for [user] on [app]."

show "Hello [user] from [app]! Age: [age], Score: [score], Tags: [tags]"
