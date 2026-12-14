# Chant V0.2 List Operations & Bounded Iteration Demo

mut tasks: ["lex", "parse", "check"]
add "codegen" to [tasks]
remove "parse" from [tasks]

calc count of [tasks] -> [task_count]
show "Active tasks ([task_count]): [tasks]"

if [tasks] is not empty:
    each task in [tasks]:
        if [task] is "check" -> skip
        show " -> Running stage: [task]"

# Empty mutable list locks to NUMBER on the first `add`
mut scores: []
add 10 to [scores]
add 42 to [scores]
add 99 to [scores]

each score in [scores]:
    if [score] > 50 -> stop
    show "Score: [score]"
