param([string]$Configuration = 'release')
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$project = Join-Path $root 'freektweak-android'

# libXray is downloaded from the official XTLS release instead of being committed.
# v26.11.9 zip SHA256: 1b1aa12124a7112af983a6cea74c77f27aadc6b650acf3c5a57019619ba9fa48
$aar = Join-Path $project 'app\libs\libXray.aar'
if (!(Test-Path $aar)) {
    $zipUrl = 'https://github.com/XTLS/libXray/releases/download/v26.11.9/libxray-android.zip'
    $zipHash = '1b1aa12124a7112af983a6cea74c77f27aadc6b650acf3c5a57019619ba9fa48'
    $cache = Join-Path $project '.cache\libxray'
    $zip = Join-Path $cache 'libxray-android.zip'
    New-Item -ItemType Directory -Force $cache, (Split-Path $aar) | Out-Null
    if (!(Test-Path $zip)) {
        Write-Host 'Downloading official libXray Android release...'
        Invoke-WebRequest -UseBasicParsing -Uri $zipUrl -OutFile $zip
    }
    if ((Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant() -ne $zipHash) {
        throw 'libXray download hash mismatch; refusing to use it'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entry = $archive.GetEntry('libxray-android/libXray.aar')
        if (!$entry) { throw 'libXray.aar not found in release archive' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $aar, $true)
    } finally { $archive.Dispose() }
}

# Android NDK's ndk-build runs on GNU make, which can not stat paths with
# spaces - the build fails with a misleading "APP_BUILD_SCRIPT points to an
# unknown file" when the project lives under e.g. "Windows Firewall".
# Junctions do not help because Gradle canonicalizes paths back to the real
# one; a subst drive letter is not a symlink and survives canonicalization,
# so the build runs through a temporary virtual drive without spaces.
$buildRoot = $project
$substLetter = ''
if ($project.Contains(' ')) {
    foreach ($candidate in 'Z','Y','X','W','V','U','T','S','R','Q','P','N','M','L','K','J','I','H','G','F','E','D','B') {
        if (!(Test-Path ($candidate + ':\'))) { $substLetter = $candidate; break }
    }
    if (!$substLetter) { throw 'no free drive letter for subst workaround' }
    subst ($substLetter + ':') "$project" | Out-Null
    if (!(Test-Path ($substLetter + ':\app'))) { throw 'subst drive mapping failed' }
    $buildRoot = $substLetter + ':\'
    Write-Host "Path contains spaces - building through subst drive ${substLetter}:"

}

Push-Location $buildRoot
try {
    $sdk = $env:ANDROID_HOME
    if (!$sdk) { $sdk = $env:ANDROID_SDK_ROOT }
    if (!$sdk) { $sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
    if (!(Test-Path $sdk)) { throw "Android SDK not found. Set ANDROID_HOME. Checked: $sdk" }
    [IO.File]::WriteAllText((Join-Path $project 'local.properties'), 'sdk.dir=' + ($sdk -replace '\\','/') + "`n", [Text.UTF8Encoding]::new($false))

    $javaHome = $env:JAVA_HOME
    if (!$javaHome -or !(Test-Path (Join-Path $javaHome 'bin\java.exe'))) {
        $candidate = 'C:\Program Files\Android\Android Studio\jbr'
        if (Test-Path (Join-Path $candidate 'bin\java.exe')) { $javaHome = $candidate }
    }
    if (!$javaHome) { throw 'JDK not found. Install Android Studio/JDK or set JAVA_HOME.' }
    $env:JAVA_HOME = $javaHome

    $ndkHome = Join-Path $sdk 'ndk'
    if (!(Test-Path $ndkHome) -or !(Get-ChildItem $ndkHome -Directory -ErrorAction SilentlyContinue)) {
        throw "Android NDK not found in $ndkHome. Install it with SDK Manager."
    }

    if (!(Test-Path 'gradle\wrapper\gradle-wrapper.jar') -or ((Get-Item 'gradle\wrapper\gradle-wrapper.jar').Length -lt 10000)) {
        throw 'Gradle wrapper is missing or damaged.'
    }

    if ($Configuration -eq 'release') {
        $keyDir = Join-Path $project '.keystore'
        $keyFile = Join-Path $keyDir 'local-release.jks'
        if (!(Test-Path $keyFile)) {
            New-Item -ItemType Directory -Force $keyDir | Out-Null
            $storePass = if ($env:FREEKTWEAK_STORE_PASSWORD) { $env:FREEKTWEAK_STORE_PASSWORD } else { 'freektweak-local' }
            $keyPass = if ($env:FREEKTWEAK_KEY_PASSWORD) { $env:FREEKTWEAK_KEY_PASSWORD } else { $storePass }
            $keyAlias = if ($env:FREEKTWEAK_KEY_ALIAS) { $env:FREEKTWEAK_KEY_ALIAS } else { 'freektweak' }
            & (Join-Path $javaHome 'bin\keytool.exe') -genkeypair -v -keystore $keyFile -storepass $storePass -keypass $keyPass -alias $keyAlias -keyalg RSA -keysize 3072 -validity 10000 -dname 'CN=FreekTweak Local Release,O=FreekTweak,C=RU' | Out-Host
            if ($LASTEXITCODE -ne 0) { throw 'Could not create local release keystore' }
        }
    }

    $task = if ($Configuration -eq 'debug') { 'assembleDebug' } else { 'assembleRelease' }
    & .\gradlew.bat --no-daemon $task
    if ($LASTEXITCODE -ne 0) { throw "Gradle task $task failed" }

    $dist = Join-Path $project 'dist'
    New-Item -ItemType Directory -Force $dist | Out-Null
    $apkDir = if ($Configuration -eq 'debug') { 'app\build\outputs\apk\debug\*.apk' } else { 'app\build\outputs\apk\release\*.apk' }
    Copy-Item $apkDir $dist -Force -ErrorAction SilentlyContinue
    Write-Host "APK files copied to $dist"
} finally {
    Pop-Location
    if ($substLetter) { subst ($substLetter + ':') /d 2>$null | Out-Null }
}
