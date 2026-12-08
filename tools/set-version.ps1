param([Parameter(Mandatory=$true)][string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') { throw "Version must be semver X.Y.Z: $Version" }
$major=[int]$Matches[1]; $minor=[int]$Matches[2]; $patch=[int]$Matches[3]
if ($minor -gt 99 -or $patch -gt 99) { throw 'minor/patch for versionCode must be 0..99' }
$versionCode = $major * 10000 + $minor * 100 + $patch
$root = Resolve-Path (Join-Path $PSScriptRoot '..')

function Replace-First([string]$Path, [string]$Pattern, [string]$Replacement) {
    if (!(Test-Path $Path)) { return }
    $text = [IO.File]::ReadAllText($Path)
    $rx = New-Object Text.RegularExpressions.Regex($Pattern)
    $text = $rx.Replace($text, $Replacement, 1)
    [IO.File]::WriteAllText($Path, $text, [Text.UTF8Encoding]::new($false))
}

Replace-First (Join-Path $root 'src-tauri/Cargo.toml') '(?m)^version\s*=\s*"[^"]+"' "version = `"$Version`""
Replace-First (Join-Path $root 'src-tauri/tauri.conf.json') '"version"\s*:\s*"[^"]+"' "`"version`": `"$Version`""
Replace-First (Join-Path $root 'freektweak-mac/src-tauri/Cargo.toml') '(?m)^version\s*=\s*"[^"]+"' "version = `"$Version`""
Replace-First (Join-Path $root 'freektweak-mac/src-tauri/tauri.conf.json') '"version"\s*:\s*"[^"]+"' "`"version`": `"$Version`""

$vp = Join-Path $root 'freektweak-android/version.properties'
[IO.File]::WriteAllText($vp, "versionName=$Version`nversionCode=$versionCode`n", [Text.UTF8Encoding]::new($false))
Write-Host "Version set: $Version (Android versionCode $versionCode)"
