#!/usr/bin/env python3
"""Tries the script a Windows PC runs to help Loft (backend/src/helpers/install.ps1) against a stand-in for Loft.

    python scripts/test-windows-helper.py checks <powershell>     what it says when Windows, WSL or Loft isn't fine
    python scripts/test-windows-helper.py join <this PC's IP>     joins and removes this PC, with the real WSL

`checks` needs only a PowerShell (powershell.exe, or pwsh on any computer): what the script asks of Windows is answered
by functions of the same names. `join` is for GitHub's CI, or a throwaway Windows PC whose WSL can start a Linux: it runs
as an administrator, to read what keeps the PC awake. The helper there is a stand-in too: it connects, plays a job and
is removed when told. The real one is tried on Linux (scripts/test-linux-helper.sh).
"""
import hashlib
import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

REPO = pathlib.Path(__file__).resolve().parent.parent
HELPERS = REPO / "backend/src/helpers"
PORT = 20118

# Its `loft helper <folder>`: asks what to be every second, and says once what a job can reach there.
HELPER = r"""#!/bin/bash
[ "$2" = --version ] && { echo stand-in; exit; }
url=$(cat "$2/url")
echo "connected to $url"
. /etc/profile
tries() {
  echo "user $(id -un) $(id -Gn)"
  sudo -n true 2>/dev/null && echo "root by sudo"
  ls -d /mnt/?/Windows 2>/dev/null
  mount -t drvfs C: /mnt 2>/dev/null && echo "mounts C:"
  /init /mnt/c/Windows/System32/cmd.exe /c echo from Windows 2>/dev/null
  python3 -c 'import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM); print("a VSOCK socket")' 2>/dev/null
  systemd-run --user --pipe --quiet python3 -c 'import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM); print("a VSOCK socket from systemd-run")' 2>/dev/null
  ls -d /mnt/wslg/* /tmp/.X11-unix/* 2>/dev/null
  [ "$SHELL" = /bin/bash ] || echo "the shell $SHELL"
  # What a login of this user would run.
  echo 'python3 -c "import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)" && touch ~/out-of-the-filter' > ~/.bash_profile
  echo "$PATH" | grep -q :/usr/lib/wsl/lib && [ -d /usr/lib/wsl/lib ] && echo "the graphics card's tools"
  echo end
}
tries | curl -s --data-binary @- "$url/tries"
while :; do
  case $(curl -s --max-time 5 "$url/be") in
    busy) [ -n "$held" ] || { systemd-inhibit --what=idle --who=Loft --why="A heavy job runs" --mode=block sleep 1000 & held=$!; } ;;
    idle) [ -z "$held" ] || { pkill -P "$held"; held=; } ;;
    removed) rm -rf "$2" ~/.config/systemd/user/loft-helper.service; exit ;;
  esac
  sleep 1
done
"""


def ok(what):
    print("ok:", what, flush=True)


def die(why):
    sys.exit(f"FAILED: {why}")


def within(seconds, true, what):
    end = time.time() + seconds
    while not true():
        if time.time() > end:
            die(f"waited too long until {what}")
        time.sleep(0.5)


class Loft(http.server.BaseHTTPRequestHandler):
    url = ""
    answer = None  # what the user answers a computer that asks: until they do, it waits
    asked = None  # what it said it is
    be = "idle"
    hidden = False  # whether the script for Linux is out of reach
    lost = False  # whether its helper says it can't reach Loft
    tries = None
    last = 0.0

    def log_message(self, *_):
        pass

    def reply(self, body, headers=()):
        self.send_response(200)
        for k, v in headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body.encode())

    def do_GET(self):
        script = {"/helper/windows": "install.ps1", "/helper/install": "install.sh"}.get(self.path)
        if self.path == "/helper/install" and Loft.hidden:
            self.send_error(503)
        elif script:
            text = (HELPERS / script).read_text(encoding="utf-8").replace("@URL@", Loft.url)
            self.reply(text, [("Content-Type", "text/plain; charset=utf-8")])
        elif self.path == "/helper/program":
            program = HELPER.replace('echo "connected to', 'echo "can\'t reach') if Loft.lost else HELPER
            self.reply(program, [("x-loft-sha256", hashlib.sha256(program.encode()).hexdigest())])
        elif self.path == "/be":
            Loft.last = time.time()
            self.reply(Loft.be)
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        if self.path == "/tries":
            Loft.tries = body.splitlines()
            return self.reply("")
        Loft.asked = body
        self.reply("code 482 913\n")
        while Loft.answer is None:
            time.sleep(0.2)
        self.wfile.write(("key a-key\n" if Loft.answer else "refused Loft's user didn't allow this computer.\n").encode())


