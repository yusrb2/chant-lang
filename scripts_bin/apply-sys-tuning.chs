# Install udev rules, event handlers, NetworkManager dispatcher, sysctl, and weekly cron
src: "/home/yusrTix/.config/_sys_setup"

legacy_files: ["/etc/udev/rules.d/99-power-profile.rules", "/etc/udev/rules.d/99-usb-serial.rules", "/etc/NetworkManager/dispatcher.d/99-office-net", "/usr/local/bin/usb-serial-notify"]
each old in [legacy_files]:
    if [old] exists:
        run exec ["rm", "-f", [old]] or stop "Failed to remove legacy file: [old]"

run exec ["mkdir", "-p", "/etc/udev/rules.d", "/usr/local/bin", "/etc/NetworkManager/dispatcher.d", "/etc/sysctl.d", "/etc/cron.weekly"] or stop "Failed to create system directories"

run exec ["install", "-m", "0644", "[src]/99-auto-power.rules", "/etc/udev/rules.d/99-auto-power.rules"] or stop "Failed to install 99-auto-power.rules"
run exec ["install", "-m", "0644", "[src]/99-auto-bt-audio.rules", "/etc/udev/rules.d/99-auto-bt-audio.rules"] or stop "Failed to install 99-auto-bt-audio.rules"
run exec ["install", "-m", "0644", "[src]/99-auto-usb.rules", "/etc/udev/rules.d/99-auto-usb.rules"] or stop "Failed to install 99-auto-usb.rules"

run exec ["install", "-m", "0755", "[src]/power-event-handler", "/usr/local/bin/power-event-handler"] or stop "Failed to install power-event-handler"
run exec ["install", "-m", "0755", "[src]/bt-audio-handler", "/usr/local/bin/bt-audio-handler"] or stop "Failed to install bt-audio-handler"
run exec ["install", "-m", "0755", "[src]/usb-event-handler", "/usr/local/bin/usb-event-handler"] or stop "Failed to install usb-event-handler"
run exec ["install", "-m", "0755", "[src]/99-net-auto", "/etc/NetworkManager/dispatcher.d/99-net-auto"] or stop "Failed to install 99-net-auto"
run exec ["install", "-m", "0755", "[src]/auto-maint", "/usr/local/bin/auto-maint"] or stop "Failed to install auto-maint"

write "kernel.dmesg_restrict = 0\nvm.swappiness = 10\n" to "/etc/sysctl.d/99-workstation.conf" or stop "Failed to write sysctl config"
run exec ["sysctl", "--system"] or stop "Failed to reload sysctl"

run exec ["ln", "-sf", "/usr/local/bin/auto-maint", "/etc/cron.weekly/auto-maint"] or stop "Failed to link weekly cron"
run exec ["udevadm", "control", "--reload-rules"] or stop "Failed to reload udev rules"
run exec ["udevadm", "trigger", "--subsystem-match=power_supply"] or stop "Failed to trigger power_supply udev"

show "Full event-driven tuning installed: udev (power/bt/usb), NetworkManager (99-net-auto), sysctl, cron.weekly."
