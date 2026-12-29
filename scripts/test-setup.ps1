# Installs, updates and removes Faxina for real. Only for a machine that is thrown away.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Setup,

    [Parameter(Mandatory)]
    [ValidatePattern('\Av[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This test installs and removes Faxina. Run it only in CI.' }

$setupPath = (Get-Item -LiteralPath $Setup).FullName
$app = Join-Path $env:LOCALAPPDATA 'Programs\Faxina'
$exe = Join-Path $app 'faxina.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Faxina.lnk'
$settings = Join-Path $env:APPDATA 'dev.faxina.app\test-keeps-this.txt'
$work = New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP ([Guid]::NewGuid()))

function Assert($Condition, $Message) { if (-not $Condition) { throw $Message } }

function Run($File, $Arguments) {
    $process = Start-Process $File $Arguments -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$File did not finish." }
    $process.ExitCode
}

function Get-Entry {
    Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Faxina' }
}

function Wait-Until($Condition, $Message) {
    foreach ($i in 1..60) { if (& $Condition) { return }; Start-Sleep -Milliseconds 500 }
    throw $Message
}

$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

# An older version, with something else in place of the program, to see it replaced.
$oldExe = Join-Path $work 'old.exe'
'old' | Out-File $oldExe
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp /DVersion=0.0.1 "/DExe=$oldExe" "/DOut=$work" /DName=old-setup (Join-Path $PSScriptRoot 'setup.iss')
Assert ($LASTEXITCODE -eq 0) 'The older installer did not compile.'
Assert ((Run (Join-Path $work 'old-setup.exe') $silent) -eq 0) 'The older version did not install.'
Assert ((Get-Entry).DisplayVersion -eq '0.0.1') 'The older version is not in the list of installed apps.'

$null = New-Item -ItemType File -Force $settings

Assert ((Run $setupPath $silent) -eq 0) 'The update failed.'
$entry = @(Get-Entry)
Assert ($entry.Count -eq 1) "Expected one installed Faxina, found $($entry.Count)."
Assert ($entry[0].DisplayVersion -eq $Tag.Substring(1)) "Installed version is $($entry[0].DisplayVersion)."
Assert ($entry[0].PSPath -match 'HKEY_CURRENT_USER') 'Faxina was installed for the whole machine.'
Assert (Test-Path $shortcut) 'There is no Start menu shortcut.'
$version = (& $exe --version | Out-String).Trim()
Assert ($version -eq "Faxina $($Tag.Substring(1))") "The installed program says '$version'."

# With the window open, neither the installer nor the uninstaller may go on.
$running = Start-Process $exe -PassThru
$mutex = $null
Wait-Until { [Threading.Mutex]::TryOpenExisting('dev.faxina.app', [ref] $mutex) } 'The open window does not say it is running.'
$mutex.Dispose()
Assert ((Run $setupPath $silent) -ne 0) 'The installer went on with Faxina open.'
Assert (-not $running.HasExited) 'The installer closed Faxina.'
$uninstaller = Join-Path $app 'unins000.exe'
$null = Run $uninstaller $silent
Start-Sleep -Seconds 3
Assert (Test-Path $exe) 'The uninstaller went on with Faxina open.'
Assert (-not $running.HasExited) 'The uninstaller closed Faxina.'
$running.Kill()
$running.WaitForExit()

$null = Run $uninstaller $silent
Wait-Until { -not (Test-Path $app) } 'The program folder is still there.'
Assert (-not (Test-Path $shortcut)) 'The shortcut is still there.'
Assert (-not (Get-Entry)) 'Faxina is still in the list of installed apps.'
Assert (Test-Path $settings) 'The settings were deleted.'
Write-Host "Faxina $Tag installs, updates, waits for the open window and uninstalls."