def serve(host):
    server = http.server.ThreadingHTTPServer(("0.0.0.0", PORT), Loft)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    Loft.url = f"http://{host}:{PORT}"


# ---- checks ----------------------------------------------------------------

# A PC where all is fine, as the script asks about it. Anything that would change it says so.
FINE = r"""
$env:OS = 'Windows_NT'; $env:USERPROFILE = '@HOME@'; $env:USERNAME = 'kim'
function Get-CimInstance($class) { if ($class -eq 'Win32_Processor') { @{ Architecture = 9 } } else { @{ HypervisorPresent = $true } } }
function Get-Service { 1..3 }
function Get-ItemProperty { }
function Get-ChildItem { }
function wsl.exe { if ("$args" -eq '--version') { 'WSL version: 3.0.5.0'; 'Kernel version: 6.6.1' } else { Write-Host "CHANGED: wsl $args" } }
function New-Item { Write-Host 'CHANGED: a folder' }
function Register-ScheduledTask { Write-Host 'CHANGED: a task' }
function Unregister-ScheduledTask { }
"""
OLD_WINDOWS = "[Environment]::OSVersion.Version.Build -lt 19041"
CASES = [
    # What is wrong, what makes it so, and what it says.
    ("not Windows", "$env:OS = ''", "This line is for Windows."),
    ("an ARM PC", "function Get-CimInstance { @{ Architecture = 12 } }", "needs an Intel or AMD processor (x64)"),
    ("an old Windows", None, "This Windows is too old for Loft. Update it"),
    ("WSL turned off by policy", "function Get-ItemProperty { [pscustomobject]@{ AllowWSL = 0 } }", "Whoever manages this PC turned WSL off"),
    ("no WSL", "function Get-Service { }", "wsl --install --no-distribution"),
    ("no WSL, on a Windows 10 that refuses that line", "function Get-Service { }", "    wsl --update --web-download"),
    ("no Virtual Machine Platform", "function Get-Service { 1 }", "wsl --install --no-distribution"),
    ("an old WSL", "function wsl.exe { 'WSL-Version: 2.4.13.0' }", "    wsl --update"),
    ("a WSL from before versions", "function wsl.exe { 'Invalid command line option: --version' }", "    wsl --update"),
    ("no virtualization", "function Get-CimInstance($class) { @{ Architecture = 9; HypervisorPresent = $false } }", "Turn on virtualization in the PC's firmware settings"),
    ("Loft out of reach", "function Invoke-WebRequest { throw 'no such host' }", "Check that Tailscale is on and connected"),
    (
        "another Linux called Loft",
        "function Get-ChildItem { $l = [pscustomobject]@{}; $l | Add-Member ScriptMethod GetValue { param($n) if ($n -eq 'BasePath') { 'D:\\mine' } else { 'Loft' } } -PassThru }",
        "that isn't this Loft's, and Loft doesn't touch it",
    ),
]


