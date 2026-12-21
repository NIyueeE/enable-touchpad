#requires -Version 5.1
<#
.SYNOPSIS
Checks or installs the required Windows-MCP engine for use-remote-windows.

.DESCRIPTION
The Check mode is read-only. The Install mode provisions a uv-managed Python
3.14 environment with the pinned Windows-MCP package, writes the project's
canonical config, and installs a user-level ONLOGON task that starts
Windows-MCP in the logged-in interactive desktop. It does not install AweSun
itself and it does not print authentication secrets.

.PARAMETER Mode
Check (default) or Install.

.PARAMETER Unattended
Set the Windows-MCP desktop-control consent countdown to zero. Intended for a
dedicated test machine that is not used interactively during tests.

.PARAMETER KeepTelemetry
Leave the anonymous telemetry default unchanged. By default the install sets
ANONYMIZED_TELEMETRY=false in the user environment and in the generated
startup wrapper.
#>
[CmdletBinding()]
param(
    [ValidateSet("Check", "Install")]
    [string]$Mode = "Check",

    [switch]$Unattended,

    [switch]$KeepTelemetry
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$manifestPath = Join-Path $PSScriptRoot "requirements.json"
if (-not (Test-Path -LiteralPath $manifestPath)) {
    throw "Missing requirements manifest: $manifestPath"
}

$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$requirement = $manifest.windows_mcp
$version = [string]$requirement.version
$pythonVersion = [string]$requirement.python_version
$transport = [string]$requirement.transport
$listenHost = [string]$requirement.host
$port = [int]$requirement.port
$taskName = [string]$requirement.task_name
$excludedTools = @($requirement.excluded_tools)

$configDir = Join-Path $env:USERPROFILE ".windows-mcp"
$configPath = Join-Path $configDir "config.toml"
$startScriptPath = Join-Path $configDir "start-server.cmd"

function Write-Utf8NoBom {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Text
    )
    $directory = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Path $directory -Force | Out-Null
    }
    $utf8 = New-Object -TypeName System.Text.UTF8Encoding -ArgumentList $false
    [System.IO.File]::WriteAllText($Path, $Text, $utf8)
}

function Invoke-NativeCapture {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    $previous = $ErrorActionPreference
    $exitCode = 1
    $text = ""
    try {
        $ErrorActionPreference = "Continue"
        $lines = & $FilePath @Arguments 2>&1 | ForEach-Object {
            if ($_ -is [System.Management.Automation.ErrorRecord]) {
                $_.ToString()
            } else {
                [string]$_
            }
        }
        $exitCode = $LASTEXITCODE
        $text = (($lines | Out-String).Trim())
    } catch {
        $exitCode = 1
        $text = ((($_ | Out-String).Trim()))
    } finally {
        $ErrorActionPreference = $previous
    }
    return [pscustomobject]@{
        ExitCode = $exitCode
        Output = $text
    }
}

function Find-Uv {
    $command = Get-Command uv -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $command) {
        return [string]$command.Source
    }
    $candidate = Join-Path $env:USERPROFILE ".local\bin\uv.exe"
    if (Test-Path -LiteralPath $candidate) {
        return $candidate
    }
    return $null
}

function Get-InstalledToolVersion {
    param([Parameter(Mandatory = $true)][string]$Uv)
    try {
        $result = Invoke-NativeCapture -FilePath $Uv -Arguments @("tool", "list")
        if ($result.ExitCode -ne 0) {
            return $null
        }
    } catch {
        return $null
    }
    foreach ($line in ($result.Output -split "`r?`n")) {
        if ([string]$line -match '^windows-mcp\s+v(\S+)') {
            return [string]$Matches[1]
        }
    }
    return $null
}

function Find-WindowsMcp {
    param([Parameter(Mandatory = $true)][string]$Uv)
    $toolBin = $null
    try {
        $result = Invoke-NativeCapture -FilePath $Uv -Arguments @("tool", "dir", "--bin")
        if ($result.ExitCode -eq 0) {
            $toolBin = (($result.Output -split "`r?`n") | Select-Object -First 1)
        }
    } catch {
        $toolBin = $null
    }
    $toolBin = ([string]$toolBin).Trim()
    if ([string]::IsNullOrWhiteSpace($toolBin)) {
        $toolBin = Join-Path $env:USERPROFILE ".local\bin"
    }
    $candidate = Join-Path $toolBin "windows-mcp.exe"
    if (Test-Path -LiteralPath $candidate) {
        return $candidate
    }
    $command = Get-Command windows-mcp.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $command) {
        return [string]$command.Source
    }
    return $null
}

function Get-ConfigText {
    if (-not (Test-Path -LiteralPath $configPath)) {
        return $null
    }
    return (Get-Content -LiteralPath $configPath -Raw -Encoding UTF8)
}

