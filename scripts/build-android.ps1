<#
.SYNOPSIS
    建置 HereOn Android APK (direct) 與 Google Play AAB (play)，並驗證 16 KB 頁對齊。
.PARAMETER Flavor
    發布渠道：direct | play | both（預設 direct）
.PARAMETER Format
    封裝格式：apk | aab | both（預設 apk）
.PARAMETER BuildType
    建置類型：auto | debug | release（auto 會在偵測到簽章設定時採用 release，否則為 debug）
.PARAMETER SkipWebBuild
    略過 web/dist 前端建置
.PARAMETER SkipRustBuild
    略過 Rust JNI libhereon_android.so 編譯（沿用現有 jniLibs）
#>
param(
    [ValidateSet("direct", "play", "both")]
    [string]$Flavor = "direct",
    [ValidateSet("apk", "aab", "both")]
    [string]$Format = "apk",
    [ValidateSet("auto", "debug", "release")]
    [string]$BuildType = "auto",
    [switch]$SkipWebBuild,
    [switch]$SkipRustBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RepoRoot

# 從使用者層級環境變數補充載入工具路徑，讓新開或背景 Shell 都能直接找到工具
foreach ($varName in @("JAVA_HOME", "ANDROID_HOME", "ANDROID_SDK_ROOT", "ANDROID_NDK_HOME")) {
    $curVal = [Environment]::GetEnvironmentVariable($varName, "Process")
    $usrVal = [Environment]::GetEnvironmentVariable($varName, "User")
    if (-not $curVal -and $usrVal) {
        [Environment]::SetEnvironmentVariable($varName, $usrVal, "Process")
    }
}
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath) {
    $env:Path = "$userPath;$env:Path"
}

function Ensure-Jdk17 {
    $candidates = @(
        $env:JAVA_HOME,
        (Join-Path $env:LOCALAPPDATA "Programs\TemurinJDK17"),
        "C:\Program Files\Eclipse Adoptium\jdk-17"
    ) | Where-Object { $_ -and (Test-Path (Join-Path $_ "bin\java.exe")) }

    if ($candidates.Count -eq 0) {
        throw "找不到 JDK 17，請安裝 Temurin JDK 17 並設定 JAVA_HOME。"
    }
    $env:JAVA_HOME = $candidates[0]
    $env:PATH = (Join-Path $env:JAVA_HOME "bin") + ";" + $env:PATH
    Write-Host "[HereOn] JAVA_HOME=$($env:JAVA_HOME)" -ForegroundColor Cyan
}

function Ensure-AndroidSdk {
    if (-not $env:ANDROID_HOME) {
        $defaultSdk = Join-Path $env:LOCALAPPDATA "Android\Sdk"
        if (Test-Path $defaultSdk) {
            $env:ANDROID_HOME = $defaultSdk
            $env:ANDROID_SDK_ROOT = $defaultSdk
        }
    }
    if (-not $env:ANDROID_HOME -or -not (Test-Path $env:ANDROID_HOME)) {
        throw "找不到 Android SDK，請設定 ANDROID_HOME。"
    }
    if (-not $env:ANDROID_NDK_HOME) {
        $ndkDir = Join-Path $env:ANDROID_HOME "ndk"
        if (Test-Path $ndkDir) {
            $latestNdk = Get-ChildItem $ndkDir -Directory | Where-Object {
                Test-Path (Join-Path $_.FullName "source.properties")
            } | Sort-Object Name -Descending | Select-Object -First 1
            if ($latestNdk) {
                $env:ANDROID_NDK_HOME = $latestNdk.FullName
            }
        }
    }
    Write-Host "[HereOn] ANDROID_HOME=$($env:ANDROID_HOME)" -ForegroundColor Cyan
}

