# Real tests on Windows, for a throwaway machine only: they change the system proxy and need administrator rights.
param([string]$Cli, [string]$App, [string]$Looks)
$ErrorActionPreference = 'Stop'; $Cli = (Resolve-Path $Cli).Path; $App = (Resolve-Path $App).Path
if (-not $env:CI) { throw 'This changes the system proxy. Run it in CI or in a virtual machine.' }
New-Item -ItemType Directory -Force $Looks, home | Out-Null; $env:LANEFUSE_HOME = (Resolve-Path home).Path
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
function State { $p = Get-ItemProperty $key; "$($p.ProxyEnable) $($p.ProxyServer) $($p.ProxyOverride)" }
function Check($name, $got, $want) { if ($got -ne $want) { throw "$name`: got '$got', expected '$want'" }; "ok   $name" }

'== links'; & $Cli links
'== the system proxy, set and put back'
Set-ItemProperty $key ProxyEnable 1; Set-ItemProperty $key ProxyServer 'old.example:8080'; Set-ItemProperty $key ProxyOverride 'keep.example'
$before = State
$p = Start-Process $Cli 'run --system-proxy --seconds 14' -PassThru -NoNewWindow; Start-Sleep 8
Check 'proxy points at LaneFuse' (Get-ItemProperty $key).ProxyServer '127.0.0.1:7799'
Check 'a program that follows the system proxy' (Invoke-WebRequest 'https://www.gstatic.com/generate_204' -UseBasicParsing).StatusCode 204
$p.WaitForExit(); Start-Sleep 1; Check 'put back after a normal end' (State) $before
$p = Start-Process $Cli 'run --system-proxy' -PassThru -NoNewWindow; Start-Sleep 8
Check 'on again' (Get-ItemProperty $key).ProxyServer '127.0.0.1:7799'
Stop-Process -Id $p.Id -Force; Start-Sleep 5; Check 'put back after a crash' (State) $before
Check 'no login entry left' ((Get-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce').Property -contains 'LaneFuseRestoreProxy') $false
Set-ItemProperty $key ProxyEnable 0

'== exact counting'
$size = 50000000; Copy-Item "$env:SystemRoot\System32\curl.exe" .\counted.exe
$get = Start-Job { param($d, $n) Set-Location $d; Start-Sleep 6; .\counted.exe -s -o NUL -w '%{size_download}' -r "0-$($n - 1)" https://dl.google.com/android/repository/android-ndk-r27c-windows.zip } -ArgumentList $PWD, $size
$apps = & $Cli apps --exact 22 --json | Out-String | ConvertFrom-Json
Check 'downloaded' (Receive-Job $get -Wait) "$size"
$a = $apps | Where-Object file -eq 'counted.exe'
"counted $($a.rx) bytes for a download of $size; $(@($a.peers).Count) addresses"
if (-not $a) { $apps | Sort-Object rx -Descending | Select-Object -First 12 name, file, path, rx, tx | Format-Table | Out-String }
if ($a.rx -lt $size -or $a.rx -gt $size * 1.05) { throw 'the count is off by more than 5%' }

'== blocking a program'
Import-Module NetSecurity
& $Cli block "$PWD\counted.exe"; .\counted.exe -s -m 6 -o NUL https://www.gstatic.com/generate_204; if ($LASTEXITCODE -eq 0) { throw 'still online after blocking' }; 'ok   blocked'
$p = Start-Process $Cli 'run' -PassThru -NoNewWindow; Start-Sleep 8
.\counted.exe -s -m 8 -o NUL -x socks5h://127.0.0.1:7799 https://www.gstatic.com/generate_204; if ($LASTEXITCODE -eq 0) { throw 'a blocked program gets out through LaneFuse' }; 'ok   blocked through LaneFuse as well'
Check 'another program is not' (curl.exe -s -m 10 -o NUL -w '%{http_code}' -x socks5h://127.0.0.1:7799 https://www.gstatic.com/generate_204) '204'
Stop-Process -Id $p.Id -Force
& $Cli block "$PWD\counted.exe" --undo; Check 'online again' (.\counted.exe -s -m 10 -o NUL -w '%{http_code}' https://www.gstatic.com/generate_204) '204'

'== safety'; & $Cli check
'== the window'
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 1
$w = Start-Process $App -PassThru; Start-Sleep 15; if ($w.HasExited) { throw 'the app closed by itself' }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
[System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$PWD\$Looks\windows.png"); Stop-Process -Id $w.Id; Start-Sleep 2
if (Test-Path "$env:LANEFUSE_HOME\window-error.txt") { Get-Content "$env:LANEFUSE_HOME\window-error.txt"; throw 'a page in the window broke' }; 'ok   no page broke'
'== installing, and uninstalling while it is on'
Set-ItemProperty $key ProxyEnable 1; $before = State
Set-Content "$env:LANEFUSE_HOME\settings.json" '{"fuseOnStart":true}'
Start-Process (Get-Item target\release\bundle\nsis\*-setup.exe).FullName '/S' -Wait
$dir = "$env:LOCALAPPDATA\LaneFuse"; Check 'installed' (Test-Path "$dir\lanefuse.exe") $true
Start-Process "$dir\lanefuse.exe" '--hidden'; Start-Sleep 12
Check 'on after the start' (Get-ItemProperty $key).ProxyServer '127.0.0.1:7799'
Start-Process "$dir\uninstall.exe" '/S' -Wait; Start-Sleep 8
Check 'the program is gone' (Test-Path "$dir\lanefuse.exe") $false
Check 'the old proxy is back' (State) $before
Set-ItemProperty $key ProxyEnable 0
'== all good'