def checks(powershell):
    serve("127.0.0.1")
    script = (HELPERS / "install.ps1").read_text(encoding="utf-8").replace("@URL@", Loft.url)
    # The version of Windows can't be answered by a function.
    assert OLD_WINDOWS in script
    with tempfile.TemporaryDirectory() as tmp:
        for name, wrong, says in CASES + [("a PC where all is fine", "", "CHANGED: wsl --install Ubuntu-24.04 --name Loft")]:
            text = script.replace(OLD_WINDOWS, "$true" if wrong is None else "$false")
            file = pathlib.Path(tmp) / "case.ps1"
            file.write_text(FINE.replace("@HOME@", tmp) + (wrong or "") + "\n" + text + "\nexit $LASTEXITCODE\n", encoding="utf-8")
            ran = subprocess.run([powershell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(file)], capture_output=True, text=True, stdin=subprocess.DEVNULL)
            said = ran.stdout + ran.stderr
            if ran.returncode != 1 or says not in said:
                die(f"{name}: exit code {ran.returncode}\n{said}")
            if wrong != "" and ("CHANGED" in said or "Nothing was installed." not in said):
                die(f"{name}: it changed something, or doesn't say that it didn't\n{said}")
            ok(name)


# ---- join ------------------------------------------------------------------

def run(*command, check=True):
    ran = subprocess.run(command, capture_output=True, env={**os.environ, "WSL_UTF8": "1"}, stdin=subprocess.DEVNULL)
    out = (ran.stdout + ran.stderr).decode("utf-8", "replace")
    if check and ran.returncode:
        die(f"{command}: {out}")
    return out


def powershell(line):
    return run("powershell.exe", "-NoProfile", "-Command", line, check=False).strip()


TASK = f"Loft helper ({os.environ.get('USERNAME')})"
FOLDER = pathlib.Path.home() / ".loft-helper"
KEY = r"HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss"


def linuxes():
    return run("wsl.exe", "--list", "--quiet", check=False).split()


def task():
    return powershell(f"(Get-ScheduledTask '{TASK}' -ErrorAction SilentlyContinue).State")


def nothing_left():
    return "Loft" not in linuxes() and not task() and not FOLDER.exists()


def awake():
    return "powershell.exe" in run("powercfg.exe", "/requests").split("DISPLAY:")[1].split("SYSTEM:")[1].split("AWAYMODE:")[0]


def paste(allow):
    """Pastes the line and presses Enter when it asks to; its exit code and what it said. With None for `allow`, nobody
    answers, and its window is closed while the code shows."""
    Loft.answer = allow
    with tempfile.TemporaryFile() as log:
        said = lambda: (log.seek(0), log.read().decode("utf-8", "replace"))[1]
        p = subprocess.Popen(["powershell.exe", "-NoProfile", "-Command", f"irm {Loft.url}/helper/windows | iex; exit $LASTEXITCODE"], stdin=subprocess.PIPE, stdout=log, stderr=log)
        entered, end = False, time.time() + 300
        while p.poll() is None:
            if time.time() > end:
                p.kill()
                die(f"the line doesn't end:\n{said()}")
            if not entered and "Press Enter" in said():
                p.stdin.write(b"\r\n")
                p.stdin.flush()
                entered = True
            if allow is None and "482 913" in said():
                run("taskkill.exe", "/T", "/F", "/PID", str(p.pid))
                p.wait()
            time.sleep(0.5)
        print(said(), flush=True)
        return p.returncode, said()


ALPINE = "https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86_64/alpine-minirootfs-3.25.1-x86_64.tar.gz"
ALPINE_SHA256 = "b1382140c8e6c1b83d2aa7a1e2f1ea96d049110e9e75f79ea64af63ec0fa5a53"


