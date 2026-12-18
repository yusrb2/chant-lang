# Launch floating scratchpad terminal attached to tmux if available
mut has_tmux: true
run exec ["sh", "-c", "command -v tmux >/dev/null 2>&1"] or:
    has_tmux = false

if [has_tmux] is true:
    run exec ["footclient", "--app-id=scratchpad", "-e", "tmux", "new-session", "-A", "-s", "scratch"] or:
        exit 1
else:
    run exec ["footclient", "--app-id=scratchpad"] or:
        exit 1
