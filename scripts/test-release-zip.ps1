[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Archive,

    [Parameter(Mandatory)]
    [ValidatePattern('\Av[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
$archivePath = (Get-Item -LiteralPath $Archive).FullName
$tempRoot = (Resolve-Path -LiteralPath ([System.IO.Path]::GetTempPath())).ProviderPath
$work = Join-Path $tempRoot ("faxina-zip-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
$appData = Join-Path $work 'roaming'
$localAppData = Join-Path $work 'local'
$profileDir = Join-Path $appData 'dev.faxina.app'

function Invoke-PackagedFaxina {
    param([Parameter(Mandatory)][string[]] $FaxinaArguments)

    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.Arguments = $FaxinaArguments -join ' '
    $start.WorkingDirectory = $package
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables['APPDATA'] = $appData
    $start.EnvironmentVariables['LOCALAPPDATA'] = $localAppData
    $start.EnvironmentVariables['RUNE_PREFS_DIR'] = $profileDir
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(30000)) {
            $process.Kill()
            $process.WaitForExit()
            throw "Packaged faxina.exe timed out running $FaxinaArguments."
        }
        if ($process.ExitCode -ne 0) {
            throw "Packaged faxina.exe exited with code $($process.ExitCode) running ${FaxinaArguments}. $($stderr.Result)"
        }
        $stdout.Result
    } finally {
        $process.Dispose()
    }
}

try {
    Expand-Archive -LiteralPath $archivePath -DestinationPath $work
    $package = Join-Path $work "faxina-$Tag-windows-x64"
    foreach ($name in @('faxina.exe', 'LICENSE', 'THIRD_PARTY_NOTICES.txt', 'README.md', 'README.pt-BR.md')) {
        $entry = Get-Item -LiteralPath (Join-Path $package $name)
        if ($entry.PSIsContainer -or $entry.Length -eq 0) {
            throw "Expected a non-empty $name in the extracted package."
        }
    }
    $exe = Join-Path $package 'faxina.exe'

    $null = New-Item -ItemType Directory -Path $profileDir, $localAppData

    $expected = "Faxina $($Tag.Substring(1))"
    $version = [string](Invoke-PackagedFaxina -FaxinaArguments @('--version'))
    if ($version.Trim() -cne $expected) {
        throw "Expected '$expected' from the extracted executable. Got '$($version.Trim())'."
    }

    # Exercise the real layout with mock data and no GPU. A positional command
    # also fails closed on older versions that don't know about check-ui.
    $prefsFile = Join-Path $profileDir 'prefs.json'
    foreach ($language in @('pt', 'en')) {
        $prefs = '{"idioma":"' + $language + '","atualizacoes":false}'
        Set-Content -LiteralPath $prefsFile -Value $prefs -Encoding ascii -NoNewline
        $expectedLabel = if ($language -eq 'pt') { 'Simular limpeza' } else { 'Preview cleanup' }
        $label = [string](Invoke-PackagedFaxina -FaxinaArguments @('check-ui'))
        if ($label.Trim() -cne $expectedLabel -or
            (Get-Content -LiteralPath $prefsFile -Raw) -cne $prefs) {
            throw "Expected '$expectedLabel' and unchanged '$language' preferences. Got '$($label.Trim())'."
        }
    }
    Write-Host "$expected package passed ZIP checks, scene layout and saved preferences."
} finally {
    $resolvedWork = Resolve-Path -LiteralPath $work
    if ($resolvedWork.ProviderPath -eq $work -and (Split-Path -Parent $work).TrimEnd('\') -eq $tempRoot.TrimEnd('\')) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
