<#
.SYNOPSIS
    為 HereOn Android 產生 Google Play 上傳金鑰庫 (Upload Keystore) 與上傳憑證 (PEM)。
.DESCRIPTION
    產出檔案位於 mobile\android\keystore\hereon-upload.jks 與 upload_certificate.pem（皆已列入 .gitignore，切勿提交至 Git）。
    執行後會顯示 SHA-256 指紋與可供設定為 GitHub Secret ANDROID_KEYSTORE_BASE64 的轉換指令。
#>
param(
    [string]$KeystorePath = "mobile\android\keystore\hereon-upload.jks",
    [string]$CertPemPath = "mobile\android\keystore\upload_certificate.pem",
    [string]$Alias = "hereon-upload",
    [string]$StorePassword = "",
    [string]$KeyPassword = "",
    [string]$DName = "CN=HereOn, OU=Mobile, O=HereOn Project, L=Taipei, ST=Taiwan, C=TW",
    [int]$ValidityDays = 10000
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RepoRoot

function Find-Keytool {
    $candidates = @()
    if ($env:JAVA_HOME) {
        $candidates += (Join-Path $env:JAVA_HOME "bin\keytool.exe")
    }
    $candidates += (Join-Path $env:LOCALAPPDATA "Programs\TemurinJDK17\bin\keytool.exe")
    $cmd = Get-Command keytool -ErrorAction SilentlyContinue
    if ($cmd) {
        $candidates += $cmd.Source
    }
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) {
            return $c
        }
    }
    throw "找不到 keytool，請確認已安裝 JDK 17 並設定 JAVA_HOME。"
}

$keytool = Find-Keytool
Write-Host "[HereOn] 使用 keytool: $keytool" -ForegroundColor Cyan

$fullKeystorePath = if ([System.IO.Path]::IsPathRooted($KeystorePath)) { $KeystorePath } else { Join-Path $RepoRoot $KeystorePath }
$fullCertPath = if ([System.IO.Path]::IsPathRooted($CertPemPath)) { $CertPemPath } else { Join-Path $RepoRoot $CertPemPath }
$keystoreDir = Split-Path -Parent $fullKeystorePath
if (-not (Test-Path $keystoreDir)) {
    New-Item -ItemType Directory -Path $keystoreDir -Force | Out-Null
}

if (Test-Path $fullKeystorePath) {
    throw "金鑰庫已存在：$fullKeystorePath。為避免覆蓋現有正式上傳金鑰，請先手動備份或指定其他路徑。"
}

if (-not $StorePassword) {
    $sec = Read-Host "請輸入金鑰庫密碼 (Store Password，建議至少 12 字元)" -AsSecureString
    $StorePassword = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
}
if (-not $KeyPassword) {
    $KeyPassword = $StorePassword
}
if ($StorePassword.Length -lt 6) {
    throw "密碼長度至少需要 6 個字元。"
}

& $keytool -genkeypair `
    -v `
    -keystore $fullKeystorePath `
    -alias $Alias `
    -keyalg RSA `
    -keysize 2048 `
    -validity $ValidityDays `
    -storetype PKCS12 `
    -storepass $StorePassword `
    -keypass $KeyPassword `
    -dname $DName

if ($LASTEXITCODE -ne 0) {
    throw "keytool 產生金鑰失敗 (exit=$LASTEXITCODE)"
}

& $keytool -export -rfc `
    -keystore $fullKeystorePath `
    -alias $Alias `
    -storepass $StorePassword `
    -file $fullCertPath

if ($LASTEXITCODE -ne 0) {
    throw "匯出 PEM 憑證失敗 (exit=$LASTEXITCODE)"
}

Write-Host "`n[OK] 上傳金鑰庫與憑證已產生：" -ForegroundColor Green
Write-Host "  Keystore : $fullKeystorePath"
Write-Host "  PEM 憑證 : $fullCertPath"

Write-Host "`n[指紋資訊] 請核對以下 SHA-256：" -ForegroundColor Cyan
& $keytool -list -v -keystore $fullKeystorePath -alias $Alias -storepass $StorePassword | Select-String -Pattern "SHA1:|SHA256:"

$propsPath = Join-Path $RepoRoot "mobile\android\keystore.properties"
Write-Host "`n[本機打包設定提示] 若需於本機直接編譯 Release，可建立 $propsPath（已列入 .gitignore）：" -ForegroundColor Yellow
Write-Host "storeFile=$fullKeystorePath"
Write-Host "storePassword=<你的密碼>"
Write-Host "keyAlias=$Alias"
Write-Host "keyPassword=<你的密碼>"

Write-Host "`n[GitHub Actions Secret 轉換指令]" -ForegroundColor Yellow
Write-Host "[Convert]::ToBase64String([IO.File]::ReadAllBytes('$fullKeystorePath')) | Set-Clipboard"
Write-Host "將剪貼簿內容貼至 GitHub Secret: ANDROID_KEYSTORE_BASE64"