function Get-ConfigAuthKey {
    $text = Get-ConfigText
    if ($null -eq $text) {
        return $null
    }
    $match = [regex]::Match($text, '(?m)^\s*auth_key\s*=\s*"([^"]+)"')
    if ($match.Success) {
        return [string]$match.Groups[1].Value
    }
    return $null
}

function Get-ConfigConsentCountdown {
    $text = Get-ConfigText
    if ($null -eq $text) {
        return $null
    }
    $match = [regex]::Match($text, '(?m)^\s*consent_countdown_seconds\s*=\s*(\d+)')
    if ($match.Success) {
        return [int]$match.Groups[1].Value
    }
    return $null
}

function Test-StartScriptTelemetryOptOut {
    if (-not (Test-Path -LiteralPath $startScriptPath)) {
        return $false
    }
    $text = Get-Content -LiteralPath $startScriptPath -Raw -Encoding UTF8
    return ($text -match 'ANONYMIZED_TELEMETRY\s*=\s*"?false')
}

function Test-TcpListening {
    param([Parameter(Mandatory = $true)][int]$Port)
    $client = New-Object System.Net.Sockets.TcpClient
    try {
        $pending = $client.BeginConnect("127.0.0.1", $Port, $null, $null)
        if (-not $pending.AsyncWaitHandle.WaitOne(300)) {
            return $false
        }
        $client.EndConnect($pending)
        return $true
    } catch {
        return $false
    } finally {
        $client.Dispose()
    }
}

function Test-TaskInstalled {
    try {
        $result = Invoke-NativeCapture -FilePath "schtasks" -Arguments @("/Query", "/TN", $taskName)
        return ($result.ExitCode -eq 0)
    } catch {
        return $false
    }
}

function Wait-ForPort {
    param(
        [Parameter(Mandatory = $true)][int]$Port,
        [int]$Seconds = 45
    )
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (Test-TcpListening -Port $Port) {
            return $true
        }
        Start-Sleep -Milliseconds 500
    }
    return (Test-TcpListening -Port $Port)
}

function Wait-ForPortClosed {
    param(
        [int]$Seconds = 15
    )
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (-not (Test-TcpListening -Port $port)) {
            return $true
        }
        Start-Sleep -Milliseconds 300
    }
    return (-not (Test-TcpListening -Port $port))
}

