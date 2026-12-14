# Safely copies a file or directory using shell-free `run exec` (`execvp`).
# Usage: safe_backup <source_path> <dest_dir>

arg 1 into [src_path] or stop "Usage: safe_backup <source_path> <dest_dir>"
arg 2 into [dest_dir] or stop "Usage: safe_backup <source_path> <dest_dir>"

if [src_path] does not exist -> stop "Source path does not exist"

if [dest_dir] does not exist:
    run exec ["mkdir", "-p", [dest_dir]] or stop "Failed to create destination directory"

run exec ["cp", "-a", [src_path], [dest_dir]] or stop "Backup copy failed"
show "Backed up [src_path] -> [dest_dir]"
