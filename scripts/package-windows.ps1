param([switch]$Sign)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
$version = (Get-Content Cargo.toml | Select-String '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
if (!$version) { throw 'Expected a numeric Cargo version' }
$compiler = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
if (!$compiler) { $compiler = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
if (!(Test-Path $compiler)) { throw 'Install NSIS 3 first' }
if ($Sign -and (!$env:WINDOWS_CERT_THUMBPRINT -or !$env:WINDOWS_TIMESTAMP_URL)) {
    throw 'Set WINDOWS_CERT_THUMBPRINT and WINDOWS_TIMESTAMP_URL for signing'
}
function Protect-ReleaseFile([string]$Path) {
    & signtool.exe sign /sha1 $env:WINDOWS_CERT_THUMBPRINT /fd SHA256 /tr $env:WINDOWS_TIMESTAMP_URL /td SHA256 $Path
    if ($LASTEXITCODE) { throw 'Signing failed' }
    & signtool.exe verify /pa $Path
    if ($LASTEXITCODE) { throw 'Signature verification failed' }
}
cargo build --locked --release --timings --features desktop --bin federra --bin FederraAuth --target-dir target
if ($LASTEXITCODE) { throw 'Build failed' }
$dist = (New-Item -Type Directory -Force target\dist).FullName
$binary = "$dist\federra.exe"
Copy-Item target\release\federra.exe $binary -Force
$installer = "$dist\Federra-$version-x64.exe"
$auth = "$dist\FederraAuth.exe"
Copy-Item target\release\FederraAuth.exe $auth -Force
if ($Sign) { Protect-ReleaseFile $binary; Protect-ReleaseFile $auth }
& $compiler "/DVERSION=$version" "/DBINARY=$binary" "/DAUTH=$auth" "/DOUTPUT=$installer" packaging\ElementNative.nsi
if ($LASTEXITCODE) { throw 'Installer build failed' }
if ($Sign) { Protect-ReleaseFile $installer }
Get-FileHash $installer -Algorithm SHA256
