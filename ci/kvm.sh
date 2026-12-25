#!/usr/bin/env bash
set -euo pipefail
uid=$(id -u)
test "$uid" != 0
test -c /dev/kvm
sudo mkdir -p /run/udev/rules.d
rule=/run/udev/rules.d/99-silica-kvm.rules
printf 'SUBSYSTEM=="misc", KERNEL=="kvm", OWNER:="%s", MODE:="0660"\n' "$uid" | sudo tee "$rule"
sudo udevadm verify "$rule"
sudo udevadm control --reload
sudo udevadm trigger --action=change --settle /dev/kvm
test "$(stat -c %u /dev/kvm)" = "$uid"
test -r /dev/kvm
test -w /dev/kvm
