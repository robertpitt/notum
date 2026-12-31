# Use the actual Windows release ZIP without touching the runner's user PATH.
param([string]$Target, [string]$Version)
$ErrorActionPreference = 'Stop'
$archive = Get-Item "build/dist/notum-$Version-$Target.zip"
$digest = (Get-FileHash $archive.FullName -Algorithm SHA256).Hash
$oldPath = $env:Path
$previous = $env:NOTUM_PREFIX
$env:NOTUM_PREFIX = Join-Path (Resolve-Path 'build') ("install test " + [guid]::NewGuid())

function Invoke-RestMethod {
    @{ tag_name = "v$Version"; assets = @(@{ name = $archive.Name; digest = "sha256:$digest" }) }
}
function Invoke-WebRequest {
    param([switch]$UseBasicParsing, [string]$Uri, [string]$OutFile)
    if ($Uri -ne "https://github.com/robertpitt/notum/releases/download/v$Version/$($archive.Name)") {
        throw "Unexpected download $Uri"
    }
    Copy-Item -LiteralPath $archive.FullName -Destination $OutFile
}

try {
    $script = Get-Content -LiteralPath ./install.ps1 -Raw
    Invoke-Expression $script
    if ($env:Path -ne $oldPath) { throw 'Custom prefix changed PATH' }
    $cli = Join-Path $env:NOTUM_PREFIX 'bin/notum.cmd'
    $reported = & $cli --version
    if ($LASTEXITCODE -ne 0 -or $reported -ne "notum $Version") { throw 'Wrong installed version' }
    if (!(& $cli --help | Select-String '^  update ')) { throw 'Installed command lacks update support' }
    & $cli .agents/skills/notum/assets/brief.notum --out "$env:NOTUM_PREFIX/first build"
    if ($LASTEXITCODE -ne 0 -or !(Test-Path "$env:NOTUM_PREFIX/first build/brief.pdf")) {
        throw 'Installed command could not render the starter'
    }
    # Simulate a signed update failure without contacting GitHub from the CLI.
    # The installer must propagate the failure even if a local ZIP is available.
    @(
        '@rem Managed by the Notum installer'
        '@echo off'
        'if not "%~1"=="--help" exit /b 1'
        'echo   update      Check for a release'
        'exit /b 0'
    ) | Set-Content -LiteralPath $cli -Encoding Ascii
    try {
        Invoke-Expression $script
        throw 'Installer bypassed the signed updater'
    } catch {
        if ($_.Exception.Message -ne 'Signed Notum update failed.') { throw }
    }
    & $cli --help | Out-Null
} finally {
    if (Test-Path -LiteralPath $env:NOTUM_PREFIX) {
        Remove-Item -LiteralPath $env:NOTUM_PREFIX -Recurse -Force
    }
    $env:NOTUM_PREFIX = $previous
}
