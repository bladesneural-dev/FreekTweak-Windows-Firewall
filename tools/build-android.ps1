param([string]$Configuration = 'release')
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$project = Join-Path $root 'freektweak-android'
Push-Location $project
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
}
