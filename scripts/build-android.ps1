# Hereon 獨立 Android APK 本機一鍵建置腳本（Windows PowerShell）
# 需求條件：JDK 17+（javac）、Android SDK + NDK、Rust aarch64-linux-android 目標與 cargo-ndk

$Root = Split-Path -Parent $PSScriptRoot

# 從使用者層級環境變數補充載入工具路徑，讓新開或背景 Shell 都能直接找到工具
foreach ($varName in @('JAVA_HOME', 'ANDROID_HOME', 'ANDROID_SDK_ROOT', 'ANDROID_NDK_HOME')) {
    $curVal = [Environment]::GetEnvironmentVariable($varName, 'Process')
    $usrVal = [Environment]::GetEnvironmentVariable($varName, 'User')
    if (-not $curVal -and $usrVal) {
        [Environment]::SetEnvironmentVariable($varName, $usrVal, 'Process')
    }
}
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($userPath) {
    $env:Path = "$userPath;$env:Path"
}

if (-not $env:ANDROID_HOME) {
    $defaultSdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
    if (Test-Path $defaultSdk) {
        $env:ANDROID_HOME = $defaultSdk
        $env:ANDROID_SDK_ROOT = $defaultSdk
    }
}
if (-not $env:ANDROID_NDK_HOME -and $env:ANDROID_HOME) {
    $ndkParent = Join-Path $env:ANDROID_HOME 'ndk'
    $foundNdk = Get-ChildItem $ndkParent -Directory -ErrorAction SilentlyContinue | Where-Object {
        Test-Path (Join-Path $_.FullName 'source.properties')
    } | Sort-Object Name -Descending | Select-Object -First 1
    if ($foundNdk) {
        $env:ANDROID_NDK_HOME = $foundNdk.FullName
    }
}

Write-Host "=== 1. 檢查必要建置工具 ===" -ForegroundColor Cyan
$missing = @()
if (-not (Get-Command javac -ErrorAction SilentlyContinue)) { $missing += "JDK 17+ (javac)" }
if (-not (Get-Command cargo-ndk -ErrorAction SilentlyContinue)) { $missing += "cargo-ndk (請執行 cargo install cargo-ndk)" }
if (-not (Get-Command gradle -ErrorAction SilentlyContinue) -and -not (Test-Path "$Root\mobile\android\gradlew.bat")) {
    $missing += "Gradle 8.x (或於 mobile\android 產生 gradlew)"
}
if (-not $env:ANDROID_NDK_HOME -or -not (Test-Path $env:ANDROID_NDK_HOME)) {
    $missing += "Android NDK (ANDROID_NDK_HOME)"
}

if ($missing.Count -gt 0) {
    Write-Host "本機缺少以下 Android 打包相依工具：" -ForegroundColor Yellow
    $missing | ForEach-Object { Write-Host "  - $_" -ForegroundColor Yellow }
    Write-Host ""
    Write-Host "提示：您也可以直接推送程式碼至 GitHub，由 .github/workflows/release.yml 的 build-android-apk 自動產出 APK 下載安裝！" -ForegroundColor Green
    exit 1
}

