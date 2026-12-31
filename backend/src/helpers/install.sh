#!/bin/sh
# Makes this Mac, or this Linux computer, run heavy jobs for the Loft at @URL@: asks it to be approved, and only then
# installs anything. Everything is in a function, so a download cut short runs nothing.
main() {
  set -eu
  url='@URL@'
  say() { printf '%s\n' "$*"; }
  fail() { say "$*" >&2; exit 1; }

  system=$(uname -s)
  arch=$(uname -m)
  case $system in
    Darwin)
      this='This Mac'
      # A Terminal under Rosetta says x86_64 on an Apple silicon Mac.
      if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then arch=arm64; fi
      [ "$arch" = '@ARCH@' ] || fail "This Mac has another kind of processor ($arch) than the Mac Loft runs on (@ARCH@), so it can't be its Helper Mac. Nothing was installed." ;;
    Linux)
      this='This computer'
      [ "$arch" = x86_64 ] || fail "A Linux computer that helps Loft needs an x86_64 processor, and this one has another kind ($arch). Nothing was installed." ;;
    *) fail "Only a Mac or a Linux computer can help Loft, and this computer is neither ($system). Nothing was installed." ;;
  esac
  [ "$(id -u)" != 0 ] || fail "Run this as yourself, without sudo. Nothing was installed."
  if [ "$system" = Linux ]; then
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    systemctl --user show-environment >/dev/null 2>&1 ||
      fail "Loft's helper runs as a service of your systemd, and it doesn't answer here. Log in on this computer as yourself (not with su or sudo), then paste the line again. Nothing was installed."
  fi

  # What Loft shows it as: `windows` for the Linux that install.ps1 made on a Windows PC.
  kind=${LOFT_SYSTEM:-$(say "$system" | tr '[:upper:]' '[:lower:]')}
  umask 077
  dir="$HOME/.local/share/loft-helper"
  if [ "$system" = Darwin ]; then name=$(scutil --get ComputerName 2>/dev/null || hostname); else name=$(uname -n); fi
  # The key of one approved before: it stays the same helper, with a new key. Keys go to curl through its input,
  # so no other process sees them among its arguments.
  old=$(cat "$dir/key" 2>/dev/null || true)
  say "Asking Loft at $url to have this computer run its heavy jobs…"
  key=$(
    printf 'Authorization: Bearer %s\n' "$old" | curl -sSN --max-time 150 -H @- --data-urlencode "name=$name" --data-urlencode "system=$kind" "$url/helper/ask" |
      while read -r what rest; do
        # macOS's sh needs both parentheses here, inside $(…).
        case $what in
          (code) printf '\n    %s\n\nIn Loft, press Allow if it shows this same code. It expires in 2 minutes.\n\n' "$rest" >&2 ;;
          (key) say "$rest" ;;
          (refused) say "$rest" >&2 ;;
        esac
      done
  )
  [ -n "$key" ] || fail "$this wasn't added. Nothing was installed."

  say "Allowed. Getting Loft's helper…"
  mkdir -p "$dir"
  # Another file each time, moved into place: a helper that runs keeps its own, and the key is never readable by others.
  say "$key" > "$dir/key.new" && mv -f "$dir/key.new" "$dir/key"
  say "$url" > "$dir/url"
  waited=
  while :; do
    status=$(printf 'Authorization: Bearer %s\n' "$key" | curl -sS -H @- -D "$dir/head" -o "$dir/loft.new" -w '%{http_code}' "$url/helper/program") || status=
    [ "$status" = 503 ] || break
    # Loft builds the one for Linux the first time.
    [ -n "$waited" ] || say "Loft is building it, which takes a few minutes…"
    waited=1
    sleep 3
  done
  if [ "$status" = 410 ] && [ ! -e "$dir/loft" ]; then
    # Removed while it waited: there is no helper yet to clean up after itself.
    rm -rf "$dir"
    fail "This computer was removed from Loft meanwhile. Nothing was installed."
  fi
  if [ "$status" != 200 ]; then
    if [ -n "$status" ]; then say "$(head -c 1000 "$dir/loft.new" | sed 's/^{"error":"\(.*\)"}$/\1/')" >&2; fi
    rm -f "$dir/loft.new" "$dir/head"
    fail "Loft's helper couldn't be downloaded. Paste the line again to try once more."
  fi
  sum=$(tr -d '\r' < "$dir/head" | awk 'tolower($1) == "x-loft-sha256:" { print $2 }')
  got=$(if command -v sha256sum >/dev/null; then sha256sum "$dir/loft.new"; else shasum -a 256 "$dir/loft.new"; fi | cut -c1-64)
  rm -f "$dir/head"
  if [ -z "$sum" ] || [ "$sum" != "$got" ]; then
    rm -f "$dir/loft.new"
    fail "What was downloaded doesn't match Loft's checksum, so it wasn't run. Paste the line again to try once more."
  fi
  chmod 700 "$dir/loft.new"
  mv -f "$dir/loft.new" "$dir/loft"
  "$dir/loft" helper --version >/dev/null || fail "Loft's helper doesn't run on this computer."
  if [ "$system" = Darwin ]; then log="$HOME/Library/Logs/loft-helper.log"; else log="$dir/helper.log"; fi
  before=$(cat "$log" 2>/dev/null | wc -c)
  if [ "$system" = Darwin ]; then mac_service; else linux_service; fi
}

