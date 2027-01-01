# Makes this Windows PC run heavy jobs for the Loft at @URL@: sets up a Linux of Loft's own in WSL, beside any the user has,
# and joins that one as a Linux computer joins (install.sh). For Windows PowerShell 5.1 too. Everything is in a block, so a
# download cut short runs nothing. It never calls exit, which would close the user's window.
& {
  $ErrorActionPreference = 'Stop'
  $url = '@URL@'
  $name = 'Loft'
  $dir = Join-Path $env:USERPROFILE '.loft-helper'
  $task = "Loft helper ($env:USERNAME)"
  # wsl.exe's own words are UTF-16 otherwise.
  $utf8 = $env:WSL_UTF8
  $env:WSL_UTF8 = '1'

  function Fail($why) { throw $why }

  # The WSL Linux called Loft, if there is one.
  function Get-Linux {
    Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss' -ErrorAction SilentlyContinue |
      Where-Object { $_.GetValue('DistributionName') -eq $name }
  }

  # Runs a script there as $user. In base64, as PowerShell 5.1 loses quotes on the way to a program.
  function Invoke-Linux($user, $script) {
    $text = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($script.Replace("`r", '')))
    wsl.exe -d $name -u $user --cd / --exec sh -c "echo $text | base64 -d | sh" | Out-Host
  }

  function Remove-Loft {
    if (Get-Linux) { wsl.exe --unregister $name | Out-Null }
    Unregister-ScheduledTask -TaskName $task -Confirm:$false -ErrorAction SilentlyContinue
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
  }

  # Windows, WSL and the way to Loft, before anything is downloaded.
  function Test-Computer {
    if ($env:OS -ne 'Windows_NT') { Fail 'This line is for Windows. On a Mac or a Linux computer, paste the other one. Nothing was installed.' }
    # 9 is x64. The variables say x64 on an ARM PC too, when PowerShell itself is an x64 one.
    if (@(Get-CimInstance Win32_Processor)[0].Architecture -ne 9) { Fail 'A Windows PC that helps Loft needs an Intel or AMD processor (x64), and this one has another kind. Nothing was installed.' }
    if ([Environment]::OSVersion.Version.Build -lt 19041) { Fail 'This Windows is too old for Loft. Update it to Windows 11, or to the latest Windows 10, then paste the line again. Nothing was installed.' }

    $policy = Get-ItemProperty 'HKLM:\Software\Policies\WSL' -ErrorAction SilentlyContinue
    if ($policy -and $policy.AllowWSL -eq 0) { Fail 'Whoever manages this PC turned WSL off, the part of Windows that runs Linux. Ask them to allow it, then paste the line again. Nothing was installed.' }
    # wsl.exe is there without WSL too, and then waits for a key: its services tell. vmcompute and hns come with the Virtual Machine Platform.
    if (@(Get-Service WSLService, vmcompute, hns -ErrorAction SilentlyContinue).Count -lt 3) {
      Fail "WSL, the part of Windows that runs Linux, isn't installed or not whole. Right-click Start, open Terminal (Admin) or PowerShell (Admin), and run:`n`n    wsl --install --no-distribution`n`nRestart Windows, then paste Loft's line again.`n`nAn older Windows 10 may refuse that and ask for a distribution. Then run these two there instead, and restart Windows:`n`n    dism /online /enable-feature /featurename:Microsoft-Windows-Subsystem-Linux /all /norestart`n    dism /online /enable-feature /featurename:VirtualMachinePlatform /all /norestart`n`nAfter the restart, run this, then paste Loft's line again:`n`n    wsl --update --web-download`n`nNothing was installed."
    }
    # The first number, whatever the language of the words before it.
    $said = (wsl.exe --version | Out-String)
    if (-not ($said -match '\d+\.\d+\.\d+') -or [version]$Matches[0] -lt [version]'2.5.9') {
      Fail "WSL, the part of Windows that runs Linux, is too old here. Run this, then paste Loft's line again:`n`n    wsl --update`n`nNothing was installed."
    }
    if (-not (Get-CimInstance Win32_ComputerSystem).HypervisorPresent) {
      Fail "This PC's processor doesn't let Windows run a virtual machine, which WSL needs. Turn on virtualization in the PC's firmware settings (BIOS or UEFI), where it is called Intel VT-x, AMD-V or SVM Mode, then paste the line again. Nothing was installed."
    }

    try { Invoke-WebRequest "$url/helper/windows" -UseBasicParsing -TimeoutSec 20 | Out-Null }
    catch { Fail "This PC can't reach Loft at $url. Check that Tailscale is on and connected here and on the Mac Loft runs on, then paste the line again. Nothing was installed. ($($_.Exception.Message))" }

    $linux = Get-Linux
    if ($linux -and -not $linux.GetValue('BasePath').EndsWith("$dir\linux", 'OrdinalIgnoreCase')) {
      Fail "You have a WSL Linux called $name that isn't this Loft's, and Loft doesn't touch it. Rename or remove yours, then paste the line again. Nothing was installed."
    }
  }

  # As root in Loft's Linux. The user its jobs run as has no sudo: root there can open the Windows drives, and those of the
  # user's other Linuxes. Windows also serves its drives on a VSOCK port, which needs no root: no job gets such a socket,
  # not through io_uring or a 32-bit call either. Nor WSLg's folders, with the microphone and the Windows desktop.
  # All that runs as that user is in user@, or in loft-join with the same limits. Whatever else starts something as them
  # (WSL runs login -f for a user, and a job can ask it to) finds no shell, which would read files a job wrote.
  $setup = @'