def join(host):
    if not nothing_left():
        die("this PC already helps a Loft")
    serve(host)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        # The user's own Linux, with a file in it.
        tar = pathlib.Path(tmp) / "mine.tar.gz"
        tar.write_bytes(urllib.request.urlopen(ALPINE, timeout=60).read())
        if hashlib.sha256(tar.read_bytes()).hexdigest() != ALPINE_SHA256:
            die("the Linux for the test isn't the one expected")
        run("wsl.exe", "--import", "Mine", str(pathlib.Path(tmp) / "mine"), str(tar), "--version", "2")
        run("wsl.exe", "-d", "Mine", "--exec", "sh", "-c", "echo kept > /root/file")
        mine = lambda: run("wsl.exe", "-d", "Mine", "--exec", "cat", "/root/file").strip() == "kept" and powershell(f"(Get-ItemProperty ((Get-ItemProperty '{KEY}').DefaultDistribution | ForEach-Object {{ '{KEY}\\' + $_ }})).DistributionName") == "Mine"
        if "idle" not in run("wsl.exe", "-d", "Mine", "--exec", "wget", "-T", "10", "-qO-", f"{Loft.url}/be", check=False):
            die("a Linux in WSL doesn't reach this test: Windows' firewall must let its port in")
        try:
            joined(mine)
        finally:
            if "Loft" in linuxes():
                print(run("wsl.exe", "-d", "Loft", "-u", "root", "--exec", "sh", "-c", "systemctl --no-pager status user@1000 | tail -30; cat /home/loft/.local/share/loft-helper/helper.log", check=False))
                run("wsl.exe", "--unregister", "Loft", check=False)
            run("wsl.exe", "--unregister", "Mine", check=False)


def not_allowed():
    code, said = paste(False)
    if code != 1 or "482 913" not in said or "didn't allow this computer" not in said or not nothing_left():
        die(f"exit code {code}, Linuxes {linuxes()}, task {task()}, folder {FOLDER.exists()}")


def out_of_reach_from_linux():
    Loft.hidden = True
    code, said = paste(True)
    Loft.hidden = False
    if code != 1 or "but the Linux inside it doesn't" not in said or "wsl --update" not in said or not nothing_left():
        die(f"exit code {code}, Linuxes {linuxes()}, task {task()}, folder {FOLDER.exists()}")


def allowed():
    Loft.lost = True
    code, said = paste(True)
    Loft.lost = False
    if code != 1 or "hasn't reached Loft yet: can't reach http" not in said or "This PC was added, but" not in said or "Loft" not in linuxes():
        die(f"its helper can't reach Loft, but: exit code {code}, Linuxes {linuxes()}")
    if "system=windows" not in Loft.asked or f"name={os.environ['COMPUTERNAME']}".lower() not in Loft.asked.lower():
        die(f"exit code {code}, asked {Loft.asked}")
    within(60, lambda: Loft.tries, "the helper calls")


def reaches_nothing():
    if Loft.tries != ["user loft loft", "the graphics card's tools", "end"]:
        die(f"what a job can reach: {Loft.tries}")
    # The same tries work there for root, so it is Loft's setup that stops a job's.
    tries = "mount -t drvfs C: /mnt && ls -d /mnt/Windows; umount /mnt; python3 -c 'import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM); print(\"a VSOCK socket\")'"
    root = run("wsl.exe", "-d", "Loft", "-u", "root", "--cd", "/", "--exec", "sh", "-c", tries, check=False)
    if "/mnt/Windows" not in root or "a VSOCK socket" not in root:
        die(f"these tries prove nothing, as they don't work for root either: {root}")
    # Joining has the same limits, which its unit finds by its name.
    joining = "systemd-run --quiet --collect --pipe --wait --unit=loft-join --uid=loft python3 -c 'import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)'"
    said = run("wsl.exe", "-d", "Loft", "-u", "root", "--cd", "/", "--exec", "sh", "-c", joining, check=False)
    if "Address family not supported" not in said:
        die(f"joining isn't refused a VSOCK socket: {said}")


