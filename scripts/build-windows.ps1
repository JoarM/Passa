<#
.SYNOPSIS
Builds passa_ffi and generates its C# bindings (roadmap.md, Milestone 6).

.DESCRIPTION
Builds the native library and passa-cli (used by the binding tests), checks
that the pinned uniffi-bindgen-cs is installed, and writes into
platforms/windows/Passa.Core/generated/:

  passa_ffi.cs     the C# bindings
  native/          the native library, copied next to apps that reference
                   Passa.Core

Generated files are never committed (architecture.md §7). Run this again
after any change to the Rust code; the C# project refuses to build without
it.

Works in Windows PowerShell 5.1 and PowerShell 7 on any OS, so the C#
bindings can also be built and tested on Linux and macOS.

.PARAMETER Configuration
Cargo profile: Debug (default, for tests) or Release (for apps).

.PARAMETER Target
Optional Rust target triple, e.g. aarch64-pc-windows-msvc for Windows on Arm.
#>
param(
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Debug',
    [string]$Target = ''
)

$ErrorActionPreference = 'Stop'

# Must match the exact uniffi version pinned in Cargo.toml: bindings from a
# different UniFFI version won't load the library. See roadmap.md,
# "UniFFI version", before changing either.
$BindgenVersion = '0.12.0+v0.32.0'

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'platforms/windows/Passa.Core/generated'

function Invoke-Checked {
    param([string]$Command, [string[]]$Arguments)
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Command failed with exit code $LASTEXITCODE"
    }
}

# 1. The pinned binding generator.
$installHint = "Install it with:`n  cargo install uniffi-bindgen-cs --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v$BindgenVersion --locked"
if (-not (Get-Command uniffi-bindgen-cs -ErrorAction SilentlyContinue)) {
    throw "uniffi-bindgen-cs isn't installed. $installHint"
}
$installed = (& uniffi-bindgen-cs --version) -join ' '
if ($installed -notmatch [regex]::Escape($BindgenVersion)) {
    throw "uniffi-bindgen-cs $BindgenVersion is required, found '$installed'. $installHint"
}

# 2. The native library and passa-cli.
$cargoArgs = @('build', '-p', 'passa-ffi', '-p', 'passa-cli', '--locked')
if ($Configuration -eq 'Release') { $cargoArgs += '--release' }
if ($Target) { $cargoArgs += @('--target', $Target) }
Push-Location $root
try {
    Invoke-Checked cargo $cargoArgs
} finally {
    Pop-Location
}

$profileDir = if ($Configuration -eq 'Release') { 'release' } else { 'debug' }
$targetDir = if ($Target) { Join-Path $root "target/$Target/$profileDir" } else { Join-Path $root "target/$profileDir" }
$onWindows = $env:OS -eq 'Windows_NT'
$libName = if ($onWindows) {
    'passa_ffi.dll'
} elseif ((uname) -eq 'Darwin') {
    'libpassa_ffi.dylib'
} else {
    'libpassa_ffi.so'
}
$lib = Join-Path $targetDir $libName

# 3. The bindings, generated from the compiled library.
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force (Join-Path $out 'native') | Out-Null
Invoke-Checked uniffi-bindgen-cs @(
    '--library', $lib,
    '--config', (Join-Path $root 'crates/passa-ffi/uniffi.toml'),
    '--out-dir', $out,
    '--no-format'
)
Copy-Item $lib (Join-Path $out 'native')

# For the binding tests: the passa-cli binary they run as the other device.
$cli = Join-Path $targetDir $(if ($onWindows) { 'passa-cli.exe' } else { 'passa-cli' })
Set-Content -Path (Join-Path $out 'passa-cli-path.txt') -Value $cli -Encoding utf8

Write-Host "C# bindings and $libName written to $out"
