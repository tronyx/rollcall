# Installs, uses, updates and uninstalls Rollcall for Windows with its
# installer. For tests.yml's Windows machine, as an administrator: it deletes
# an installed Rollcall's data. What the service, its folder and the firewall
# are like is test-rollcall-service.ps1's.
#
#   test-rollcall-installer.ps1 <the installer> [<a folder for pictures of its pages>]
param([Parameter(Mandatory)][string]$Setup, [string]$Pictures)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$app = "$env:ProgramFiles\Rollcall"
$exe = "$app\rollcall.exe"
$icon = "$app\Rollcall Icon.exe"
$data = "$env:ProgramData\Rollcall"
$code = "$data\setup-code.txt"
$run = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run'
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Rollcall.lnk"
$uninstall = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rollcall_is1'
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
$logs = "$env:TEMP\rollcall-setup"

function Assert($Is, [string]$What) {
    if (-not $Is) { throw "Not so: $What" }
    Write-Host "ok: $What"
}
function Wait-Until([scriptblock]$Is, [string]$What) {
    for ($i = 0; $i -lt 120; $i++) {
        if (& $Is) { Write-Host "ok: $What"; return }
        Start-Sleep -Milliseconds 500
    }
    throw "Not within a minute: $What"
}
# Runs a program and gives its exit code. With a limit, since a message box on
# a machine without anyone waits for good.
function Invoke-Program([string]$Path, [string[]]$Arguments) {
    $process = Start-Process $Path $Arguments -PassThru
    $null = $process.Handle # Without it, there is no exit code.
    if (-not $process.WaitForExit(300000)) {
        $process.Kill()
        throw "$Path $Arguments didn't end"
    }
    Write-Host "$(Split-Path $Path -Leaf) $Arguments -> $($process.ExitCode)"
    $process.ExitCode
}
function Install([string]$Log, [string[]]$More = @()) { Invoke-Program $Setup ($silent + "/LOG=$logs\$Log.log" + $More) }
function Uninstall([string[]]$More = @()) {
    Assert ((Invoke-Program "$app\unins000.exe" ($silent + $More)) -eq 0) 'the uninstaller works'
    # It finishes from a copy of itself.
    Wait-Until { -not (Test-Path $app) } 'its folder is gone'
    Assert ($null -eq (Get-State)) 'the service is gone'
    Assert (@(Get-Icon).Count -eq 0) 'the icon is closed'
    Assert ($null -eq (Get-Item $run).GetValue('Rollcall')) "the icon doesn't start at sign-in any more"
    Assert (-not (Test-Path $shortcut)) 'the Start menu entry is gone'
    Assert (-not (Get-NetFirewallRule -DisplayName 'Rollcall (*' -ErrorAction SilentlyContinue)) 'the firewall''s rules are gone'
}
function Get-State { Get-Service Rollcall -ErrorAction SilentlyContinue | ForEach-Object Status }
function Get-Icon { Get-Process 'Rollcall Icon' -ErrorAction SilentlyContinue }
function Get-Where { Get-Content "$data\public\status.json" -Raw | ConvertFrom-Json }
function Get-Url { "http://127.0.0.1:$((Get-Where).port)" }
function Test-Health {
    try { (Invoke-WebRequest "$(Get-Url)/api/health" -TimeoutSec 3).StatusCode -eq 200 } catch { $false }
}
function Test-Place {
    Invoke-RestMethod "$(Get-Url)/api/auth/login" -Method Post -ContentType application/json -SessionVariable session `
        -Body (@{ username = 'tester'; password = $password } | ConvertTo-Json) | Out-Null
    (Invoke-WebRequest "$(Get-Url)/api/locations" -WebSession $session).Content -match 'Dry box 7'
}

# The installer's window, as someone sees and clicks it.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
$ui = [Windows.Automation.AutomationElement]
# PowerShell 7 finds the buttons but can't press them.
Add-Type -Namespace Windows -Name Messages -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern bool PostMessageW(IntPtr window, uint message, IntPtr a, IntPtr b);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr length, System.Text.StringBuilder text);
'@
function Get-Wizard {
    $ui::RootElement.FindFirst('Children', [Windows.Automation.PropertyCondition]::new($ui::ClassNameProperty, 'TWizardForm'))
}
function Get-Shown($Wizard) {
    $Wizard.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) | Where-Object { -not $_.Current.IsOffscreen }
}
# The icon's message box.
function Get-Message {
    $named = [Windows.Automation.PropertyCondition]::new($ui::NameProperty, 'Rollcall')
    $ui::RootElement.FindAll('Children', $named) | Where-Object { $_.Current.ClassName -eq '#32770' }
}
function Get-Button([string]$Name) {
    $wizard = Get-Wizard
    if ($wizard) {
        Get-Shown $wizard | Where-Object { $_.Current.Name.Replace('&', '') -eq $Name -and $_.Current.IsEnabled } | Select-Object -First 1
    }
}
function Save-Picture([string]$Name) {
    if (-not $Pictures) { return }
    New-Item $Pictures -ItemType Directory -Force | Out-Null
    Start-Sleep -Milliseconds 700
    $size = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [Drawing.Bitmap]::new($size.Width, $size.Height)
    [Drawing.Graphics]::FromImage($bitmap).CopyFromScreen(0, 0, 0, 0, $bitmap.Size)
    $bitmap.Save("$Pictures\$Name.png")
}
function Push-Button([string]$Name) {
    # BM_CLICK
    [Windows.Messages]::PostMessageW((Get-Button $Name).Current.NativeWindowHandle, 0xF5, 0, 0) | Out-Null
}
function Get-Text($Element) {
    $text = [Text.StringBuilder]::new(200)
    # WM_GETTEXT
    [Windows.Messages]::SendMessageW($Element.Current.NativeWindowHandle, 0xD, 200, $text) | Out-Null
    $text.ToString()
}

$held = $null
try {
    New-Item $logs -ItemType Directory -Force | Out-Null
    Assert (-not (Test-Path $data) -and -not (Test-Path $app)) 'nothing of it was here'

    Write-Host '--- In another folder'
    Assert ((Install elsewhere "/DIR=$logs\elsewhere") -ne 0) 'it refuses a folder others could change'
    Assert (-not (Test-Path "$logs\elsewhere\rollcall.exe")) 'and puts nothing there'

    Write-Host '--- Install, as someone would'
    $held = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 8080)
    $held.ExclusiveAddressUse = $true
    $held.Start()
    $wizard = Start-Process $Setup "/LOG=$logs\first.log" -PassThru
    $null = $wizard.Handle
    Wait-Until { Get-Button Next } 'the installer opens'
    Save-Picture 1-choices
    Assert (Get-Shown (Get-Wizard) | Where-Object { $_.Current.Name -match 'PC is on and awake' }) 'it says that the PC has to be awake'
    Push-Button Next
    Wait-Until { Get-Button Install } 'it is ready'
    Push-Button Install
    Wait-Until { Get-Button Finish } 'it installs'
    Save-Picture 2-finished
    $given = (Get-Content $code -Raw).Trim()
    $box = Get-Shown (Get-Wizard) | Where-Object { $_.Current.ClassName -eq 'TNewEdit' }
    Assert ($box -and (Get-Text $box) -eq $given) 'its last page has the setup code'
    Set-Clipboard 'something else'
    Push-Button Copy
    for ($i = 0; $i -lt 20 -and (Get-Clipboard -Raw) -ne $given; $i++) { Start-Sleep -Milliseconds 500 }
    # Asserted at the end: the rest doesn't need it.
    $copied = (Get-Clipboard -Raw) -eq $given
    Write-Host "the clipboard after Copy: $(if ($copied) { 'the code' } else { "'$(Get-Clipboard -Raw)'" })"
    Get-Content "$logs\first.log" | Select-String 'Copy: ' | Out-Host
    Assert (-not (Select-String -SimpleMatch $given "$logs\first.log" -Quiet)) 'and which is not in its log'
    Push-Button Finish
    Assert ($wizard.WaitForExit(60000) -and $wizard.ExitCode -eq 0) 'it ends well'
    Assert ((Get-State) -eq 'Running' -and (Test-Health)) 'the service runs'
    Assert ((Get-Where).port -eq 8081 -and (Get-Where).network) 'on the next port, for phones too'
    Wait-Until { @(Get-Icon).Count -eq 1 } 'the icon is there'
    Assert ((Get-Item $run).GetValue('Rollcall') -ceq "`"$icon`" --background") 'it starts at sign-in, for everyone'
    Assert (Test-Path $shortcut) 'there is a Start menu entry'
    Wait-Until { (Get-Process msedge, chrome, firefox -ErrorAction SilentlyContinue) -or (Get-Message) } 'it opens something'
    Start-Sleep 3
    Save-Picture 3-opened
    Assert (-not (Get-Message)) 'which is a browser and not a message'
    Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force

    Write-Host '--- An account and something of its own'
    $password = [guid]::NewGuid().ToString()
    Invoke-RestMethod "$(Get-Url)/api/auth/register" -Method Post -ContentType application/json -SessionVariable session `
        -Body (@{ username = 'tester'; password = $password; setup_code = $given } | ConvertTo-Json) | Out-Null
    Invoke-RestMethod "$(Get-Url)/api/locations" -Method Post -ContentType application/json -WebSession $session `
        -Headers @{ Origin = (Get-Url) } -Body (@{ name = 'Dry box 7' } | ConvertTo-Json) | Out-Null
    Assert (Test-Place) 'they are there'

    Write-Host '--- Update while it runs'
    $before = (Get-CimInstance Win32_Service -Filter "Name='Rollcall'").ProcessId
    $iconBefore = (Get-Icon).Id
    Set-Content "$app\static\old-page.js" 'from the last version'
    Assert ((Install update) -eq 0) 'the update works'
    Assert (Test-Health) 'Rollcall answers'
    Assert ((Get-CimInstance Win32_Service -Filter "Name='Rollcall'").ProcessId -ne $before) 'it is the new one'
    Assert (Test-Place) 'everything is still there'
    Assert (@(Get-ChildItem "$data\backups" -File).Count -eq 1) 'there is a backup from before'
    Assert (-not (Test-Path "$app\static\old-page.js")) 'the old pages are gone'
    Assert ((Get-Where).port -eq 8081 -and (Get-Where).network) 'it is where it was'
    Wait-Until { @(Get-Icon).Count -eq 1 -and (Get-Icon).Id -ne $iconBefore } 'the icon is back'

    Write-Host '--- An update whose backup fails'
    Rename-Item "$data\backups" kept
    Set-Content "$data\backups" 'not a folder'
    Assert ((Install no-backup) -ne 0) 'the update says that it failed'
    Wait-Until { (Get-State) -eq 'Running' -and (Test-Health) } 'the version that is there runs'
    Remove-Item "$data\backups"
    Rename-Item "$data\kept" backups

    Write-Host '--- An older installer'
    $version = (Get-ItemProperty $uninstall).DisplayVersion
    Set-ItemProperty $uninstall DisplayVersion 999.0.0
    Assert ((Install older) -ne 0) 'it refuses to replace a newer Rollcall'
    Assert (Test-Health) 'which still runs'
    Set-ItemProperty $uninstall DisplayVersion $version

    Write-Host '--- Uninstall, keeping the data, and install again'
    Uninstall @()
    Assert (Test-Path "$data\rollcall.db") 'the data is kept'
    Assert ((Install again) -eq 0) 'it installs again'
    Assert (Test-Place) 'and finds everything'
    Assert (@(Get-Icon).Count -eq 0) 'a silent install shows no icon where there was none'

    Write-Host '--- Uninstall with everything'
    Uninstall @('/FORGET')
    Assert (-not (Test-Path $data)) 'the data is gone'

    Write-Host '--- For this PC only'
    Assert ((Install 'this-pc' '/TASKS=!phone') -eq 0) 'it installs'
    Assert (-not (Get-Where).network) 'only this PC can open it'
    Uninstall @('/FORGET')

    Write-Host '--- A folder it can''t trust'
    New-Item $data -ItemType Directory | Out-Null # Users can write in it.
    Assert ((Install refused) -ne 0) 'the install says that it failed'
    Assert (Select-String -SimpleMatch 'rollcall service install' "$logs\refused.log" -Quiet) 'and its log says why'
    Assert ($null -eq (Get-State)) 'there is no service'
    Remove-Item $data -Recurse -Force
    Uninstall @()

    Assert $copied 'the button on the last page copied the setup code'
} catch {
    Write-Host "::error::$_"
    try { Save-Picture failed } catch { Write-Host "no picture: $_" }
    foreach ($log in Get-ChildItem "$logs\*.log", "$data\logs\*" -ErrorAction SilentlyContinue) {
        Write-Host "--- $log"; Get-Content $log -Tail 60
    }
    exit 1
} finally {
    if ($held) { $held.Stop() }
}