# Waits for the helper's first call, which its log tells from byte $before on. 21 when there was none: it goes on trying.
first_call() {
  tries=0
  until tail -c +$((before + 1)) "$log" 2>/dev/null | grep -q 'connected to'; do
    tries=$((tries + 1))
    if [ $tries -gt 30 ]; then
      why=$(tail -c +$((before + 1)) "$log" 2>/dev/null | tail -n 1)
      say "Loft's helper is installed, but it hasn't reached Loft yet: ${why:-it said nothing}. It goes on trying." >&2
      exit 21
    fi
    sleep 1
  done
}

# As a service of the user's launchd.
mac_service() {
  label=dev.loft.helper
  plist="$HOME/Library/LaunchAgents/$label.plist"
  mkdir -p "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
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
  first_call
  say "This Mac is now a Helper Mac. Loft's helper runs in the background and starts by itself when you log in."
}

# As a service of the user's systemd, which lingers: it runs from when the computer starts, before they log in.
linux_service() {
  units="$HOME/.config/systemd/user"
  mkdir -p "$units"
  cat > "$units/loft-helper.service" <<'UNIT'
[Unit]
Description=Loft's helper, which runs heavy jobs

[Service]
ExecStart=%h/.local/share/loft-helper/loft helper %h/.local/share/loft-helper
StandardOutput=append:%h/.local/share/loft-helper/helper.log
StandardError=inherit
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
UNIT
  { systemctl --user daemon-reload && systemctl --user enable loft-helper.service 2>/dev/null && systemctl --user restart loft-helper.service; } ||
    fail "Loft's helper is installed, but systemd didn't start it: see systemctl --user status loft-helper. Then paste the line again."
  me=$(id -un)
  starts="starts by itself with this computer"
  if [ ! -e "/var/lib/systemd/linger/$me" ]; then
    # Noted before, so the helper undoes it when it is removed.
    : > "$dir/linger"
    if ! loginctl enable-linger </dev/null; then
      rm -f "$dir/linger"
      starts="starts when you log in"
      [ "$kind" = windows ] || say "To have it start with this computer, run: sudo loginctl enable-linger $me"
    fi
  fi
  first_call
  # On Windows it starts with what install.ps1 made, which says so.
  [ "$kind" = windows ] || say "This computer now runs heavy jobs for Loft. Its helper runs in the background and $starts"
}
main
