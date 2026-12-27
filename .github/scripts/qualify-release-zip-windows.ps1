[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$Scratch,
    [Parameter(Mandatory)][string]$Fixture
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
Set-StrictMode -Version Latest

New-Item -ItemType Directory -Path $Scratch | Out-Null
$source = Join-Path $Scratch 'source'
Copy-Item -LiteralPath $Fixture -Destination $source -Recurse
$child = Join-Path $source 'skills'
$casePath = Join-Path $Scratch 'CaseInspector.txt'
Set-Content -LiteralPath $casePath -Value 'case-insensitive volume'
if (-not (Test-Path -LiteralPath (Join-Path $Scratch 'caseinspector.txt'))) {
    throw 'The runner scratch volume is case-sensitive.'
}
Write-Output 'The runner scratch volume resolves mixed-case filenames.'

function Assert-Rejected([string]$Destination, [string]$Missing, [string]$Reason) {
    $message = (& $Compiler bundle-source $source --out $Destination 2>&1 | Out-String)
    $status = $LASTEXITCODE
    Write-Output $message
    $plain = $message -replace '(?m)^\s*[│·]\s*', ' ' -replace '\s+', ' '
    if ($status -ne 1 -or $plain -notlike "*$Reason*") {
        throw "Expected exit 1 and diagnostic '$Reason' for $Destination. Got exit $status."
    }
    if (Test-Path -LiteralPath $Missing) {
        throw "Bundling unexpectedly created a directory inside the source at $Missing."
    }
}

$junction = Join-Path $Scratch 'linked-skills'
$junctionMissing = Join-Path $child 'junction-missing'
$null = New-Item -ItemType Junction -Path $junction -Target $child
try {
    if (-not (Test-Path -LiteralPath (Join-Path $junction 'hello.md'))) {
        throw 'The junction does not resolve to the source skill directory.'
    }
    Assert-Rejected -Destination (Join-Path $junction 'junction-missing\out.zip') -Missing $junctionMissing -Reason 'must be outside source directory'
    Write-Output 'The junction path was rejected without creating its missing directory.'
} finally {
    & cmd.exe /d /c rmdir $junction
    if ($LASTEXITCODE -ne 0) {
        throw "Could not remove scratch junction $junction."
    }
}

$share = 'weaft-zip-' + [Guid]::NewGuid().ToString('N')
$identity = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$shareCreated = $false
try {
    if ((Get-Service -Name LanmanServer).Status -ne 'Running') {
        Start-Service -Name LanmanServer
    }
    New-SmbShare -Name $share -Path $child -FullAccess $identity -Temporary -CachingMode None | Out-Null
    $shareCreated = $true
    $unc = "\\localhost\$share"
    $control = Join-Path $unc 'hello.md'
    if (-not (Test-Path -LiteralPath $control)) {
        throw 'The loopback share is unreadable. This runner cannot qualify the UNC route.'
    }
    if ((Get-Content -LiteralPath $control -Raw) -cne (Get-Content -LiteralPath (Join-Path $child 'hello.md') -Raw)) {
        throw 'The loopback share is not exposing the expected source directory.'
    }
    $shareMissing = Join-Path $child 'share-missing'
    Assert-Rejected -Destination (Join-Path $unc 'share-missing\out.zip') -Missing $shareMissing -Reason 'across Windows shares'
    Write-Output 'The drive/UNC path was rejected without creating its missing directory.'
} finally {
    if ($shareCreated) {
        Remove-SmbShare -Name $share -Force
    }
}
