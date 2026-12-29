# Builds the ZIP, the installer and SHA256SUMS from an executable that is already compiled.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\Av[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$name = "faxina-$Tag-windows-x64"
$exe = 'target\x86_64-pc-windows-msvc\release\faxina.exe'

$null = New-Item -ItemType Directory $name
Copy-Item $exe, LICENSE, THIRD_PARTY_NOTICES.txt, README.md, README.pt-BR.md $name
Compress-Archive $name "$name.zip"

& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp "/DVersion=$($Tag.Substring(1))" "/DExe=$exe" '/DOut=.' "/DName=$name-setup" scripts\setup.iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with code $LASTEXITCODE." }

$sums = foreach ($file in "$name.zip", "$name-setup.exe") {
    "$((Get-FileHash $file).Hash.ToLower())  $file`n"
}
-join $sums | Out-File SHA256SUMS -Encoding ascii -NoNewline