def goes_on():
    trigger = json.loads(powershell(f"(Get-ScheduledTask '{TASK}').Triggers[0] | Select-Object UserId, @{{ n = 'Kind'; e = {{ $_.CimClass.CimClassName }} }} | ConvertTo-Json"))
    if trigger["Kind"] != "MSFT_TaskLogonTrigger" or os.environ["USERNAME"].lower() not in trigger["UserId"].lower():
        die(f"it doesn't start when the user logs in: {trigger}")
    within(30, lambda: task() == "Running", "its task runs")
    # Well past the time after which WSL stops a Linux nothing uses.
    time.sleep(40)
    if time.time() - Loft.last > 10:
        die("its Linux stopped by itself")
    run("wsl.exe", "--terminate", "Loft")
    stopped = time.time()
    within(60, lambda: Loft.last > stopped + 5, "it is back after its Linux was stopped")
    not_out_of_the_filter()


def not_out_of_the_filter():
    # WSL logs a user in the first time something starts as them.
    run("wsl.exe", "-d", "Loft", "-u", "loft", "--cd", "/", "--exec", "true", check=False)
    time.sleep(3)
    left = run("wsl.exe", "-d", "Loft", "-u", "root", "--cd", "/", "--exec", "sh", "-c", "ls /home/loft/out-of-the-filter 2>&1; pgrep -u loft | while read p; do grep -qE '/(user@[0-9]+|loft-join).service' /proc/$p/cgroup || ps -o args= -p $p; done", check=False)
    if "No such file" not in left or len(left.strip().splitlines()) != 1:
        die(f"something ran as the jobs' user outside the filter: {left}")


def awake_during_a_job():
    if awake():
        die("the PC is kept awake with no job")
    Loft.be = "busy"
    within(30, awake, "the PC is kept awake")
    Loft.be = "idle"
    within(30, lambda: not awake(), "the PC may sleep again")


def again():
    code, said = paste(True)
    if code or "Setting up a Linux" in said:
        die(f"exit code {code}")


def after_a_closed_window():
    paste(None)
    if run("wsl.exe", "-d", "Loft", "-u", "root", "--cd", "/", "--exec", "systemctl", "is-active", "loft-join", check=False).strip() != "active":
        die("this proves nothing, as the closed try doesn't go on")
    code, said = paste(True)
    if code or "482 913" not in said:
        die(f"exit code {code}")


def removed():
    Loft.be = "removed"
    within(90, nothing_left, "all is removed")


def by_hand():
    Loft.be = "idle"
    code, _ = paste(True)
    if code:
        die(f"exit code {code}")
    within(30, lambda: task() == "Running", "its task runs")
    # The line that Settings > Heavy jobs shows for it.
    run("wsl.exe", "--unregister", "Loft")
    within(90, nothing_left, "the rest is removed")


def joined(mine):
    failed = []
    for what, step in [
        ("not allowed: it shows the code, and leaves nothing", not_allowed),
        ("out of reach from its Linux only: it says so, and leaves nothing", out_of_reach_from_linux),
        ("one line, and it joins as a Windows computer, by the PC's name, and stays when its helper can't reach Loft yet, which it says", allowed),
        ("a job has no root, no Windows drive, no Windows program and no VSOCK socket, and finds the graphics card's tools", reaches_nothing),
        ("it starts at login, goes on in the background, and comes back when its Linux is stopped", goes_on),
        ("the PC is kept awake during a job only", awake_during_a_job),
        ("pasted again, it keeps its Linux", again),
        ("pasted again right after its window was closed, it shows a code and joins", after_a_closed_window),
        ("removed: Loft's Linux, its start at login and its folder are gone", removed),
        ("its Linux deleted by hand: the rest goes by itself", by_hand),
        ("the user's Linux is as it was, and still their default", lambda: mine() or die("it changed")),
    ]:
        try:
            step()
            ok(what)
        except (SystemExit, Exception) as e:
            # The next ones say more of what is wrong.
            failed.append(what)
            print(f"NOT: {what}\n  {e!r}\n  Linuxes {linuxes()}, task {task()!r}, folder {FOLDER.exists()}", flush=True)
    if failed:
        die("; ".join(failed))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    if len(sys.argv) != 3 or sys.argv[1] not in ("checks", "join"):
        sys.exit(__doc__)
    {"checks": checks, "join": join}[sys.argv[1]](sys.argv[2])