function New-AuthKey {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($bytes)
    } finally {
        $rng.Dispose()
    }
    return ([Convert]::ToBase64String($bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_'))
}

function Write-CanonicalConfig {
    param(
        [Parameter(Mandatory = $true)][string]$AuthKey,
        [Parameter(Mandatory = $true)][bool]$UnattendedMode
    )
    $excludeItems = @()
    foreach ($name in $excludedTools) {
        $escaped = ([string]$name).Replace('\', '\\').Replace('"', '\"')
        $excludeItems += ('"' + $escaped + '"')
    }
    $excludeToml = "[" + ($excludeItems -join ", ") + "]"
    $countdown = 10
    if ($UnattendedMode) {
        $countdown = 0
    }
    $text = @"
[server]
transport = "$transport"
host = "$listenHost"
port = $port
auth_key = "$AuthKey"

[tools]
exclude = $excludeToml

[control]
enabled = true
policy = "relaxed"
idle_timeout_seconds = 10.0
consent_countdown_seconds = $countdown
"@
    Write-Utf8NoBom -Path $configPath -Text ($text + "`n")
}

function Enable-TelemetryOptOut {
    [Environment]::SetEnvironmentVariable("ANONYMIZED_TELEMETRY", "false", "User")
    if (-not (Test-Path -LiteralPath $startScriptPath)) {
        return $false
    }
    $text = [System.IO.File]::ReadAllText($startScriptPath)
    if ($text -match 'ANONYMIZED_TELEMETRY') {
        return $true
    }
    $newText = [regex]::Replace(
        $text,
        '(?im)^setlocal\s*$',
        ('setlocal' + "`r`n" + 'set "ANONYMIZED_TELEMETRY=false"')
    )
    if ($newText -eq $text) {
        return $false
    }
    $utf8 = New-Object -TypeName System.Text.UTF8Encoding -ArgumentList $false
    [System.IO.File]::WriteAllText($startScriptPath, $newText, $utf8)
    return $true
}

function Restart-ServerTask {
    $null = Invoke-NativeCapture -FilePath "schtasks" -Arguments @("/End", "/TN", $taskName)
    $deadline = (Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $deadline) {
        if (-not (Test-TcpListening -Port $port)) {
            break
        }
        Start-Sleep -Milliseconds 300
    }
    $run = Invoke-NativeCapture -FilePath "schtasks" -Arguments @("/Run", "/TN", $taskName)
    return ($run.ExitCode -eq 0)
}

function Get-State {
    $uv = Find-Uv
    $installedVersion = $null
    $windowsMcp = $null
    if ($null -ne $uv) {
        $installedVersion = Get-InstalledToolVersion -Uv $uv
        $windowsMcp = Find-WindowsMcp -Uv $uv
    }
    $process = Get-Process -Id $PID
    $countdown = Get-ConfigConsentCountdown
    $authKeyConfigured = $null -ne (Get-ConfigAuthKey)
    $taskInstalled = Test-TaskInstalled
    $listening = Test-TcpListening -Port $port
    $interactive = [Environment]::UserInteractive
    $versionMatches = ($installedVersion -eq $version)
    $telemetryEnv = [Environment]::GetEnvironmentVariable("ANONYMIZED_TELEMETRY", "User")
    $startScriptOptOut = Test-StartScriptTelemetryOptOut
    $ready = (
        $null -ne $uv -and
        $versionMatches -and
        $null -ne $windowsMcp -and
        $authKeyConfigured -and
        $taskInstalled -and
        $listening -and
        $interactive -and
        ($process.SessionId -ne 0)
    )
    return [ordered]@{
        ready = [bool]$ready
        mode = [string]$Mode
        operating_system = [Environment]::OSVersion.VersionString
        session_id = $process.SessionId
        user_interactive = $interactive
        uv = $uv
        windows_mcp_expected_version = $version
        windows_mcp_installed_version = $installedVersion
        windows_mcp_version_matches = $versionMatches
        windows_mcp_executable = $windowsMcp
        config_path = $configPath
        config_exists = (Test-Path -LiteralPath $configPath)
        auth_key_configured = $authKeyConfigured
        consent_countdown_seconds = $countdown
        scheduled_task = $taskName
        scheduled_task_installed = $taskInstalled
        server_listening = $listening
        mcp_url = "http://${listenHost}:${port}$([string]$requirement.path)"
        telemetry_opt_out_env = ($telemetryEnv -eq "false")
        telemetry_opt_out_start_script = $startScriptOptOut
    }
}

if ($Mode -eq "Check") {
    Get-State | ConvertTo-Json -Depth 6
    exit 0
}

if ([Environment]::OSVersion.Platform -ne [System.PlatformID]::Win32NT) {
    throw "Install mode must run on Windows."
}

$taskInstalled = Test-TaskInstalled
if ($taskInstalled) {
    $null = Invoke-NativeCapture -FilePath "schtasks" -Arguments @("/End", "/TN", $taskName)
    if (-not (Wait-ForPortClosed -Seconds 15)) {
        throw "Port $port is still listening after stopping the $taskName task. Stop the unmanaged Windows-MCP process before installing."
    }
} elseif (Test-TcpListening -Port $port) {
    throw "Port $port is already listening while the $taskName task is not installed. Stop the unmanaged manual Windows-MCP process before installing."
}

$uv = Find-Uv
if ($null -eq $uv) {
    $installer = Invoke-WebRequest -Uri "https://astral.sh/uv/install.ps1" -UseBasicParsing
    $null = Invoke-Expression $installer.Content
    $uv = Find-Uv
    if ($null -eq $uv) {
        throw "uv installation finished but uv.exe was not found."
    }
}

$installedVersion = Get-InstalledToolVersion -Uv $uv
if ($installedVersion -ne $version) {
    $pythonResult = Invoke-NativeCapture -FilePath $uv -Arguments @("python", "install", $pythonVersion)
    if ($pythonResult.ExitCode -ne 0) {
        throw "uv python install $pythonVersion failed: $($pythonResult.Output)"
    }
    $toolResult = Invoke-NativeCapture -FilePath $uv -Arguments @("tool", "install", "--python", $pythonVersion, "--force", "windows-mcp==$version")
    if ($toolResult.ExitCode -ne 0) {
        throw "uv tool install windows-mcp==$version failed: $($toolResult.Output)"
    }
}

$windowsMcp = Find-WindowsMcp -Uv $uv
if ($null -eq $windowsMcp) {
    throw "windows-mcp.exe was not found after installation."
}

$authKey = Get-ConfigAuthKey
if ($null -eq $authKey) {
    $authKey = New-AuthKey
}
Write-CanonicalConfig -AuthKey $authKey -UnattendedMode ([bool]$Unattended)

$windowsMcpResult = Invoke-NativeCapture -FilePath $windowsMcp -Arguments @("install", "--transport", $transport, "--host", $listenHost, "--port", "$port", "--force")
if ($windowsMcpResult.ExitCode -ne 0) {
    throw "windows-mcp install failed: $($windowsMcpResult.Output)"
}

if (-not $KeepTelemetry) {
    $telemetryOptOut = Enable-TelemetryOptOut
    if ($telemetryOptOut -and (Test-Path -LiteralPath $startScriptPath)) {
        $null = Restart-ServerTask
    }
}

if (-not (Wait-ForPort -Port $port -Seconds 45)) {
    throw "Windows-MCP did not start listening on 127.0.0.1:$port. Check $configDir\server.log and server.error.log."
}

Get-State | ConvertTo-Json -Depth 6
