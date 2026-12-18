# Toggle Wayland menu, app window, or mako HUD notification before launching command
task try_kill_pcmanfm:
    run exec ["pkill", "-x", "pcmanfm"] or:
        return
    exit 0

task handle_menu:
    mut killed: true
    run exec ["pkill", "-x", "fuzzel"] or:
        killed = false
    if [killed] is true:
        exit 0
    cli_args: args
    mut cmd: []
    mut idx: 0
    each a in [cli_args]:
        if [idx] >= 1:
            add [a] to [cmd]
        idx++
    if [cmd] is empty:
        exit 1
    run exec [cmd] or:
        exit 1
    exit 0

task handle_app:
    arg 2 into [target] or:
        exit 1
    mut found_win: true
    run exec ["wlrctl", "window", "find", "app_id:[target]"] or:
        found_win = false
    if [found_win] is true:
        run exec ["wlrctl", "window", "close", "app_id:[target]"] or skip
        exit 0
    if [target] is "pcmanfm":
        do try_kill_pcmanfm
    cli_args: args
    mut cmd2: []
    mut idx2: 0
    each a in [cli_args]:
        if [idx2] >= 2:
            add [a] to [cmd2]
        idx2++
    if [cmd2] is empty:
        exit 1
    run exec [cmd2] or:
        exit 1
    exit 0

task handle_hud:
    arg 2 into [tag] or:
        exit 1
    mut mako_out: ""
    capture text from "makoctl list" into [mako_out] or:
        mako_out = ""
    if [mako_out] contains [tag]:
        run exec ["makoctl", "dismiss", "-a"] or skip
        exit 0
    cli_args: args
    mut cmd3: []
    mut idx3: 0
    each a in [cli_args]:
        if [idx3] >= 2:
            add [a] to [cmd3]
        idx3++
    if [cmd3] is empty:
        exit 1
    run exec [cmd3] or:
        exit 1
    exit 0

arg 1 into [mode] or:
    exit 1

if [mode] is "fuzzel" or [mode] is "menu":
    do handle_menu
if [mode] is "app" or [mode] is "win":
    do handle_app
if [mode] is "hud":
    do handle_hud

cli_args: args
run exec [cli_args] or:
    exit 1