Write-Host "=== 2. 建置響應式 PWA 前端（嵌入 Android 原生核心） ===" -ForegroundColor Cyan
Push-Location (Join-Path $Root "web")
if (-not (Test-Path "node_modules")) {
    npm install
    if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
}
npx tsc --noEmit
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
npm run build
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "=== 3. 使用 cargo-ndk 編譯 arm64-v8a libhereon_android.so ===" -ForegroundColor Cyan
if ($env:SSL_CERT_FILE) {
    $env:CARGO_HTTP_CAINFO = $env:SSL_CERT_FILE
    $env:CARGO_HTTP_CHECK_REVOKE = "false"
}
$installedTargets = rustup target list --installed
if (-not ($installedTargets -contains "aarch64-linux-android")) {
    rustup target add aarch64-linux-android
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$jniDir = Join-Path $Root "mobile\android\app\src\main\jniLibs"
New-Item -ItemType Directory -Force -Path $jniDir | Out-Null

Push-Location $Root
cargo ndk -t arm64-v8a --platform 24 -o $jniDir build --release -p hereon-android
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "=== 4. 使用 Gradle 打包獨立 Android APK ===" -ForegroundColor Cyan
$androidDir = Join-Path $Root "mobile\android"
$sdkEscaped = $env:ANDROID_HOME -replace '\\', '\\'
[System.IO.File]::WriteAllText(
    (Join-Path $androidDir "local.properties"),
    "sdk.dir=$sdkEscaped`r`n",
    [System.Text.Encoding]::ASCII
)

$hasReleaseSigning = $false
if (
    $env:HEREON_KEYSTORE_PATH -and
    (Test-Path $env:HEREON_KEYSTORE_PATH) -and
    $env:HEREON_KEYSTORE_PASSWORD -and
    $env:HEREON_KEY_ALIAS -and
    $env:HEREON_KEY_PASSWORD
) {
    $hasReleaseSigning = $true
}

$gradleTask = if ($hasReleaseSigning) { "assembleRelease" } else { "assembleDebug" }
if ($hasReleaseSigning) {
    Write-Host "已偵測正式簽章 Keystore，將執行 assembleRelease 建置正式版 APK。" -ForegroundColor Green
} else {
    Write-Host "未設定 HEREON_KEYSTORE_* 環境變數，安全回退執行 assembleDebug 建置測試 APK。" -ForegroundColor Yellow
}

# 若本機處於代理憑證攔截環境（SSL_CERT_FILE / HTTPS_PROXY），動態建立暫存 JKS truststore 供 Gradle 使用
$tempTrustStore = $null
$gradleArgs = @($gradleTask, "--no-daemon")
if ($env:SSL_CERT_FILE -and (Test-Path $env:SSL_CERT_FILE)) {
    $cacertsPath = Join-Path $env:JAVA_HOME "lib\security\cacerts"
    if (Test-Path $cacertsPath) {
        $tempTrustStore = Join-Path $env:TEMP ("hereon-gradle-trust-" + [guid]::NewGuid().ToString("N").Substring(0, 8) + ".jks")
        Copy-Item -Path $cacertsPath -Destination $tempTrustStore -Force
        & (Join-Path $env:JAVA_HOME "bin\keytool.exe") -importcert -noprompt -trustcacerts `
            -alias "hereon-proxy-ca" -file $env:SSL_CERT_FILE `
            -keystore $tempTrustStore -storepass "changeit" | Out-Null
        $gradleArgs += "-Djavax.net.ssl.trustStore=$tempTrustStore"
        $gradleArgs += "-Djavax.net.ssl.trustStorePassword=changeit"
    }
}
foreach ($proxyVar in @($env:HTTPS_PROXY, $env:HTTP_PROXY)) {
    if ($proxyVar) {
        try {
            $u = [Uri]$proxyVar
            $gradleArgs += "-Dhttp.proxyHost=$($u.Host)"
            $gradleArgs += "-Dhttp.proxyPort=$($u.Port)"
            $gradleArgs += "-Dhttps.proxyHost=$($u.Host)"
            $gradleArgs += "-Dhttps.proxyPort=$($u.Port)"
            break
        } catch {}
    }
}

Push-Location $androidDir
try {
    if (Test-Path ".\gradlew.bat") {
        & .\gradlew.bat @gradleArgs
    } else {
        & gradle @gradleArgs
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
finally {
    Pop-Location
    if ($tempTrustStore -and (Test-Path $tempTrustStore)) {
        Remove-Item -Path $tempTrustStore -Force -ErrorAction SilentlyContinue
    }
}

$apkPath = if ($hasReleaseSigning) {
    Join-Path $Root "mobile\android\app\build\outputs\apk\release\app-release.apk"
} else {
    Join-Path $Root "mobile\android\app\build\outputs\apk\debug\app-debug.apk"
}
if (-not (Test-Path $apkPath)) {
    Write-Host "找不到建置產出：$apkPath" -ForegroundColor Red
    exit 1
}

$distDir = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null
$finalApk = Join-Path $distDir "Hereon-android-arm64.apk"
Copy-Item -Path $apkPath -Destination $finalApk -Force

Write-Host "Android 獨立 App 建置成功：$finalApk" -ForegroundColor Green
