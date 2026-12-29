#!/bin/sh
# Makes this Mac a Helper Mac of the Loft at @URL@: asks it to be approved, and only then installs anything.
# Everything is in a function, so a download cut short runs nothing.
main() {
  set -eu
  url='@URL@'
  say() { printf '%s\n' "$*"; }
  fail() { say "$*" >&2; exit 1; }

  [ "$(uname -s)" = Darwin ] || fail "A Helper Mac must be a Mac, and this computer isn't one. Nothing was installed."
  arch=$(uname -m)
  # A Terminal under Rosetta says x86_64 on an Apple silicon Mac.
  if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then arch=arm64; fi
  [ "$arch" = '@ARCH@' ] || fail "This Mac has another kind of processor ($arch) than the Mac Loft runs on (@ARCH@), so it can't be its Helper Mac. Nothing was installed."
  [ "$(id -u)" != 0 ] || fail "Run this as yourself, without sudo. Nothing was installed."

  umask 077
  dir="$HOME/.local/share/loft-helper"
  label=dev.loft.helper
  plist="$HOME/Library/LaunchAgents/$label.plist"
  name=$(scutil --get ComputerName 2>/dev/null || hostname)
  # The key of a Mac approved before: it stays the same Helper Mac, with a new key. Keys go to curl through its input,
  # so no other process sees them among its arguments.
  old=$(cat "$dir/key" 2>/dev/null || true)
  say "Asking Loft at $url to make this Mac a Helper Mac…"
  key=$(
    printf 'Authorization: Bearer %s\n' "$old" | curl -sSN --max-time 150 -H @- --data-urlencode "name=$name" "$url/helper/ask" |
      while read -r what rest; do
        # macOS's sh needs both parentheses here, inside $(…).
        case $what in
          (code) printf '\n    %s\n\nIn Loft, press Allow if it shows this same code. It expires in 2 minutes.\n\n' "$rest" >&2 ;;
          (key) say "$rest" ;;
          (refused) say "$rest" >&2 ;;
        esac
      done
  )
  [ -n "$key" ] || fail "This Mac wasn't added. Nothing was installed."

  say "Allowed. Getting Loft's helper…"
  mkdir -p "$dir" "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
  # Another file each time, moved into place: a helper that runs keeps its own, and the key is never readable by others.
  say "$key" > "$dir/key.new" && mv -f "$dir/key.new" "$dir/key"
  say "$url" > "$dir/url"
  printf 'Authorization: Bearer %s\n' "$key" | curl -fsS -H @- -o "$dir/loft.new" "$url/helper/program" ||
    fail "Loft's helper couldn't be downloaded. Paste the line again to try once more."
  chmod 700 "$dir/loft.new"
  mv -f "$dir/loft.new" "$dir/loft"

  cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array><string>$dir/loft</string><string>helper</string><string>$dir</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/loft-helper.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/loft-helper.log</string>
</dict>
</plist>
PLIST
  launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
  # bootout returns before the old service is gone, and bootstrapping too soon fails.
  tries=0
  while launchctl print "gui/$(id -u)/$label" >/dev/null 2>&1 && [ $tries -lt 20 ]; do sleep 0.5; tries=$((tries + 1)); done
  launchctl bootstrap "gui/$(id -u)" "$plist" ||
    fail "Loft's helper is installed, but macOS didn't start it. Log in on this Mac's screen, then paste the line again."
  say "This Mac is now a Helper Mac. Loft's helper runs in the background and starts by itself when you log in."
}
main
