# Chant V0.6 Safe Shell-Free Exec, Native Env & File Existence Demo
# Usage: safe_exec <target_path>

env "USER" into [actor] or stop "USER environment variable is unset"
arg 1 into [target] or stop "Usage: safe_exec <target_path>"

if [target] exists:
    show "Target already exists for [actor]: [target]"
else:
    show "Creating target safely via execvp for [actor]..."
    run exec ["touch", [target]] or stop "Failed to touch target"

if [target] exists:
    show "Verified target exists: [target]"
    run exec ["ls", "-l", [target]] or stop "Failed to inspect target"
else:
    show "Target not present on disk (expected in dry-run): [target]"