function Test-Elf16KbAlignment([string]$SoPath) {
    if (-not (Test-Path $SoPath)) {
        throw "找不到原生函式庫：$SoPath"
    }
    $bytes = [System.IO.File]::ReadAllBytes($SoPath)
    if ($bytes.Length -lt 64 -or $bytes[0] -ne 0x7F -or $bytes[1] -ne 0x45 -or $bytes[2] -ne 0x4C -or $bytes[3] -ne 0x46) {
        throw "$SoPath 不是有效的 ELF 檔案"
    }
    if ($bytes[4] -ne 2) {
        throw "$SoPath 不是 64-bit ELF (EI_CLASS=$($bytes[4]))"
    }
    $e_phoff = [BitConverter]::ToUInt64($bytes, 32)
    $e_phentsize = [BitConverter]::ToUInt16($bytes, 54)
    $e_phnum = [BitConverter]::ToUInt16($bytes, 56)
    $minLoadAlign = [UInt64]::MaxValue
    $loadCount = 0
    for ($i = 0; $i -lt $e_phnum; $i++) {
        $off = [int]($e_phoff + ($i * $e_phentsize))
        $p_type = [BitConverter]::ToUInt32($bytes, $off)
        if ($p_type -eq 1) {
            $p_align = [BitConverter]::ToUInt64($bytes, $off + 48)
            if ($p_align -lt $minLoadAlign) {
                $minLoadAlign = $p_align
            }
            $loadCount += 1
        }
    }
    if ($loadCount -eq 0 -or $minLoadAlign -lt 16384) {
        throw "$SoPath 的 ELF PT_LOAD 對齊為 $minLoadAlign bytes，未達 Google Play 16 KB (16384) 規範。"
    }
    Write-Host "[OK] 16 KB ELF 對齊驗證通過：$SoPath (min PT_LOAD p_align=$minLoadAlign)" -ForegroundColor Green
}

Ensure-Jdk17
Ensure-AndroidSdk

$hasSigningEnv = ($env:HEREON_KEYSTORE_PATH -and (Test-Path $env:HEREON_KEYSTORE_PATH) -and $env:HEREON_KEYSTORE_PASSWORD -and $env:HEREON_KEY_ALIAS -and $env:HEREON_KEY_PASSWORD)
$hasKeystoreProps = Test-Path (Join-Path $RepoRoot "mobile\android\keystore.properties")
$resolvedBuildType = $BuildType
if ($resolvedBuildType -eq "auto") {
    $resolvedBuildType = if ($hasSigningEnv -or $hasKeystoreProps) { "release" } else { "debug" }
}
if ($resolvedBuildType -eq "release" -and -not ($hasSigningEnv -or $hasKeystoreProps)) {
    throw "選擇 release 建置但找不到簽章憑證，請設定 HEREON_KEYSTORE_* 環境變數或建立 mobile\android\keystore.properties。"
}

if (-not $SkipWebBuild) {
    Write-Host "[HereOn] 1/3 建置前端 PWA (web/dist)..." -ForegroundColor Cyan
    Push-Location (Join-Path $RepoRoot "web")
    try {
        npm run build
        if ($LASTEXITCODE -ne 0) { throw "前端建置失敗" }
    } finally {
        Pop-Location
    }
}

if (-not $SkipRustBuild) {
    Write-Host "[HereOn] 2/3 使用 16 KB 頁對齊參數編譯 Rust JNI (arm64-v8a)..." -ForegroundColor Cyan
    $prevRustFlags = $env:RUSTFLAGS
    $env:RUSTFLAGS = if ($prevRustFlags) { "$prevRustFlags -C link-arg=-Wl,-z,max-page-size=16384" } else { "-C link-arg=-Wl,-z,max-page-size=16384" }
    try {
        cargo ndk -t arm64-v8a --platform 24 -o mobile/android/app/src/main/jniLibs build --release -p hereon-android
        if ($LASTEXITCODE -ne 0) { throw "cargo-ndk 編譯失敗" }
    } finally {
        $env:RUSTFLAGS = $prevRustFlags
    }
}

$soFile = Join-Path $RepoRoot "mobile\android\app\src\main\jniLibs\arm64-v8a\libhereon_android.so"
Test-Elf16KbAlignment -SoPath $soFile

$flavorsToBuild = if ($Flavor -eq "both") { @("direct", "play") } else { @($Flavor) }
$formatsToBuild = if ($Format -eq "both") { @("apk", "aab") } else { @($Format) }
$capType = (Get-Culture).TextInfo.ToTitleCase($resolvedBuildType)

