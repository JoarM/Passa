<#
.SYNOPSIS
Builds Passa's signed MSIX package for Windows (roadmap.md, Milestone 7).

.DESCRIPTION
Builds the native library and C# bindings in release mode
(build-windows.ps1), then the app as an MSIX package signed with the given
certificate. Without -Certificate, creates a throwaway development
certificate first (new-dev-certificate.ps1).

The package lands in <OutDir>. To install a development package, the PC
must trust its certificate: import passa-dev.cer into "Trusted People" for
the local machine (needs admin), then open the .msix.

.PARAMETER Certificate
A .pfx file to sign with. Omit to create a development certificate.

.PARAMETER Password
The .pfx password.

.PARAMETER Platform
x64 (default) or ARM64.

.PARAMETER OutDir
Where to put the package. Default: target/windows-package.
#>
param(
    [string]$Certificate = '',
    [string]$Password = '',
    [ValidateSet('x64', 'ARM64')] [string]$Platform = 'x64',
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) { $OutDir = Join-Path $root 'target/windows-package' }
New-Item -ItemType Directory -Force $OutDir | Out-Null

if (-not $Certificate) {
    $Password = [guid]::NewGuid().ToString('N')
    & (Join-Path $PSScriptRoot 'new-dev-certificate.ps1') -OutDir $OutDir -Password $Password
    $Certificate = Join-Path $OutDir 'passa-dev.pfx'
}

$target = if ($Platform -eq 'ARM64') { 'aarch64-pc-windows-msvc' } else { '' }
& (Join-Path $PSScriptRoot 'build-windows.ps1') -Configuration Release -Target $target
if ($LASTEXITCODE -ne 0) { throw "build-windows.ps1 failed" }

$project = Join-Path $root 'platforms/windows/Passa.App/Passa.App.csproj'
Get-ChildItem $OutDir -Recurse -Filter *.msix | Remove-Item
& dotnet build $project -c Release "-p:Platform=$Platform" -p:PassaPackage=true "-p:AppxPackageDir=$OutDir\"
if ($LASTEXITCODE -ne 0) { throw "dotnet build failed with exit code $LASTEXITCODE" }

# Sign with signtool from the Windows SDK build tools package the build used.
$signtool = Get-ChildItem (Join-Path $env:USERPROFILE '.nuget/packages/microsoft.windows.sdk.buildtools') -Recurse -Filter signtool.exe |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw "signtool.exe not found in the Microsoft.Windows.SDK.BuildTools package" }
foreach ($package in Get-ChildItem $OutDir -Recurse -Filter *.msix) {
    & $signtool.FullName sign /fd SHA256 /f $Certificate /p $Password $package.FullName
    if ($LASTEXITCODE -ne 0) { throw "signing $($package.Name) failed" }
    Write-Host "Package: $($package.FullName)"
}
