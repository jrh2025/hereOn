# Hereon 雙節點本機 P2P 實機驗證啟動腳本（Windows PowerShell）
# 用法：在專案根目錄執行 .\scripts\demo-two-nodes.ps1
# 會同時啟動節點甲（Port 7701）與節點乙（Port 7702），皆使用獨立資料目錄與純直連模式。

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Root "target\release\hereon-node.exe"

if (-not (Test-Path $Exe)) {
    Write-Host "找不到 Release 執行檔，正在編譯前端與 hereon-node..." -ForegroundColor Yellow
    Push-Location (Join-Path $Root "web")
    npm install
    npm run build
    Pop-Location

    $env:CARGO_HTTP_CAINFO = $env:SSL_CERT_FILE
    $env:CARGO_HTTP_CHECK_REVOKE = "false"
    Push-Location $Root
    cargo build --release -p hereon-node
    Pop-Location
}

$DataA = Join-Path $Root "demo-data\node-a"
$DataB = Join-Path $Root "demo-data\node-b"
New-Item -ItemType Directory -Force -Path $DataA | Out-Null
New-Item -ItemType Directory -Force -Path $DataB | Out-Null

Write-Host "正在啟動【節點甲】 -> http://127.0.0.1:7701 (資料目錄: $DataA)" -ForegroundColor Cyan
$ProcA = Start-Process -FilePath $Exe -ArgumentList "--port 7701 --data-dir `"$DataA`" --direct-only" -PassThru

Write-Host "正在啟動【節點乙】 -> http://127.0.0.1:7702 (資料目錄: $DataB)" -ForegroundColor Green
$ProcB = Start-Process -FilePath $Exe -ArgumentList "--port 7702 --data-dir `"$DataB`" --direct-only" -PassThru

Write-Host ""
Write-Host "兩個獨立的 Hereon P2P 節點已啟動！" -ForegroundColor White
Write-Host "測試步驟（類 Facebook 加好友體驗）："
Write-Host "  1. 在兩個瀏覽器視窗分別為節點甲、節點乙建立身分"
Write-Host "  2. 前往「好友」頁，即可在「附近在線的人」直接看到對方（區網自動探索）"
Write-Host "  3. 節點甲點一下「＋ 加為好友」送出邀請，節點乙會立刻收到紅點通知，點「確認接受好友」即可自動建立 P2P 直連！"
Write-Host "  4. 節點甲發佈貼文／照片／影片，節點乙即時自動同步看到"
Write-Host "  5. 關閉節點甲視窗，觀察節點乙在「嚴格即時模式」下立即清空節點甲動態"
Write-Host ""
Write-Host "按 Enter 鍵可同時結束兩個測試節點..." -ForegroundColor Yellow
Read-Host | Out-Null

if (-not $ProcA.HasExited) { Stop-Process -Id $ProcA.Id -Force }
if (-not $ProcB.HasExited) { Stop-Process -Id $ProcB.Id -Force }
Write-Host "已關閉兩個示範節點。"
