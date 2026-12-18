param(
    [string]$ReleaseDirectory,
    [string]$Target,
    [string]$OutDir,
    [switch]$Build,
    [ValidateSet('release', 'debug')]
    [string]$Profile = 'release',
    [ValidateSet('', 'zip', 'tar.gz')]
    [string]$Format = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not (Get-Command node -CommandType Application -ErrorAction SilentlyContinue)) {
    throw 'Node.js is required to package Popper CPUI.'
}

$scriptPath = Join-Path $PSScriptRoot '../../../scripts/package-cpui-portable.mjs'
$arguments = @('--profile', $Profile)
if ($ReleaseDirectory) { $arguments += @('--release-dir', $ReleaseDirectory) }
if ($Target) { $arguments += @('--target', $Target) }
if ($OutDir) { $arguments += @('--out-dir', $OutDir) }
if ($Format) { $arguments += @('--format', $Format) }
if ($Build) { $arguments += '--build' }

& node $scriptPath @arguments
exit $LASTEXITCODE
