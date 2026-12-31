# Run in a child scope when pasted into PowerShell.
& {
    $ErrorActionPreference = 'Stop'
    $arch = [Environment]::GetEnvironmentVariable('PROCESSOR_ARCHITECTURE', 'Machine')
    if (!$arch) { $arch = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() }
    $target = switch ($arch) {
        'ARM64' { 'aarch64-pc-windows-msvc' }
        'AMD64' { 'x86_64-pc-windows-msvc' }
        'X64'   { 'x86_64-pc-windows-msvc' }
        default { throw "No Windows desktop build for $arch." }
    }

    $prefix = $env:NOTUM_PREFIX
    if (!$prefix) { $prefix = Join-Path $env:LOCALAPPDATA 'Notum' }
    if (![IO.Path]::IsPathRooted($prefix)) { throw 'NOTUM_PREFIX must be an absolute path.' }
    $bin = Join-Path $prefix 'bin'
    $launcher = Join-Path $bin 'notum.cmd'
    $marker = '@rem Managed by the Notum installer'
    if ((Test-Path -LiteralPath $launcher) -and (Get-Content -LiteralPath $launcher -TotalCount 1) -ne $marker) {
        throw "Refusing to replace $launcher. Choose another NOTUM_PREFIX."
    }
    if (Test-Path -LiteralPath $launcher) {
        $helpText = & $launcher --help
        if ($LASTEXITCODE -ne 0) { throw 'Cannot identify the installed Notum version.' }
        if ($helpText -cmatch '^  update ') {
            & $launcher update
            if ($LASTEXITCODE -ne 0) { throw 'Signed Notum update failed.' }
            return
        }
    }

    $release = Invoke-RestMethod 'https://api.github.com/repos/robertpitt/notum/releases/latest'
    $tag = $release.tag_name
    if ($tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid release tag.' }
    $version = $tag.Substring(1)
    $name = "notum-$version-$target"
    $dest = Join-Path $prefix $name
    [IO.Directory]::CreateDirectory($bin) | Out-Null
    $work = Join-Path $prefix ('.install-' + [guid]::NewGuid())
    [IO.Directory]::CreateDirectory($work) | Out-Null
    try {
        $source = $dest
        if (!(Test-Path -LiteralPath $dest)) {
            Write-Host "Downloading $name..."
            $asset = $release.assets | Where-Object { $_.name -eq "$name.zip" }
            if ($asset.digest -notmatch '^sha256:[a-f0-9]{64}$') { throw "Missing SHA-256 for $name.zip." }
            $zip = Join-Path $work "$name.zip"
            $url = "https://github.com/robertpitt/notum/releases/download/$tag/$name.zip"
            $ProgressPreference = 'SilentlyContinue'
            Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip
            $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
            if ("sha256:$hash" -ne $asset.digest) { throw "SHA-256 mismatch for $name.zip." }
            Expand-Archive -LiteralPath $zip -DestinationPath $work
            $source = Join-Path $work $name
        }
        $cli = Join-Path $source 'notum.exe'
        if (!(Test-Path -LiteralPath (Join-Path $source 'notum-editor.exe') -PathType Leaf)) {
            throw 'Missing Notum editor.'
        }
        $reported = & $cli --version
        if ($LASTEXITCODE -ne 0 -or $reported -ne "notum $version") { throw "Cannot run $name." }
        & $cli fonts | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cannot load packaged fonts.' }
        if ($source -ne $dest) { [IO.Directory]::Move($source, $dest) }

        $next = Join-Path $work 'notum.cmd'
        @($marker, '@echo off', ('"%~dp0..\' + $name + '\notum.exe" %*')) |
            Set-Content -LiteralPath $next -Encoding Ascii
        if (Test-Path -LiteralPath $launcher) {
            [IO.File]::Replace($next, $launcher, (Join-Path $work 'previous.cmd'))
        } else {
            [IO.File]::Move($next, $launcher)
        }
    } finally {
        Remove-Item -LiteralPath $work -Recurse -Force
    }

    if (!$env:NOTUM_PREFIX) {
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($userPath -split ';') -notcontains $bin) {
            [Environment]::SetEnvironmentVariable('Path', "$bin;$userPath", 'User')
        }
        if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$bin;$env:Path" }
    }
    Write-Host "Installed Notum $version at $launcher"
}
