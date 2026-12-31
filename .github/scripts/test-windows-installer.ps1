# Installs, starts, updates and uninstalls the Rollcall Connector for Windows,
# for the user who runs it. For tests.yml's Windows machine: it deletes an
# installed one's pairing and settings.
#
#   test-windows-installer.ps1 <the installer>
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$name = 'Rollcall Connector'
$app = "$env:LOCALAPPDATA\Programs\$name"
$exe = "$app\$name.exe"
$data = "$env:LOCALAPPDATA\$name"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

function Assert($Is, [string]$What) {
    if (-not $Is) { throw "Not so: $What" }
    Write-Host "ok: $What"
}
function Wait-Until([scriptblock]$Is, [string]$What) {
    for ($i = 0; $i -lt 60; $i++) {
        if (& $Is) { Write-Host "ok: $What"; return }
        Start-Sleep -Milliseconds 500
    }
    throw "Not within 30 seconds: $What"
}
function Invoke-Program([string]$Path, [string[]]$Arguments) {
    # With a limit, since a message box on a machine without anyone waits
    # for good.
    $process = Start-Process $Path $Arguments -PassThru
    $null = $process.Handle # Without it, there is no exit code.
    if (-not $process.WaitForExit(120000)) {
        $process.Kill()
        throw "$Path $Arguments didn't end"
    }
    Assert ($process.ExitCode -eq 0) "$(Split-Path $Path -Leaf) $Arguments ends with 0 ($($process.ExitCode))"
}
function Get-App { Get-Process $name -ErrorAction SilentlyContinue }
function Get-AppCount { @(Get-App).Count }
function Get-Startup { (Get-ItemProperty $run).PSObject.Properties[$name].Value }
function Test-Startup { $null -ne (Get-Item $run).GetValue($name) }
function Test-Key { [bool](cmdkey /list | Select-String -SimpleMatch "target=$name" -Quiet) }
function Get-PageStatus([string]$Path, [string]$HostName) {
    $given = @()
    if ($HostName) { $given = '-H', "Host: $HostName" }
    curl.exe -s -o NUL -w '%{http_code}' @given "http://127.0.0.1:$port$Path"
}
function Uninstall([string[]]$More) {
    Invoke-Program "$app\unins000.exe" ($silent + $More)
    # The uninstaller finishes from a copy of itself.
    Wait-Until { -not (Test-Path $app) } 'its folder is gone'
    Assert ((Get-AppCount) -eq 0) 'it stopped'
    Assert (-not (Test-Startup)) "it doesn't start at sign-in any more"
    Assert (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\$name.lnk")) 'its Start menu entry is gone'
}

try {
    Assert (-not (Test-Path $data)) 'nothing of it was here'

    Write-Host '--- Install'
    Invoke-Program $Setup ($silent + "/LOG=$env:TEMP\install.log")
    Assert (Test-Path $exe) 'the app is there'
    Assert (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\$name.lnk") 'it has a Start menu entry'
    Assert ((Get-Startup) -ceq "`"$exe`" --background") 'it starts at sign-in'
    Assert ((Get-AppCount) -eq 0) "a silent install doesn't start it"

    Write-Host '--- Start'
    Start-Process $exe '--background'
    Wait-Until { (Test-Path "$data\connector.log") -and (Select-String 'page is on 127\.0\.0\.1:(\d+)' "$data\connector.log" -Quiet) } 'its log has its page'
    $port = (Select-String 'page is on 127\.0\.0\.1:(\d+)' "$data\connector.log").Matches[-1].Groups[1].Value
    Wait-Until { (Get-PageStatus '/') -eq '200' } 'its page answers'
    Assert ((curl.exe -s "http://127.0.0.1:$port/") -match "<title>$name</title>") "the page is built in"
    Assert ((Get-PageStatus '/api/state') -eq '401') 'the page wants to be opened from the icon'
    Assert ((Get-PageStatus '/' 'example.com') -eq '403') 'it refuses another name'
    Assert (@(Get-NetTCPConnection -OwningProcess (Get-App).Id -State Listen | Where-Object LocalAddress -ne '127.0.0.1').Count -eq 0) 'it listens on this computer only'

    Write-Host '--- Update while it runs'
    $before = (Get-App).Id
    # As its menu does when it is turned off.
    Remove-ItemProperty $run $name
    Set-Content "$data\kept.txt" 'kept'
    # A key like the app's own, which it has no other way to get here.
    # Through cmd, since cmdkey wants the quotes around the name alone.
    cmd /c "cmdkey /generic:`"$name`" /user:connector /pass:not-a-key" | Out-Null
    Assert (Test-Key) 'there is a key'
    Invoke-Program $Setup ($silent + "/LOG=$env:TEMP\update.log")
    Wait-Until { (Get-AppCount) -eq 1 -and (Get-App).Id -ne $before } 'the new one runs'
    Assert (-not (Test-Startup)) 'an update leaves "Start when I sign in" off'

    Write-Host '--- Uninstall while it runs, keeping the settings'
    Uninstall @()
    Assert (Test-Path "$data\kept.txt") 'the settings are kept'
    Assert (Test-Key) 'the key is kept'

    Write-Host '--- Uninstall with everything'
    Invoke-Program $Setup ($silent + "/LOG=$env:TEMP\again.log")
    Assert (Test-Startup) 'a new install starts it at sign-in again'
    Start-Process $exe '--background'
    Wait-Until { (Get-AppCount) -eq 1 } 'it runs'
    Uninstall @('/FORGET')
    Assert (-not (Test-Path $data)) 'the settings are gone'
    Assert (-not (Test-Key)) 'the key is gone'
} catch {
    Write-Host "::error::$_"
    foreach ($log in "$env:TEMP\install.log", "$env:TEMP\update.log", "$env:TEMP\again.log", "$data\connector.log") {
        if (Test-Path $log) { Write-Host "--- $log"; Get-Content $log -Tail 60 }
    }
    exit 1
}