set -eu
mkdir -p /etc/cloud && touch /etc/cloud/cloud-init.disabled
id loft >/dev/null 2>&1 || useradd --create-home --shell /usr/sbin/nologin loft
grep -q 'user != loft' /etc/pam.d/login || sed -i '1i account requisite pam_succeed_if.so quiet user != loft' /etc/pam.d/login
cat > /etc/wsl.conf <<'CONF'
[boot]
systemd=true
[user]
default=root
[automount]
enabled=false
mountFsTab=false
[interop]
enabled=false
appendWindowsPath=false
CONF
mkdir -p /etc/systemd/system/user@.service.d /etc/systemd/system/loft-join.service.d /var/lib/systemd/linger
cat > /etc/systemd/system/user@.service.d/loft.conf <<'CONF'
[Service]
RestrictAddressFamilies=~AF_VSOCK
SystemCallFilter=~io_uring_setup:ENOSYS
SystemCallArchitectures=native
InaccessiblePaths=-/mnt/wslg -/tmp/.X11-unix
Environment=SHELL=/bin/bash
CONF
cp /etc/systemd/system/user@.service.d/loft.conf /etc/systemd/system/loft-join.service.d/
touch /var/lib/systemd/linger/loft
# Nor by cron, which would start it outside user@.
echo root > /etc/cron.allow
echo root > /etc/at.allow
# The tools of the graphics card's Windows driver, such as nvidia-smi.
echo 'PATH="$PATH:/usr/lib/wsl/lib"' > /etc/profile.d/loft.sh
# What Windows reads (run.ps1): whether a job runs, which holds off sleep, and that Loft removed the helper.
cat > /usr/local/bin/loft-watch <<'WATCH'
#!/bin/sh
while [ -d /home/loft/.local/share/loft-helper ]; do
  if grep -qsx 'WHO=Loft' /run/systemd/inhibit/*[0-9]; then echo busy; else echo idle; fi || exit
  sleep 5
done
echo removed
WATCH
chmod 755 /usr/local/bin/loft-watch
'@

  # Joins as a Linux computer does, as its user. 20 when Loft can't be reached from there, 21 when only the helper can't yet.
  $join = @'
cat > /usr/local/bin/loft-join <<'JOIN'
for n in $(seq 60); do [ -S "/run/user/$(id -u)/bus" ] && break; sleep 1; done
cd
for n in $(seq 10); do why=$(curl -fsS --max-time 20 -o install.sh '@URL@/helper/install' 2>&1) && break; sleep 2; done
[ -z "$why" ] || { rm -f install.sh; echo "$why" >&2; exit 20; }
LOFT_SYSTEM=windows sh install.sh </dev/null || { code=$?; rm -f install.sh; [ $code = 21 ] || code=1; exit $code; }
rm -f install.sh
JOIN
for n in $(seq 60); do [ -S /run/dbus/system_bus_socket ] && break; sleep 1; done
# A try whose window was closed goes on there, with a code nobody sees.
systemctl stop loft-join 2>/dev/null
systemd-run --quiet --collect --pipe --wait --unit=loft-join --uid=loft sh /usr/local/bin/loft-join </dev/null
'@

  # Runs in the background from login on. WSL stops a Linux that nothing in Windows uses, so this uses it. It keeps the PC awake
  # while a job runs, and once Loft removed the helper, or the user Loft's Linux, it removes the rest and itself.
  $run = @'
$name = 'Loft'
$task = "Loft helper ($env:USERNAME)"
$power = Add-Type -Namespace Loft -Name Power -PassThru -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);'
function Test-Linux {
  Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss' -ErrorAction SilentlyContinue |
    Where-Object { $_.GetValue('DistributionName') -eq $name -and $_.GetValue('BasePath').EndsWith("$PSScriptRoot\linux", 'OrdinalIgnoreCase') }
}
while (Test-Linux) {
  $said = ''
  wsl.exe -d $name -u root --cd / --exec /usr/local/bin/loft-watch | ForEach-Object {
    $said = $_
    # ES_CONTINUOUS, with ES_SYSTEM_REQUIRED while a job runs: the PC stays awake, its screen may sleep.
    [void]$power::SetThreadExecutionState($(if ($said -eq 'busy') { [uint32]2147483649 } else { [uint32]2147483648 }))
  }
  [void]$power::SetThreadExecutionState([uint32]2147483648)
  if ($said -eq 'removed') { wsl.exe --unregister $name | Out-Null }
  if (Test-Linux) { Start-Sleep 10 }
}
Remove-Item $PSScriptRoot -Recurse -Force
Unregister-ScheduledTask -TaskName $task -Confirm:$false
'@

  $new = $false
  try {
    Test-Computer
    # One that has no run.ps1 was cut short.
    if (-not (Test-Path "$dir\run.ps1")) { Remove-Loft }
    if (-not (Get-Linux)) {
      $new = $true
      Write-Host "Setting up a Linux for Loft inside Windows, apart from your files. It downloads about 400 MB..."
      New-Item $dir -ItemType Directory -Force | Out-Null
      # Microsoft's list says where it is, and WSL checks it against the checksum there.
      wsl.exe --install Ubuntu-24.04 --name $name --location "$dir\linux" --version 2 --no-launch | Out-Host
      # It also ends well when it only turned on parts of Windows.
      $linux = Get-Linux
      if (-not $linux) { Fail "WSL couldn't set up Loft's Linux: it says why above. If it asks you to restart Windows, do, then paste the line again." }
      # Its own first start asks for a user name.
      Set-ItemProperty $linux.PSPath RunOOBE 0
    }
    Invoke-Linux root $setup
    if ($LASTEXITCODE -ne 0) { Fail "Loft's Linux couldn't be set up. Restart Windows, then paste the line again." }
    # So it starts again with its settings.
    if ($new) { wsl.exe --terminate $name | Out-Null }

    Set-Content "$dir\run.ps1" $run -Encoding ASCII
    $me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    # conhost --headless: with no window.
    $action = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument "--headless powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$dir\run.ps1`""
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
    Register-ScheduledTask -TaskName $task -Action $action -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $me) -Settings $settings `
      -Principal (New-ScheduledTaskPrincipal -UserId $me -LogonType Interactive -RunLevel Limited) -Description "Loft's helper, which runs heavy jobs in its own Linux" -Force | Out-Null

    # The code lasts 2 minutes, and the user may have left during the download.
    if ($new) {
      Write-Host "Loft's Linux is ready. Press Enter to ask Loft, which then shows a code to compare."
      Read-Host | Out-Null
    }
    Invoke-Linux root $join
    if ($LASTEXITCODE -eq 20) { Fail "Windows reaches Loft at $url, but the Linux inside it doesn't: it says why above. Run wsl --update, restart Windows, then paste the line again." }
    $joined = $LASTEXITCODE
    if ($joined -notin 0, 21) { Fail "This PC wasn't added." }

    # From here on it is kept.
    $new = $false
    Start-ScheduledTask $task
    if ($joined -eq 21) { Fail "This PC was added, but it can't run jobs yet: Loft's helper hasn't reached Loft, and says why above. It goes on trying by itself, and Settings > Heavy jobs in Loft shows this PC as Online once it does." }
    Write-Host "This PC now runs heavy jobs for Loft, in a Linux of its own. It starts by itself when you log in to Windows."
    $global:LASTEXITCODE = 0
  } catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    if ($new) {
      Remove-Loft
      Write-Host "Loft's Linux was deleted again."
    }
    $global:LASTEXITCODE = 1
  } finally {
    $env:WSL_UTF8 = $utf8
  }
}
