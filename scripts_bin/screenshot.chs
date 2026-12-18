# Wrapper forwarding CLI arguments to snap-shot
cli_args: args
mut cmd: ["/home/yusrTix/.local/bin/snap-shot"]
each a in [cli_args]:
    add [a] to [cmd]
run exec [cmd] or:
    exit 1
