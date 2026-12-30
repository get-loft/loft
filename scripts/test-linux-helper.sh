#!/usr/bin/env bash
# Joins this Linux computer to a test Loft with the line the page gives, runs heavy jobs on it, and removes it: with the
# real script, systemd and programs. For GitHub's CI, or a throwaway computer: the helper is installed for the user who
# runs this, who needs a systemd of their own, and sudo to read who listens.
#
#   scripts/test-linux-helper.sh <loft program>
set -euo pipefail

bin=$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
helper=$HOME/.local/share/loft-helper
unit=$HOME/.config/systemd/user/loft-helper.service
port=20119
url=http://127.0.0.1:$port
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}

[ "$(uname -s)" = Linux ] || { echo "this is for Linux" >&2; exit 2; }
[ ! -e "$helper" ] || { echo "this computer already helps a Loft: $helper" >&2; exit 2; }
tmp=$(mktemp -d)
cleanup() {
  code=$?
  if [ $code != 0 ]; then
    tail -20 "$helper/helper.log" "$tmp/line.log" "$tmp"/job*.err 2>/dev/null || true
    systemctl --user status loft-helper --no-pager 2>/dev/null | tail -20 || true
  fi
  [ ! -x "$helper/loft" ] || "$helper/loft" helper remove >/dev/null 2>&1 || true
  "$repo/scripts/test-loft.sh" down "$tmp/loft" >/dev/null 2>&1 || true
  rm -rf "$tmp"
  exit $code
}
trap cleanup EXIT

ok() { echo "ok: $*"; }
die() { echo "FAILED: $*" >&2; exit 1; }
# Waits up to $1 seconds for the command after it to work.
within() {
  local left=$(($1 * 5))
  shift
  until "$@"; do
    left=$((left - 1))
    [ $left -gt 0 ] || die "waited too long for: $*"
    sleep 0.2
  done
}
# What Python expression $1 says of the page's answer, as v.
page() { curl -sf "$url/api/heavy-jobs" | python3 -c "import json, sys; v = json.load(sys.stdin); print($1)"; }
is() { [ "$(page "$1")" = "$2" ]; }
main_pid() { systemctl --user show loft-helper -p MainPID --value; }

LOFT_BIN=$bin "$repo/scripts/test-loft.sh" up "$tmp/loft" $port >/dev/null
line=$(curl -sf "$url/api/helper-macs/line" | python3 -c 'import json, sys; print(json.load(sys.stdin)["line"])')

lingered=$([ -e "/var/lib/systemd/linger/$(id -un)" ] && echo yes || echo no)
sh -c "$line" > "$tmp/line.log" 2>&1 &
joining=$!
within 20 is 'len(v["asks"])' 1
[ "$(page 'v["asks"][0]["system"]')" = linux ] || die "it doesn't say it is Linux"
grep -q "$(page 'v["asks"][0]["code"]')" "$tmp/line.log" || die "the terminal doesn't show the code"
[ ! -e "$helper" ] && [ ! -e "$unit" ] || die "something was installed before Allow"
curl -sf -o /dev/null -H 'content-type: application/json' -d '{"allow": true}' "$url/api/helper-macs/asks/$(page 'v["asks"][0]["id"]')"
wait $joining || die "the line failed"
within 20 is '[h["state"] for h in v["helpers"]]' "['online']"
within 20 grep -q "connected to" "$helper/helper.log"
ok "one line, and the code allowed: online"

[ "$(systemctl --user is-enabled loft-helper)" = enabled ] || die "the service isn't enabled"
[ -e "/var/lib/systemd/linger/$(id -un)" ] || die "it wouldn't start before the user logs in"
[ "$(ps -o user:32= -p "$(main_pid)" | tr -d ' ')" = "$(id -un)" ] || die "it doesn't run as the user"
! sudo ss -Hltnup | grep -q "pid=$(main_pid)," || die "it listens"
[ "$(stat -c %a "$helper/key")" = 600 ] || die "others can read the key"
first=$(main_pid)
kill -KILL "$first"
back() { [ "$(main_pid)" != 0 ] && [ "$(main_pid)" != "$first" ]; }
within 30 back
within 60 is '[h["state"] for h in v["helpers"]]' "['online']"
ok "a service of the user's, enabled, that starts again, and no port"

