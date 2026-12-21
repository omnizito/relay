# Run from a PowerShell process with Rust and the Windows build tools on PATH.
param([switch]$SkipInstall)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!$SkipInstall) {
        npm.cmd --prefix ui ci --no-audit --no-fund
        if ($LASTEXITCODE) { throw 'Relay UI dependencies failed to install.' }
    }
    npm.cmd --prefix ui run build
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath 'ui/dist/index.html')) { throw 'Relay UI build failed.' }
    cargo test --release --locked
    if ($LASTEXITCODE) { throw 'Relay tests failed.' }
    cargo build --release --locked --bin relay-desktop
    if ($LASTEXITCODE) { throw 'Relay build failed.' }
    $metadata = cargo metadata --format-version 1 --locked --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read the Cargo package version.' }
    $version = ($metadata.packages | Where-Object name -eq 'relay').version
    $binary = Get-Item -LiteralPath (Join-Path $metadata.target_directory 'release\relay-desktop.exe')
    if (!$version -or $binary.VersionInfo.ProductVersion -ne $version -or
        $binary.VersionInfo.ProductName -ne 'Relay' -or
        ($binary.VersionInfo.OriginalFilename -and $binary.VersionInfo.OriginalFilename -ne $binary.Name)) {
        throw 'Relay executable metadata does not match the current package.'
    }

    $reader = [IO.BinaryReader]::new($binary.OpenRead())
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'Expected a Windows x64 executable.'
        }
    } finally { $reader.Dispose() }

    $dist = New-Item -ItemType Directory -Path 'dist' -Force
    $name = "Relay-$version-windows-x64"
    $folder = New-Item -ItemType Directory -Path (Join-Path $dist.FullName $name) -Force
    $exe = Join-Path $folder.FullName $binary.Name
    $readme = Join-Path $folder.FullName 'README.txt'
    $license = Join-Path $folder.FullName 'LICENSE'
    $zip = Join-Path $dist.FullName "$name.zip"
    $expected = (Get-FileHash -LiteralPath $binary.FullName).Hash
    if (!(Test-Path -LiteralPath $exe) -or (Get-FileHash -LiteralPath $exe).Hash -ne $expected) {
        Copy-Item -LiteralPath $binary.FullName -Destination $exe -Force
    }
    Copy-Item -LiteralPath 'README.txt' -Destination $readme -Force
    $diffLicense = Get-Content -LiteralPath 'ui/node_modules/diff/LICENSE' -Raw
    Add-Content -LiteralPath $readme -Encoding utf8 -Value "`r`nThird-party notice (jsdiff)`r`n`r`n$diffLicense"
    Copy-Item -LiteralPath 'LICENSE' -Destination $license -Force
    Compress-Archive -LiteralPath $exe,$readme,$license -DestinationPath $zip -Force

    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        if ($archive.Entries.Count -ne 3 -or !$archive.GetEntry('README.txt') -or !$archive.GetEntry('LICENSE')) {
            throw 'Unexpected files in the release ZIP.'
        }
        $stream = $archive.GetEntry($binary.Name).Open()
        try {
            if ((Get-FileHash -InputStream $stream).Hash -ne $expected) {
                throw 'Archived executable differs from the release build.'
            }
        } finally { $stream.Dispose() }
    } finally { $archive.Dispose() }
    $checksum = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()
    "$checksum  $name.zip" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    Write-Output "Verified $zip"
} finally {
    Pop-Location
}
