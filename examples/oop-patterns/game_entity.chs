# Composition over inheritance using plain data maps and pure UFCS tasks.

# Builds a composed entity containing position (x, y) and health (hp, max_hp).
# @param x Initial X coordinate
# @param y Initial Y coordinate
# @param max_hp Maximum health (> 0)
# @return Entity state map
# @pure
task new_entity(x: NUMBER, y: NUMBER, max_hp: NUMBER) -> MAP<TEXT, NUMBER>:
    mut ent: map of NUMBER
    set ent["x"] = [x]
    set ent["y"] = [y]
    set ent["hp"] = [max_hp]
    set ent["max_hp"] = [max_hp]
    return [ent]

# Returns a new entity moved by (dx, dy).
# @param ent Entity state map
# @param dx Delta X
# @param dy Delta Y
# @return Updated entity state map
# @pure
task move_by(ent: MAP<TEXT, NUMBER>, dx: NUMBER, dy: NUMBER) -> MAP<TEXT, NUMBER>:
    get [ent]["x"] or 0 -> [x]
    get [ent]["y"] or 0 -> [y]
    get [ent]["hp"] or 0 -> [hp]
    get [ent]["max_hp"] or 0 -> [mhp]
    mut out: map of NUMBER
    set out["x"] = [x] + [dx]
    set out["y"] = [y] + [dy]
    set out["hp"] = [hp]
    set out["max_hp"] = [mhp]
    return [out]

# Applies non-negative damage clamped at zero HP.
# @param ent Entity state map
# @param dmg Damage amount (>= 0)
# @return Updated entity state map
# @pure
task take_damage(ent: MAP<TEXT, NUMBER>, dmg: NUMBER) -> MAP<TEXT, NUMBER>:
    get [ent]["x"] or 0 -> [x]
    get [ent]["y"] or 0 -> [y]
    get [ent]["hp"] or 0 -> [hp]
    get [ent]["max_hp"] or 0 -> [mhp]
    if [dmg] <= 0:
        return [ent]
    mut next_hp: NUMBER = [hp] - [dmg]
    if [next_hp] < 0:
        next_hp = 0
    mut out: map of NUMBER
    set out["x"] = [x]
    set out["y"] = [y]
    set out["hp"] = [next_hp]
    set out["max_hp"] = [mhp]
    return [out]

# Formats an entity summary string.
# @param ent Entity state map
# @return Summary text
# @pure
task summary(ent: MAP<TEXT, NUMBER>) -> TEXT:
    get [ent]["x"] or 0 -> [x]
    get [ent]["y"] or 0 -> [y]
    get [ent]["hp"] or 0 -> [hp]
    get [ent]["max_hp"] or 0 -> [mhp]
    return "pos=([x],[y]) hp=[hp]/[mhp]"

hero: call new_entity(0, 0, 100)
hero2: hero.move_by(3, 4).take_damage(25)
info: hero2.summary()
show "[info]"
