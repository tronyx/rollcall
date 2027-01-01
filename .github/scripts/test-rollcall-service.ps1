# Installs, uses, updates and removes Rollcall's Windows service with
# "rollcall service", as the installer does. For tests.yml's Windows machine,
# as an administrator: it makes a user and deletes an installed Rollcall's data.
#
#   test-rollcall-service.ps1 <rollcall.exe> <the built web interface>
param([Parameter(Mandatory)][string]$Program, [Parameter(Mandatory)][string]$Web)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$app = "$env:ProgramFiles\Rollcall"
$exe = "$app\rollcall.exe"
$data = "$env:ProgramData\Rollcall"
$settings = "$data\rollcall.env"
$code = "$data\setup-code.txt"
$shared = "$env:PUBLIC\rollcall-test"
$webRule = 'Rollcall (phones and other devices)'
$printerRule = 'Rollcall (finding printers)'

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
# Runs "rollcall service ..." and gives what it said and how it ended.
function Invoke-Service([string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    $said = (& $exe service @Arguments 2>&1 | Out-String).Trim()
    Write-Host "rollcall service $Arguments -> $LASTEXITCODE $said"
    [pscustomobject]@{ Code = $LASTEXITCODE; Said = $said }
}
function Assert-Service([string[]]$Arguments) {
    Assert ((Invoke-Service $Arguments).Code -eq 0) "rollcall service $Arguments works"
}
function Get-State { Get-Service Rollcall -ErrorAction SilentlyContinue | ForEach-Object Status }
function Get-Where { Get-Content "$data\public\status.json" -Raw | ConvertFrom-Json }
function Get-Url { "http://127.0.0.1:$((Get-Where).port)" }
function Test-Health {
    try { (Invoke-WebRequest "$(Get-Url)/api/health" -TimeoutSec 3).StatusCode -eq 200 } catch { $false }
}
function Test-SignIn {
    $body = @{ username = 'tester'; password = $password } | ConvertTo-Json
    try { (Invoke-WebRequest "$(Get-Url)/api/auth/login" -Method Post -ContentType application/json -Body $body).StatusCode -eq 200 } catch { $false }
}
function Test-Rule([string]$Name) { [bool](Get-NetFirewallRule -DisplayName $Name -ErrorAction SilentlyContinue) }
function Get-Program { (Get-CimInstance Win32_Service -Filter "Name='Rollcall'").ProcessId }
# Runs PowerShell as an ordinary user and gives what it wrote.
function Invoke-Visitor([string]$Script) {
    Remove-Item "$shared\out.txt" -ErrorAction SilentlyContinue
    $all = "`$ErrorActionPreference = 'Stop'; try { $Script } catch { `$_.CategoryInfo.Category }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("& { $all } | Out-File $shared\out.txt -Encoding ascii"))
    $p = Start-Process "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" "-NoProfile -NonInteractive -EncodedCommand $encoded" `
        -Credential $visitor -WorkingDirectory C:\ -PassThru -WindowStyle Hidden
    $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { $p.Kill(); throw 'the ordinary user''s program didn''t end' }
    $said = (Get-Content "$shared\out.txt" -Raw)
    if ($null -eq $said) { '' } else { $said.Trim() }
}
function New-Listener([int]$Port) {
    $l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, $Port)
    $l.ExclusiveAddressUse = $true
    $l.Start()
    $l
}

$held = @()
try {
    Assert (-not (Test-Path $data)) 'nothing of it was here'
    New-Item $app -ItemType Directory -Force | Out-Null
    Copy-Item $Program $exe
    Copy-Item $Web "$app\static" -Recurse

    # Passwords for this machine alone, which is thrown away.
    $password = [guid]::NewGuid().ToString()
    $secret = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
    New-LocalUser visitor -Password $secret | Out-Null
    Add-LocalGroupMember -SID S-1-5-32-545 -Member visitor
    $visitor = [pscredential]::new("$env:COMPUTERNAME\visitor", $secret)
    New-Item $shared -ItemType Directory -Force | Out-Null
    icacls $shared /grant 'visitor:(OI)(CI)M' | Out-Null
    Assert ((Invoke-Visitor 'whoami') -match '\\visitor$') 'an ordinary user can run programs here'

    Write-Host '--- A folder another user made'
    Assert ((Invoke-Visitor "New-Item $data -ItemType Directory | Out-Null; Set-Content $settings 'BIND_ADDR=0.0.0.0:1'; 'made'") -eq 'made') 'an ordinary user can make the data folder first'
    $refused = Invoke-Service install
    Assert ($refused.Code -eq 1) 'the install refuses it'
    Assert ($refused.Said -match 'another user') 'and says why'
    Assert ($null -eq (Get-State)) 'and makes no service'
    $refused = Invoke-Service cli, backup
    Assert ($refused.Code -eq 1 -and $refused.Said -match 'another user') 'nor does a command use its settings'
    Remove-Item $data -Recurse -Force

    Write-Host '--- No free port'
    $held = 8080..8099 | ForEach-Object { New-Listener $_ }
    $refused = Invoke-Service install
    Assert ($refused.Code -eq 1 -and $refused.Said -match '8080 to 8099') 'it says that there is no port'
    Assert ($null -eq (Get-State)) 'the service is gone again'
    Assert (-not (Test-Path $data)) 'and so is the folder'
    $held | Select-Object -Skip 1 | ForEach-Object { $_.Stop() }

    Write-Host '--- Install, with 8080 held'
    Assert-Service install, --phone
    Assert ((Get-State) -eq 'Running') 'the service runs'
    Assert ((Get-Where).port -eq 8081) 'it took the next port'
    Assert (Get-Where).network 'other devices may open it'
    Assert (Test-Health) 'it answers'
    Assert ((Invoke-WebRequest "$(Get-Url)/").Content -match '<title>') 'and has its pages'
    $service = Get-CimInstance Win32_Service -Filter "Name='Rollcall'"
    Assert ($service.StartName -eq 'NT SERVICE\Rollcall') "it has an account of its own ($($service.StartName))"
    Assert ($service.StartMode -eq 'Auto') 'it starts with Windows'
    $rights = sc.exe qprivs Rollcall 4096 | Out-String
    Assert ($rights -match 'SeChangeNotifyPrivilege' -and $rights -notmatch 'SeImpersonate') 'it has only the one right'

    Write-Host '--- Who can read what'
    Assert ((Invoke-Visitor "Get-Content $settings") -eq 'PermissionDenied') 'an ordinary user can''t read the settings'
    Assert ((Invoke-Visitor "Get-ChildItem $data") -eq 'PermissionDenied') 'nor the folder'
    Assert ((Invoke-Visitor "Get-Content $data\rollcall.db") -eq 'PermissionDenied') 'nor the database'
    Assert ((Invoke-Visitor "Get-Content $code") -eq 'PermissionDenied') 'nor the setup code'
    Assert ((Invoke-Visitor "(Get-Content $data\public\status.json | ConvertFrom-Json).port") -eq '8081') 'but where it listens'
    Assert ((Invoke-Visitor "Set-Content $data\public\status.json x; 'written'") -ne 'written' -and (Get-Where).port -eq 8081) 'which it can''t change'
    Assert ((Invoke-Visitor "Set-Content $data\public\more.json x; 'written'") -ne 'written' -and -not (Test-Path "$data\public\more.json")) 'or add to'
    Assert ((Invoke-Visitor "Stop-Service Rollcall; 'stopped'") -ne 'stopped') 'nor can it stop the service'
    $own = (Get-Acl $settings).Access | Where-Object { $_.IdentityReference -eq 'NT SERVICE\Rollcall' }
    Assert ($own.FileSystemRights -eq 'ReadAndExecute, Synchronize') "the service only reads its settings ($($own.FileSystemRights))"

    Write-Host '--- The firewall'
    foreach ($name in $webRule, $printerRule) {
        $rule = Get-NetFirewallRule -DisplayName $name
        Assert ($rule.Profile -eq 'Private' -and $rule.Action -eq 'Allow' -and $rule.Direction -eq 'Inbound') "$name is for private networks"
        Assert (($rule | Get-NetFirewallApplicationFilter).Program -eq $exe) "$name is for Rollcall alone"
        Assert (($rule | Get-NetFirewallAddressFilter).RemoteAddress -eq 'LocalSubnet') "$name is for the same network"
    }
    $port = Get-NetFirewallRule -DisplayName $webRule | Get-NetFirewallPortFilter
    Assert ($port.Protocol -eq 'TCP' -and $port.LocalPort -eq '8081') 'the web page''s port is open'
    Assert ((Get-NetFirewallRule -DisplayName $printerRule | Get-NetFirewallPortFilter).Protocol -eq 'UDP') 'printers are heard'

    Write-Host '--- Its other commands'
    $said = Invoke-Service setup-code
    Assert ($said.Code -eq 0 -and $said.Said -match (Get-Content $code -Raw).Trim()) 'an administrator can see the setup code'
    Assert-Service stop
    Assert ((Get-State) -eq 'Stopped') 'it is stopped'
    Assert-Service start
    Wait-Until { Test-Health } 'and started'
    $before = Get-Program
    Assert-Service restart
    Wait-Until { (Get-Program) -notin 0, $before -and (Test-Health) } 'and restarted'

    Write-Host '--- The first account'
    $body = @{ username = 'tester'; password = $password; setup_code = (Get-Content $code -Raw).Trim() } | ConvertTo-Json
    $made = Invoke-WebRequest "$(Get-Url)/api/auth/register" -Method Post -ContentType application/json -Body $body -SessionVariable session
    Assert ($made.StatusCode -eq 201) 'its setup code makes an account'
    Assert (-not (Test-Path $code)) 'and is gone then'
    $phone = (Invoke-WebRequest "$(Get-Url)/api/phone" -WebSession $session).Content | ConvertFrom-Json
    Assert ($phone.network -and $phone.addresses.Count -ge 1 -and $phone.addresses[0] -match '^http://\d+\.\d+\.\d+\.\d+:8081/$') "it knows its address ($($phone.addresses))"
    Assert ((Invoke-WebRequest "$(Get-Url)/api/about" -WebSession $session).Content -match '"install":"windows"') 'and that it is installed on Windows'

    Write-Host '--- A crash'
    $before = Get-Program
    Stop-Process -Id $before -Force
    Wait-Until { (Get-Program) -notin 0, $before -and (Test-Health) } 'Windows starts it again'

    Write-Host '--- Stop with a page open'
    $live = Start-Process curl.exe "-sN -b rollcall_session=$(($session.Cookies.GetCookies((Get-Url)) | Where-Object Name -eq rollcall_session).Value) $(Get-Url)/api/events" -PassThru -WindowStyle Hidden
    Start-Sleep 2
    Assert (-not $live.HasExited) 'a page is open'
    $took = Measure-Command { Stop-Service Rollcall }
    Assert ($took.TotalSeconds -lt 15) "it stops in time ($([int]$took.TotalSeconds) seconds)"
    Assert ($live.WaitForExit(5000)) 'and the page''s connection ends'
    Start-Service Rollcall
    Wait-Until { Test-Health } 'it starts again'

    Write-Host '--- Phones off and on'
    Add-Content $settings 'LOG_KEEP=7'
    $lines = Get-Content $settings
    Assert-Service phone, off
    Assert (-not (Get-Where).network) 'this PC only'
    Assert (@(Get-NetTCPConnection -OwningProcess (Get-Program) -State Listen | Where-Object LocalAddress -ne '127.0.0.1').Count -eq 0) 'it listens nowhere else'
    Assert (-not (Test-Rule $webRule)) 'the port is closed'
    Assert (Test-Rule $printerRule) 'printers are still heard'
    Assert (@(Compare-Object $lines (Get-Content $settings)).Count -eq 2) 'only one line of the settings changed'
    Assert ((Invoke-Visitor "Get-Content $settings") -eq 'PermissionDenied') 'the settings are still private'
    Assert-Service install
    Assert (-not (Get-Where).network) 'an update keeps that'
    Assert-Service phone, on
    Assert ((Get-Where).network -and (Test-Rule $webRule)) 'and on again'
    Assert (@(Compare-Object $lines (Get-Content $settings)).Count -eq 0) 'the settings are as they were'

    Write-Host '--- Update'
    $before = Get-Program
    Assert-Service prepare-update
    Assert ((Get-State) -eq 'Stopped') 'it is stopped'
    Assert ($null -eq (Get-Process -Id $before -ErrorAction SilentlyContinue)) 'its program has ended'
    Move-Item $exe "$exe.old"
    Copy-Item $Program $exe
    Remove-Item "$exe.old"
    Assert (@(Get-ChildItem "$data\backups" -File).Count -eq 1) 'there is a backup'
    Assert-Service install
    Assert (Test-SignIn) 'the account is still there'

    Write-Host '--- An update whose backup fails'
    Rename-Item "$data\backups" kept
    Set-Content "$data\backups" 'not a folder'
    $failed = Invoke-Service prepare-update
    Assert ($failed.Code -eq 1 -and $failed.Said -match 'nothing was changed') 'it stops there and says so'
    Wait-Until { (Get-State) -eq 'Running' -and (Test-Health) } 'the version that is there runs again'
    Remove-Item "$data\backups"
    Rename-Item "$data\kept" backups

    Write-Host '--- A command'
    Copy-Item "$PSScriptRoot\..\..\packaging\windows\rollcall-cli.cmd" $app
    $said = & "$app\rollcall-cli.cmd" reset-password tester | Out-String
    Assert ($LASTEXITCODE -eq 0 -and $said -match 'New password for tester: (\S+)') 'rollcall-cli resets a password'
    $password = $Matches[1]
    Assert (Test-SignIn) 'which works'

    Write-Host '--- A backup folder that leads elsewhere'
    # As a service that was broken into could: the ordinary user stands in
    # for it, with its permissions for a moment.
    New-Item "$shared\target" -ItemType Directory | Out-Null
    Rename-Item "$data\backups" kept
    icacls $data /grant 'visitor:(CI)M' | Out-Null
    Assert ((Invoke-Visitor "cmd /c mklink /J $data\backups $shared\target | Out-Null; (Get-Item $data\backups).LinkType") -eq 'Junction') 'there is a link'
    icacls $data /remove visitor | Out-Null
    $said = & "$app\rollcall-cli.cmd" backup 2>&1 | Out-String
    Assert ($LASTEXITCODE -ne 0) "a command doesn't follow it ($said)"
    Assert (@(Get-ChildItem "$shared\target").Count -eq 0) 'and writes nothing there'
    cmd /c rmdir "$data\backups"
    Rename-Item "$data\kept" backups
    $env:BACKUP_DIR_FILE = "$shared\out.txt"
    & "$app\rollcall-cli.cmd" backup | Out-Null
    Assert ($LASTEXITCODE -eq 0) 'it works again, whatever the environment says'
    Remove-Item Env:BACKUP_DIR_FILE

    Write-Host '--- Another program on its port'
    Stop-Service Rollcall
    $other = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, (Get-Where).port)
    $other.ExclusiveAddressUse = $false
    $other.Start()
    sc.exe start Rollcall | Out-Null
    Start-Sleep 5
    Assert ((Get-State) -ne 'Running') 'it doesn''t run beside it'
    $other.Stop()
    Wait-Until { (Get-State) -eq 'Running' -and (Test-Health) } 'it runs once the port is free'

    Write-Host '--- Remove, keeping the data'
    Assert-Service remove
    Assert ($null -eq (Get-State)) 'the service is gone'
    Assert (-not (Test-Rule $webRule) -and -not (Test-Rule $printerRule)) 'and the firewall''s rules'
    Assert (Test-Path "$data\rollcall.db") 'the data is not'
    Assert-Service remove
    Assert-Service install
    Assert (Test-SignIn) 'a new install finds the account'

    Write-Host '--- Remove everything'
    Assert-Service remove, --forget
    Assert (-not (Test-Path $data)) 'the data is gone'
    Assert-Service remove, --forget
}
catch {
    Get-ChildItem "$data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "--- $_"; Get-Content $_.FullName -Tail 40 }
    Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Service Control Manager' } -MaxEvents 10 -ErrorAction SilentlyContinue | Format-List TimeCreated, Message | Out-Host
    throw
}
finally {
    $held | ForEach-Object { $_.Stop() }
    if (Test-Path $exe) { & $exe service remove --forget }
    Remove-LocalUser visitor -ErrorAction SilentlyContinue
    Remove-Item $app, $shared -Recurse -Force -ErrorAction SilentlyContinue
}
