<#
.SYNOPSIS
Creates a self-signed code-signing certificate for development MSIX packages.

.DESCRIPTION
The subject is "CN=Passa Development", which must match the Publisher in
platforms/windows/Passa.App/Package.appxmanifest. Writes:

  <OutDir>/passa-dev.pfx   the certificate with its private key (for signing)
  <OutDir>/passa-dev.cer   the public certificate (for testers to trust)

This is for development and CI only. Packages signed with it install only
on PCs that trust passa-dev.cer. Release builds need a real certificate
(roadmap.md, Milestone 12).

.PARAMETER OutDir
Where to write the files.

.PARAMETER Password
Password for the .pfx file.
#>
param(
    [Parameter(Mandatory)] [string]$OutDir,
    [Parameter(Mandatory)] [string]$Password
)
$ErrorActionPreference = 'Stop'

New-Item -ItemType Directory -Force $OutDir | Out-Null
$cert = New-SelfSignedCertificate `
    -Type Custom `
    -Subject 'CN=Passa Development' `
    -FriendlyName 'Passa development package signing' `
    -KeyUsage DigitalSignature `
    -KeyAlgorithm RSA -KeyLength 3072 `
    -CertStoreLocation 'Cert:\CurrentUser\My' `
    -NotAfter (Get-Date).AddYears(1) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
try {
    $secure = ConvertTo-SecureString -String $Password -Force -AsPlainText
    Export-PfxCertificate -Cert $cert -FilePath (Join-Path $OutDir 'passa-dev.pfx') -Password $secure | Out-Null
    Export-Certificate -Cert $cert -FilePath (Join-Path $OutDir 'passa-dev.cer') | Out-Null
} finally {
    # Keep the key only in the .pfx, not in the user's certificate store.
    Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)"
}
Write-Host "Wrote passa-dev.pfx and passa-dev.cer to $OutDir"