$distDir = Join-Path $RepoRoot "dist"
if (-not (Test-Path $distDir)) {
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
}

# 若本機處於代理憑證攔截環境（SSL_CERT_FILE / HTTPS_PROXY），動態建立暫存 JKS truststore 供 Gradle 使用
$tempTrustStore = $null
$extraGradleArgs = @("--no-daemon")
if ($env:SSL_CERT_FILE -and (Test-Path $env:SSL_CERT_FILE)) {
    $cacertsPath = Join-Path $env:JAVA_HOME "lib\security\cacerts"
    if (Test-Path $cacertsPath) {
        $tempTrustStore = Join-Path $env:TEMP ("hereon-gradle-trust-" + [guid]::NewGuid().ToString("N").Substring(0, 8) + ".jks")
        Copy-Item -Path $cacertsPath -Destination $tempTrustStore -Force
        & (Join-Path $env:JAVA_HOME "bin\keytool.exe") -importcert -noprompt -trustcacerts `
            -alias "hereon-proxy-ca" -file $env:SSL_CERT_FILE `
            -keystore $tempTrustStore -storepass "changeit" | Out-Null
        $extraGradleArgs += "-Djavax.net.ssl.trustStore=$tempTrustStore"
        $extraGradleArgs += "-Djavax.net.ssl.trustStorePassword=changeit"
    }
}
foreach ($proxyVar in @($env:HTTPS_PROXY, $env:HTTP_PROXY)) {
    if ($proxyVar) {
        try {
            $u = [Uri]$proxyVar
            $extraGradleArgs += "-Dhttp.proxyHost=$($u.Host)"
            $extraGradleArgs += "-Dhttp.proxyPort=$($u.Port)"
            $extraGradleArgs += "-Dhttps.proxyHost=$($u.Host)"
            $extraGradleArgs += "-Dhttps.proxyPort=$($u.Port)"
            break
        } catch {}
    }
}

Write-Host "[HereOn] 3/3 執行 Gradle 封裝 (BuildType=$resolvedBuildType)..." -ForegroundColor Cyan
Push-Location (Join-Path $RepoRoot "mobile\android")
try {
    foreach ($fl in $flavorsToBuild) {
        $capFlavor = (Get-Culture).TextInfo.ToTitleCase($fl)
        foreach ($fmt in $formatsToBuild) {
            if ($fmt -eq "apk") {
                $task = "assemble${capFlavor}${capType}"
                $gradleCmdArgs = @($task) + $extraGradleArgs
                if (Test-Path ".\gradlew.bat") {
                    & .\gradlew.bat @gradleCmdArgs
                } else {
                    & gradle @gradleCmdArgs
                }
                if ($LASTEXITCODE -ne 0) { throw "Gradle $task 失敗" }
                $src = "app\build\outputs\apk\$fl\$resolvedBuildType\app-$fl-$resolvedBuildType.apk"
                $dstName = if ($fl -eq "direct") { "Hereon-android-arm64.apk" } else { "Hereon-$fl-$resolvedBuildType.apk" }
                Copy-Item $src (Join-Path $distDir $dstName) -Force
                Write-Host "[OK] 產出 APK：dist\$dstName" -ForegroundColor Green
            } else {
                $task = "bundle${capFlavor}${capType}"
                $gradleCmdArgs = @($task) + $extraGradleArgs
                if (Test-Path ".\gradlew.bat") {
                    & .\gradlew.bat @gradleCmdArgs
                } else {
                    & gradle @gradleCmdArgs
                }
                if ($LASTEXITCODE -ne 0) { throw "Gradle $task 失敗" }
                $src = "app\build\outputs\bundle\${fl}${capType}\app-$fl-$resolvedBuildType.aab"
                $dstName = "Hereon-$fl-$resolvedBuildType.aab"
                Copy-Item $src (Join-Path $distDir $dstName) -Force
                Write-Host "[OK] 產出 AAB：dist\$dstName" -ForegroundColor Green
            }
        }
    }
} finally {
    Pop-Location
    if ($tempTrustStore -and (Test-Path $tempTrustStore)) {
        Remove-Item -Path $tempTrustStore -Force -ErrorAction SilentlyContinue
    }
}
