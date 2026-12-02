# Builds the PhoneSpeaketh Android player into build\PhoneSpeaketh.apk without Gradle.
# Needs a JDK (JAVA_HOME) and the Android SDK (ANDROID_HOME, or C:\Users\<you>\Tools\android-sdk)
# with platforms;android-36 and build-tools;36.1.0.
#
# Signing: by default uses debug.keystore (created on first run). For builds you publish, set
#   PHONESPEAKETH_KEYSTORE       path to your release keystore
#   PHONESPEAKETH_KEYSTORE_PASS  its password
# so every release is signed with the same key (Android only installs updates signed with the same key).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$sdk = $env:ANDROID_HOME
if (-not $sdk) { $sdk = $env:ANDROID_SDK_ROOT }
if (-not $sdk) { $sdk = Join-Path $env:USERPROFILE 'Tools\android-sdk' }
$bt = Join-Path $sdk 'build-tools\36.1.0'
$androidJar = Join-Path $sdk 'platforms\android-36\android.jar'
$java = $env:JAVA_HOME
if (-not $java) { $java = Join-Path $env:USERPROFILE 'Tools\jdk-21.0.12.1+1' }
$env:JAVA_HOME = $java
$jbin = Join-Path $java 'bin'
foreach ($p in @($bt, $androidJar, $jbin)) { if (-not (Test-Path $p)) { throw "Missing: $p" } }

# The app version comes from Cargo.toml so the desktop and Android apps always match.
# The Android version code must grow with each release, or phones refuse the update.
$cargo = Get-Content (Join-Path $PSScriptRoot '..\Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"') { throw 'No version in Cargo.toml' }
$version = "$($Matches[1]).$($Matches[2]).$($Matches[3])"
$versionCode = [int]$Matches[1] * 10000 + [int]$Matches[2] * 100 + [int]$Matches[3]
$protocol = Get-Content (Join-Path $PSScriptRoot 'src\com\phonespeaketh\player\Protocol.java') -Raw
if (-not $protocol.Contains("VERSION = `"$version`"")) {
    throw "VERSION in Protocol.java does not match the Cargo.toml version ($version)"
}

$out = Join-Path $PSScriptRoot 'build'
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force "$out\gen", "$out\classes", "$out\dex" | Out-Null

function Run($exe, [string[]]$argv) {
    & $exe @argv
    if ($LASTEXITCODE -ne 0) { throw "$exe failed ($LASTEXITCODE)" }
}

Write-Host "1/6 resources (v$version, code $versionCode)"
Run "$bt\aapt2.exe" @('compile', '--dir', 'res', '-o', "$out\res.zip")
Run "$bt\aapt2.exe" @('link', '-I', $androidJar, '--manifest', 'AndroidManifest.xml', '--java', "$out\gen",
    '--min-sdk-version', '26', '--target-sdk-version', '36', '--version-code', "$versionCode", '--version-name', $version,
    '-o', "$out\base.apk", "$out\res.zip")

Write-Host '2/6 java'
$sources = @(Get-ChildItem -Recurse -Filter *.java src, "$out\gen" | ForEach-Object FullName)
Run "$jbin\javac.exe" (@('-nowarn', '-Xlint:-options', '-encoding', 'UTF-8', '-source', '8', '-target', '8',
    '-bootclasspath', "$androidJar;$bt\core-lambda-stubs.jar", '-d', "$out\classes") + $sources)

Write-Host '3/6 dex'
$classes = @(Get-ChildItem -Recurse -Filter *.class "$out\classes" | ForEach-Object FullName)
Run "$bt\d8.bat" (@('--release', '--min-api', '26', '--lib', $androidJar, '--output', "$out\dex") + $classes)

Write-Host '4/6 package'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open("$out\base.apk", 'Update')
[System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, "$out\dex\classes.dex", 'classes.dex') | Out-Null
$zip.Dispose()
Run "$bt\zipalign.exe" @('-p', '-f', '4', "$out\base.apk", "$out\aligned.apk")

Write-Host '5/6 key'
if ($env:PHONESPEAKETH_KEYSTORE) {
    $ks = $env:PHONESPEAKETH_KEYSTORE
    if (-not (Test-Path $ks)) { throw "Missing keystore: $ks" }
    if (-not $env:PHONESPEAKETH_KEYSTORE_PASS) { throw 'PHONESPEAKETH_KEYSTORE_PASS is not set' }
    $pass = 'env:PHONESPEAKETH_KEYSTORE_PASS'
    Write-Host "    release key: $ks"
} else {
    $ks = Join-Path $PSScriptRoot 'debug.keystore'
    $pass = 'pass:android'
    if (-not (Test-Path $ks)) {
        Run "$jbin\keytool.exe" @('-genkeypair', '-keystore', $ks, '-storepass', 'android', '-keypass', 'android',
            '-alias', 'phonespeaketh', '-keyalg', 'RSA', '-keysize', '2048', '-validity', '10000',
            '-dname', 'CN=PhoneSpeaketh')
    }
    Write-Host '    debug key (set PHONESPEAKETH_KEYSTORE for builds you publish)'
}

Write-Host '6/6 sign'
Run "$bt\apksigner.bat" @('sign', '--ks', $ks, '--ks-pass', $pass, '--key-pass', $pass,
    '--out', "$out\PhoneSpeaketh.apk", "$out\aligned.apk")
Run "$bt\apksigner.bat" @('verify', "$out\PhoneSpeaketh.apk")
Write-Host "Built $out\PhoneSpeaketh.apk v$version ($([math]::Round((Get-Item "$out\PhoneSpeaketh.apk").Length / 1KB)) KB)"
