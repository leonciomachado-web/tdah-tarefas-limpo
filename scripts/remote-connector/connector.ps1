# Remote connector for the Tarefas app: lets Claude (web, desktop, phone) read your tasks.
# Read README.md in this folder first. Works on Windows PowerShell 5.1 and PowerShell 7.
#
#   setup       guided first-time setup (safe to run again)
#   secret      replace only the Google client secret
#   start/stop  turn the server and the tunnel on or off
#   status      five checks: is it up, does it ask for login, is everything else closed
#   emergency   stop everything AND revoke every login that Claude holds
#   uninstall   stop, remove the scheduled tasks, tell you what to delete by hand
#   run-server, run-tunnel   used by the scheduled tasks; you never call these
param(
  [Parameter(Mandatory)]
  [ValidateSet('setup', 'secret', 'start', 'stop', 'status', 'emergency', 'uninstall', 'run-server', 'run-tunnel')]
  [string]$Action,
  # Secrets live here, outside the repository.
  [string]$DataDir = (Join-Path $env:LOCALAPPDATA 'tarefas-connector')
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$configFile = Join-Path $DataDir 'config.json'
$envFile = Join-Path $DataDir '.env'
$tunnelYml = Join-Path $DataDir 'tunnel.yml'
$tunnelCred = Join-Path $DataDir 'tunnel-credentials.json'
$claudeFile = Join-Path $DataDir 'cliente-claude.txt'
$tasks = [ordered]@{ 'Tarefas-Connector-Server' = 'run-server'; 'Tarefas-Connector-Tunnel' = 'run-tunnel' }

function Get-ConnectorConfig {
  if (-not (Test-Path $configFile)) { throw "Not configured yet. Run: connector.ps1 setup" }
  return Get-Content $configFile -Raw | ConvertFrom-Json
}

function Find-Cloudflared {
  $c = Get-Command cloudflared -ErrorAction SilentlyContinue
  if ($c) { return $c.Source }
  foreach ($p in "$env:LOCALAPPDATA\Microsoft\WinGet\Links\cloudflared.exe",
                 "$env:ProgramFiles\cloudflared\cloudflared.exe",
                 "${env:ProgramFiles(x86)}\cloudflared\cloudflared.exe") {
    if (Test-Path $p) { return $p }
  }
  throw 'cloudflared was not found. Install it (winget install --id Cloudflare.cloudflared) and open a new window.'
}

function Invoke-Cloudflared([string]$Exe, [string[]]$Arguments) {
  & $Exe @Arguments
  if ($LASTEXITCODE -ne 0) { throw "cloudflared failed: $($Arguments -join ' ')" }
}

# Asks until the answer passes the test. $Default is used when you just press Enter.
function Read-Answer([string]$Question, [scriptblock]$Test, [string]$Hint, [string]$Default = '') {
  while ($true) {
    $q = if ($Default) { "$Question [$Default]" } else { $Question }
    $a = (Read-Host $q).Trim().Trim('"')
    if (-not $a) { $a = $Default }
    if (& $Test $a) { return $a }
    Write-Host "  $Hint" -ForegroundColor Yellow
  }
}

# Asks Google whether the ID + secret pair is valid, using a made-up login code.
# Right secret: Google complains about the code (invalid_grant). Wrong secret: invalid_client.
function Test-GoogleSecret([string]$ClientId, [string]$Secret, [string]$HostName) {
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $body = @{
    grant_type = 'authorization_code'; code = 'not-a-real-code'
    client_id = $ClientId; client_secret = $Secret
    redirect_uri = "https://$HostName/oauth/google/callback"
  }
  try {
    Invoke-RestMethod -Uri 'https://oauth2.googleapis.com/token' -Method Post -Body $body -TimeoutSec 15 | Out-Null
    return 'unknown'
  } catch {
    $text = "$($_.ErrorDetails.Message)"
    if (-not $text -and $_.Exception.Response) {
      try { $text = (New-Object IO.StreamReader $_.Exception.Response.GetResponseStream()).ReadToEnd() } catch { }
    }
    if ($text -match 'invalid_client') { return 'wrong' }
    if ($text -match 'invalid_grant') { return 'right' }
    return 'unknown'
  }
}

function Read-GoogleSecret([string]$ClientId, [string]$HostName) {
  while ($true) {
    $secure = Read-Host 'Google client SECRET (nothing shows while you paste)' -AsSecureString
    $s = (New-Object Management.Automation.PSCredential 'x', $secure).GetNetworkCredential().Password.Trim()
    if ($s -like '*googleusercontent.com*') { Write-Host '  That is the client ID, not the secret.' -ForegroundColor Yellow; continue }
    if ($s.Length -lt 10 -or $s -match '[\s*]') { Write-Host '  Empty, cut or masked. Copy the whole secret.' -ForegroundColor Yellow; continue }
    Write-Host "  Got $($s.Length) characters. Asking Google..."
    $r = Test-GoogleSecret $ClientId $s $HostName
    if ($r -eq 'wrong') {
      Write-Host '  Google REFUSED it. Google shows a secret only once: use "Add secret" and copy the new one.' -ForegroundColor Yellow
      continue
    }
    if ($r -eq 'right') { Write-Host '  Google accepted it.' -ForegroundColor Green }
    else { Write-Host '  Could not check it with Google. Saving it anyway.' -ForegroundColor Yellow }
    return $s
  }
}

# The names compiled into the connector. Empty when the source is not next to this script.
function Get-WorkspaceNames {
  $source = Join-Path $repo 'rust\tarefas-mcp-remoto\src\config.rs'
  if (-not (Test-Path $source)) { return @() }
  if ((Get-Content $source -Raw) -notmatch 'const WORKSPACES[^=]*=\s*\[([^\]]*)\]') { return @() }
  return @([regex]::Matches($Matches[1], '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
}

function Save-GoogleCredentials([string]$ClientId, [string]$Secret) {
  [IO.File]::WriteAllText($envFile, "GOOGLE_CLIENT_ID=$ClientId`nGOOGLE_CLIENT_SECRET=$Secret`n")
}

function Write-TunnelConfig([string]$HostName, [int]$Port) {
  $uuid = (Get-Content $tunnelCred -Raw | ConvertFrom-Json).TunnelID
  if (-not $uuid) { throw "No tunnel id in $tunnelCred" }
  $text = (Get-Content (Join-Path $PSScriptRoot 'tunnel.template.yml') -Raw).
    Replace('__UUID__', $uuid).Replace('__CREDENTIALS__', $tunnelCred.Replace("'", "''")).
    Replace('__HOSTNAME__', $HostName).Replace('__PORT__', "$Port")
  [IO.File]::WriteAllText($tunnelYml, $text)
  return $uuid
}

function Register-ConnectorTasks {
  foreach ($name in $tasks.Keys) {
    $arguments = '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "{0}" {1} -DataDir "{2}"' -f $PSCommandPath, $tasks[$name], $DataDir
    $a = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $arguments
    # Every 5 minutes: does nothing while it is already running, relaunches it if it died.
    $t = New-ScheduledTaskTrigger -Once -At (Get-Date).Date -RepetitionInterval (New-TimeSpan -Minutes 5)
    $s = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -StartWhenAvailable `
      -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
    Register-ScheduledTask -TaskName $name -Action $a -Trigger $t -Settings $s -Force `
      -Description 'Tarefas remote connector (read-only). See scripts/remote-connector/README.md' | Out-Null
  }
}

function Get-ConnectorProcesses {
  $exe = if (Test-Path $configFile) { (Get-ConnectorConfig).exe } else { '' }
  Get-CimInstance Win32_Process -Filter "Name='tarefas-mcp-remoto.exe' OR Name='cloudflared.exe'" |
    Where-Object { ($exe -and $_.ExecutablePath -eq $exe) -or "$($_.CommandLine)".Contains($tunnelYml) }
}

function Stop-Connector {
  foreach ($name in $tasks.Keys) {
    if (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) { Disable-ScheduledTask -TaskName $name | Out-Null }
  }
  foreach ($p in @(Get-ConnectorProcesses)) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 1
  if (@(Get-ConnectorProcesses).Count) { throw 'Something is still running. Close it in Task Manager.' }
  Write-Host 'Server and tunnel stopped. They stay off until you run "start".'
}

function Start-Connector {
  foreach ($name in $tasks.Keys) { Enable-ScheduledTask -TaskName $name | Out-Null; Start-ScheduledTask -TaskName $name }
}

function Show-Status {
  $c = Get-ConnectorConfig
  $checks = @(
    @('local server asks for login', "http://127.0.0.1:$($c.port)/mcp", '401'),
    @('public address asks for login', "https://$($c.hostname)/mcp", '401'),
    @('login metadata is published', "https://$($c.hostname)/.well-known/oauth-protected-resource/mcp", '200'),
    @('home page is closed', "https://$($c.hostname)/", '404'),
    @('the app API is closed', "https://$($c.hostname)/api/tasks", '404'))
  $ok = $true
  foreach ($k in $checks) {
    # DNS over HTTPS: right after setup, your own DNS may still remember that the name did not exist.
    $code = & curl.exe -s -o NUL -m 10 --doh-url https://cloudflare-dns.com/dns-query -w '%{http_code}' $k[1]
    $good = "$code" -eq $k[2]
    if (-not $good) { $ok = $false }
    Write-Host ("{0}  {1}: {2} (expected {3})" -f $(if ($good) { 'OK  ' } else { 'FAIL' }), $k[0], $code, $k[2])
  }
  return $ok
}

# Runs until the program ends. The logs are rewritten on every start, so they never grow without limit.
function Invoke-Logged([string]$Exe, [string]$Arguments, [string]$LogName) {
  $p = @{
    FilePath = $Exe; NoNewWindow = $true; PassThru = $true; Wait = $true
    RedirectStandardOutput = Join-Path $DataDir "$LogName.log"
    RedirectStandardError = Join-Path $DataDir "$LogName-errors.log"
  }
  if ($Arguments) { $p.ArgumentList = $Arguments }
  exit (Start-Process @p).ExitCode
}

switch ($Action) {
  'run-server' {
    $c = Get-ConnectorConfig
    $env:TAREFAS_REMOTO_PORT = "$($c.port)"
    $env:TAREFAS_REMOTO_DB = $c.database
    $env:TAREFAS_REMOTO_DADOS = $DataDir
    $env:TAREFAS_REMOTO_URL_PUBLICA = "https://$($c.hostname)"
    $env:TAREFAS_REMOTO_EMAIL_PERMITIDO = $c.allowedEmail
    $env:TAREFAS_REMOTO_WORKSPACES = $c.workspaces
    Invoke-Logged $c.exe '' 'server'
  }
  'run-tunnel' {
    $c = Get-ConnectorConfig
    Invoke-Logged $c.cloudflared "--config `"$tunnelYml`" --no-autoupdate --loglevel warn tunnel run" 'tunnel'
  }
  'status' { if (-not (Show-Status)) { exit 1 } }
  'start' { Start-Connector; Write-Host 'Started. Give it ten seconds, then run "status".' }
  'stop' { Stop-Connector }
  'emergency' {
    $c = Get-ConnectorConfig
    $env:TAREFAS_REMOTO_DADOS = $DataDir
    try { Stop-Connector } finally { & $c.exe revogar-tudo }
    if ($LASTEXITCODE -ne 0) { throw 'Revoking the logins FAILED. Delete oauth.db in the data folder by hand.' }
    Write-Host 'All logins revoked. To use it again: run "start", then click Connect in Claude.'
  }
  'secret' {
    $c = Get-ConnectorConfig
    Save-GoogleCredentials $c.googleClientId (Read-GoogleSecret $c.googleClientId $c.hostname)
    Stop-Connector
    Start-Connector
    Start-Sleep -Seconds 10
    Show-Status | Out-Null
  }
  'uninstall' {
    Stop-Connector
    foreach ($name in $tasks.Keys) { Unregister-ScheduledTask -TaskName $name -Confirm:$false -ErrorAction SilentlyContinue }
    Write-Host "Scheduled tasks removed. Still yours to delete by hand:"
    Write-Host "  1. the connector, in Claude"
    Write-Host "  2. the tunnel and its DNS record, in the Cloudflare dashboard"
    Write-Host "  3. the OAuth client, in the Google Cloud console"
    Write-Host "  4. the folder $DataDir (it holds secrets)"
  }
  'setup' {
    New-Item -ItemType Directory -Force $DataDir | Out-Null
    $old = if (Test-Path $configFile) { Get-ConnectorConfig } else { $null }

    Write-Host "`nSTEP 1 of 5: this computer" -ForegroundColor Cyan
    $cloudflared = Find-Cloudflared
    $exe = Read-Answer 'Connector program' { param($a) $a -and (Test-Path $a -PathType Leaf) } 'File not found. Build it first (see README.md).' `
      $(if ($old) { $old.exe } else { Join-Path $repo 'rust\tarefas-mcp-remoto\target\release\tarefas-mcp-remoto.exe' })
    $database = Read-Answer 'Tasks database' { param($a) $a -and (Test-Path $a -PathType Leaf) } 'File not found. Run the app once first.' `
      $(if ($old) { $old.database } else { Join-Path $repo 'tarefas.db' })
    $hostName = Read-Answer 'Public address, on a domain you have in Cloudflare (example: tasks.example.com)' `
      { param($a) $a -match '^[a-z0-9-]+(\.[a-z0-9-]+){2,}$' } 'Only the name, lower case: no https://, no path.' $(if ($old) { $old.hostname } else { '' })
    $names = @(Get-WorkspaceNames)
    if ($names.Count) { Write-Host "Your workspaces: $($names -join ', ')" }
    $workspaces = (Read-Answer 'Workspaces that Claude may read, separated by commas, or the word all' {
        param($a)
        $asked = @("$a".Replace(' ', '').Split(',') | Where-Object { $_ })
        $asked.Count -and ("$a" -eq 'all' -or -not $names.Count -or -not @($asked | Where-Object { $names -cnotcontains $_ }).Count)
      } 'Use names from the list above, spelled the same way, or the word all.' `
      $(if ($old -and $old.workspaces) { $old.workspaces } else { 'all' })).Replace(' ', '')
    if ($workspaces -eq 'all') { $workspaces = '' }

    Write-Host "`nSTEP 2 of 5: Google (who may log in)" -ForegroundColor Cyan
    Write-Host "In the Google OAuth client, the authorized redirect URI must be exactly:"
    Write-Host "  https://$hostName/oauth/google/callback" -ForegroundColor Green
    $email = Read-Answer 'The ONE Google account that may log in (e-mail)' { param($a) $a -match '^[^\s@]+@[^\s@]+\.[^\s@]+$' } `
      'That is not an e-mail address.' $(if ($old) { $old.allowedEmail } else { '' })
    $clientId = Read-Answer 'Google client ID' { param($a) $a -like '*.apps.googleusercontent.com' } `
      'It ends in .apps.googleusercontent.com' $(if ($old) { $old.googleClientId } else { '' })
    $newClient = -not $old -or $old.googleClientId -ne $clientId
    if ($newClient -or -not (Test-Path $envFile) -or (Read-Host 'A secret is already saved. Replace it? (y/N)') -eq 'y') {
      Save-GoogleCredentials $clientId (Read-GoogleSecret $clientId $hostName)
    }
    # Before saving: Stop-Connector finds the old program through the old configuration.
    if ($old) { Stop-Connector }
    [ordered]@{
      hostname = $hostName; port = 3020; exe = $exe; database = $database; cloudflared = $cloudflared
      allowedEmail = $email; googleClientId = $clientId; workspaces = $workspaces
    } | ConvertTo-Json | Set-Content $configFile -Encoding UTF8

    Write-Host "`nSTEP 3 of 5: Cloudflare (the public address)" -ForegroundColor Cyan
    $cert = "$HOME\.cloudflared\cert.pem"
    if ((Test-Path $cert) -and -not (Test-Path $tunnelCred)) {
      Write-Host 'This computer is already authorized for one Cloudflare domain.'
      if ((Read-Host "Is it the domain of $hostName? (Y/n)") -eq 'n') {
        Move-Item $cert "$cert.old-$(Get-Date -Format 'yyyyMMdd-HHmmss')"
      }
    }
    if (-not (Test-Path $cert)) {
      Write-Host 'The browser will open. Log in, click your domain, then Authorize.'
      Write-Host 'Use the tab that opens NOW: an older tab belongs to an older attempt.'
      Invoke-Cloudflared $cloudflared @('tunnel', 'login')
    }
    if (-not (Test-Path $tunnelCred)) {
      $tunnel = "tarefas-$($hostName.Split('.')[0])"
      try { Invoke-Cloudflared $cloudflared @('tunnel', 'create', '--credentials-file', $tunnelCred, $tunnel) }
      catch { throw "Could not create the tunnel. If it says the name already exists, run: cloudflared tunnel delete $tunnel  and then run setup again." }
    }
    $uuid = Write-TunnelConfig $hostName 3020
    Invoke-Cloudflared $cloudflared @('--config', $tunnelYml, 'tunnel', 'ingress', 'validate')
    Invoke-Cloudflared $cloudflared @('tunnel', 'route', 'dns', $uuid, $hostName)

    Write-Host "`nSTEP 4 of 5: turning it on" -ForegroundColor Cyan
    $oauth = Join-Path $DataDir 'oauth.db'
    if ((Test-Path $oauth) -and -not (Test-Path $claudeFile)) {
      Write-Host 'Claude already has an ID and secret. You need new ones only if you removed the connector from Claude.'
      if ((Read-Host 'Create new ones? This disconnects Claude. (y/N)') -eq 'y') { Remove-Item $oauth, "$oauth-wal", "$oauth-shm" -ErrorAction SilentlyContinue }
    }
    if (-not (Test-Path $oauth)) {
      $env:TAREFAS_REMOTO_DADOS = $DataDir
      & $exe gerar-cliente | Out-Null
      if ($LASTEXITCODE -ne 0) { throw 'Could not create the ID and secret for Claude.' }
    }
    Register-ConnectorTasks
    Start-Connector
    $up = $false
    foreach ($i in 1..6) { Start-Sleep -Seconds 10; Write-Host "Check ${i}:"; if (Show-Status) { $up = $true; break } }
    if (-not $up) { throw "Not working yet. Look at the four .log files in $DataDir. Do not add it to Claude." }

    Write-Host "`nSTEP 5 of 5: Claude" -ForegroundColor Cyan
    if (-not (Test-Path $claudeFile)) {
      Write-Host "Nothing to add: Claude keeps the ID and secret it has. If it is disconnected, click Connect and pick $email"
      Start-Process 'https://claude.ai/customize/connectors'
      return
    }
    Write-Host 'In the page that opens: Add > Add custom connector.'
    Write-Host "  URL:           https://$hostName/mcp" -ForegroundColor Green
    Write-Host '  Sign-in:       OAuth'
    Write-Host '  OAuth client:  Your own OAuth client, with the ID and secret from Notepad (NOT the Google ones)'
    Write-Host "Then click Connect and pick this Google account: $email"
    Start-Process 'https://claude.ai/customize/connectors'
    Start-Process notepad.exe "`"$claudeFile`""
    if ((Read-Host 'When Claude shows it as connected, type yes to delete that file') -eq 'yes') {
      Remove-Item $claudeFile
      Write-Host 'Deleted. Close Notepad too.'
    } else { Write-Host "Kept. Delete it yourself later: $claudeFile" -ForegroundColor Yellow }
  }
}
