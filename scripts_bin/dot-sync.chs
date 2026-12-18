# Synchronize local dotfiles repository without pushing
mut arg1: ""
arg 1 into [arg1] or:
    arg1 = ""

mut quiet: false
if [arg1] is "--quiet":
    quiet = true

mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

repo: "[home]/artix-dotfiles"
script: "[repo]/scripts/sync-dotfiles.sh"

if [script] does not exist:
    if [quiet] is false:
        run exec ["notify-send", "-r", "983", "-u", "critical", "-t", "3500", "Dot-Sync", "Script tidak ditemukan: [script]"] or skip
    exit 1

mut ok: true
if [quiet] is true:
    run exec ["sh", "-c", "\"$1\" --no-push >/dev/null 2>&1", "sh", [script]] or:
        ok = false
else:
    run exec [[script], "--no-push"] or:
        ok = false

if [quiet] is false:
    if [ok] is true:
        run exec ["notify-send", "-r", "983", "-t", "3000", "Dot-Sync", "Perubahan disinkronkan ke [repo]"] or skip
    else:
        run exec ["notify-send", "-r", "983", "-u", "critical", "-t", "3500", "Dot-Sync", "Gagal menyinkronkan ke [repo]"] or skip

if [ok] is false:
    exit 1
