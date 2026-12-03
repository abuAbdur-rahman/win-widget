# Build an update-signed setup on Windows with the Windows SDK, NSIS and Minisign.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $UpdatePublicKey,

    [Parameter(Mandatory)]
    [string] $UpdatePrivateKey,

    [ValidatePattern('^[0-9a-fA-F]{40}$')]
    [string] $CertificateThumbprint,

    [uri] $TimestampUrl
)

$ErrorActionPreference = 'Stop'
$useAuthenticode = [bool] $CertificateThumbprint
if ($useAuthenticode -xor ($null -ne $TimestampUrl)) {
    throw 'Specify both CertificateThumbprint and TimestampUrl for Authenticode, or omit both.'
}
if ($useAuthenticode -and (!$TimestampUrl.IsAbsoluteUri -or $TimestampUrl.Scheme -notin 'http', 'https')) {
    throw 'Use an HTTP or HTTPS RFC 3161 timestamp server.'
}

$publicKeyPath = (Resolve-Path -LiteralPath $UpdatePublicKey).Path
$privateKeyPath = (Resolve-Path -LiteralPath $UpdatePrivateKey).Path
$key = (Get-Content -LiteralPath $publicKeyPath | Select-Object -Last 1).Trim()
if ($key -notmatch '^RW[A-Za-z0-9+/]+={0,2}$') {
    throw 'The Minisign public key file is invalid.'
}

if ($useAuthenticode) {
    $signTool = (Get-Command signtool.exe -CommandType Application).Source
}
$minisign = (Get-Command minisign.exe -CommandType Application).Source
$nsis = (Get-Command makensis.exe -CommandType Application).Source
$cargo = (Get-Command cargo.exe -CommandType Application).Source
$repo = Split-Path -Parent $PSScriptRoot
$previousKey = $env:DESKTILES_UPDATE_PUBLIC_KEY
$revision = git -C $repo rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'Could not identify the source commit.' }
$changes = git -C $repo status --porcelain
if ($LASTEXITCODE -ne 0 -or $changes) { throw 'Sign from a clean DeskTiles checkout.' }

function Invoke-Checked {
    param([string] $Executable, [string[]] $ArgumentList)
    & $Executable @ArgumentList
    if ($LASTEXITCODE -ne 0) {
        throw "$(Split-Path -Leaf $Executable) failed with exit code $LASTEXITCODE."
    }
}

function Protect-Executable {
    param([string] $Path)
    Invoke-Checked $signTool @('sign', '/sha1', $CertificateThumbprint, '/fd', 'SHA256',
        '/tr', $TimestampUrl.AbsoluteUri, '/td', 'SHA256', $Path)
    Invoke-Checked $signTool @('verify', '/pa', '/tw', $Path)
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Thumbprint -ne $CertificateThumbprint -or
        $null -eq $signature.TimeStamperCertificate) {
        throw "Publisher or timestamp verification failed for $Path."
    }
}

Push-Location $repo
try {
    $env:DESKTILES_UPDATE_PUBLIC_KEY = $key
    $metadata = & $cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the release version.' }
    $package = ($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'desktiles'
    $version = $package.version
    if (!$version) { throw 'Could not find the DeskTiles Cargo version.' }
    $tagCommit = git rev-parse --verify "refs/tags/v${version}^{commit}"
    if ($LASTEXITCODE -ne 0 -or $tagCommit -ne $revision) {
        throw "Check out the commit tagged v$version before signing."
    }

    $destination = Join-Path $repo "target/signed/v$version"
    if (Test-Path -LiteralPath $destination) {
        throw "Signed output already exists at $destination."
    }

    Invoke-Checked $cargo @('build', '--locked', '--release', '--target-dir', 'target',
        '--target', 'x86_64-pc-windows-msvc')
    $binary = Join-Path $repo 'target/x86_64-pc-windows-msvc/release/desktiles.exe'
    $staging = Join-Path $repo "target/desktiles-package-$([guid]::NewGuid().ToString('N'))"
    $assets = Join-Path $staging 'assets'
    New-Item -ItemType Directory -Path $assets | Out-Null
    if ($useAuthenticode) {
        $signedBinary = Join-Path $staging 'desktiles.exe'
        Copy-Item -LiteralPath $binary -Destination $signedBinary
        Protect-Executable $signedBinary
        $binary = $signedBinary
    }
    $setup = Join-Path $assets 'DeskTiles-Windows-x64-Setup.exe'
    Invoke-Checked $nsis @("/DDESKTILES_BINARY=$binary", "/DDESKTILES_OUTPUT=$setup",
        "/DDESKTILES_VERSION=$version", 'installer/DeskTiles.nsi')
    if ($useAuthenticode) {
        Protect-Executable $setup
    }

    $signaturePath = "$setup.minisig"
    Invoke-Checked $minisign @('-S', '-s', $privateKeyPath, '-m', $setup, '-x', $signaturePath,
        '-t', "DeskTiles $version")
    Invoke-Checked $minisign @('-V', '-p', $publicKeyPath, '-m', $setup, '-x', $signaturePath)

    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    [IO.Directory]::Move($assets, $destination)
    Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $destination (Split-Path -Leaf $setup))
}
finally {
    $env:DESKTILES_UPDATE_PUBLIC_KEY = $previousKey
    Pop-Location
}