agent=$(curl -sf "$url/api/agents" | python3 -c 'import json, sys; print(next(a["id"] for a in json.load(sys.stdin) if a["name"] == "Dev"))')
workspace=$(ls -d "$tmp"/loft/data/loft/*/agent-local-storage)/$agent
mkdir -p "$workspace/game"
echo "a scene" > "$workspace/game/scene"
# As the agent's loft-heavy: its output in job$1.out, its errors in job$1.err.
job() {
  local n=$1
  shift
  (cd "$workspace" && LOFT_HEAVY_URL=$url/heavy/$agent "$bin" heavy-job "$@" > "$tmp/job$n.out" 2> "$tmp/job$n.err")
}
name=$(uname -n)
code=0
job 1 --mac "$name" --folder game --bring game/out --needs awk \
  sh -c 'pwd -P; cat game/scene; loft-heavy echo nested; mkdir -p game/out; echo made > game/out/film; echo oops >&2; systemd-inhibit --list --no-pager > game/out/held 2>&1; exit 7' || code=$?
[ $code = 7 ] || die "the exit code is $code"
[ "$(cat "$tmp/job1.out")" = "$helper/workspaces/$agent
a scene
nested" ] || die "the output: $(cat "$tmp/job1.out")"
grep -qx oops "$tmp/job1.err" && grep -q "^Ran on $name in " "$tmp/job1.err" || die "the errors: $(cat "$tmp/job1.err")"
[ "$(cat "$workspace/game/out/film")" = made ] || die "the results didn't come back"
ok "a job sent by name: output, exit code and results"
grep "A heavy job runs" "$workspace/game/out/held" | grep -q idle || die "it may sleep: $(cat "$workspace/game/out/held")"
! systemd-inhibit --list --no-pager | grep -q "A heavy job runs" || die "it is still held awake"
ok "awake during the job only"

code=0
job 2 --mac "$name" --folder game --needs no-such-program true || code=$?
[ $code = 1 ] && grep -q "$name has no no-such-program" "$tmp/job2.err" || die "a missing program: $(cat "$tmp/job2.err")"
job 3 --folder game sh -c 'pwd -P'
[ "$(cat "$tmp/job3.out")" = "$(cd "$workspace" && pwd -P)" ] || die "a job that doesn't name it ran there"
ok "a missing program is said, and a job that doesn't name it stays on Loft's own computer"
job 5 --any-computer --folder game --needs awk sh -c 'pwd -P'
[ "$(cat "$tmp/job5.out")" = "$helper/workspaces/$agent" ] && grep -q "^Ran on $name in " "$tmp/job5.err" || die "a job for any computer: $(cat "$tmp/job5.err")"
ok "a job that may run on any computer comes here by itself"

job 4 --mac "$name" --folder game sh -c 'setsid sleep 4567 & sleep 4568' &
waits=$!
runs() { pgrep -f '^sleep 456[78]$' >/dev/null; }
within 20 runs
curl -sf -o /dev/null -X POST "$url/api/heavy-jobs/$(page 'v["running"][0]["id"]')/cancel"
! runs || die "a cancelled job still runs"
wait $waits && die "a cancelled job ended well" || true
ok "a cancelled job is gone with all it started"

pid=$(main_pid)
curl -sf -o /dev/null -X DELETE "$url/api/helper-macs/$(page 'v["helpers"][0]["id"]')"
gone() { [ ! -e "$helper" ] && [ ! -e "$unit" ] && ! kill -0 "$pid" 2>/dev/null; }
within 40 gone
left=$(find "$HOME" "/var/lib/systemd/linger" -name '*loft*' -not -path "$repo/*" -not -path "$tmp/*" 2>/dev/null | grep -i helper || true)
[ -z "$left" ] || die "left behind: $left"
[ "$([ -e "/var/lib/systemd/linger/$(id -un)" ] && echo yes || echo no)" = "$lingered" ] || die "lingering isn't as it was"
ok "removed, with all that Loft put here"
