# Office subnet watchdog alerting on server reachability transitions
target: "192.168.40.251"
mut state: ""

repeat forever:
    mut ip_out: ""
    capture text from "ip -4 -o addr show" into [ip_out] or:
        exit 0
    if not ([ip_out] contains "192.168.40."):
        exit 0

    mut reachable: true
    run exec ["ping", "-c", "1", "-W", "2", [target]] or:
        reachable = false

    if [reachable] is true and [state] is "DOWN":
        run exec ["notify-send", "-u", "normal", "-r", "977", "-t", "5000", "-a", "Server Watchdog", "Server Kantor RECOVERED", "[target] kembali online"] or skip
    if [reachable] is false and not ([state] is "DOWN"):
        run exec ["notify-send", "-u", "critical", "-r", "977", "-t", "0", "-a", "Server Watchdog", "Server Kantor DOWN!", "[target] tidak merespons ping"] or skip

    if [reachable] is true:
        state = "UP"
    else:
        state = "DOWN"

    sleep 30 s
