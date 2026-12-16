# HereOn（在場）Google Play 上架衝刺與封閉測試工具包

> 當 Google 完成您的身分驗證與聯絡電話驗證後，這份工具包可讓您在 **10 分鐘內完成 Play Console 全部設定並送出封閉測試**，並直接拿來招募及管理 **12 位測試者 × 14 天封閉測試**。

---

## 一、Play Console 解鎖當日 10 分鐘逐欄速查表

收到 `jrh2005@gmail.com` 的「身分驗證已核准」信件後：

1. 先回到 Play Console 完成 **「驗證聯絡電話號碼」**，解除「建立應用程式」鎖定。
2. 點擊 **「建立應用程式」**：
   - **應用程式名稱**：`HereOn（在場）－無伺服器去中心化社群`
   - **預設語言**：`中文（台灣）` (`zh-TW`)
   - **應用程式或遊戲**：`應用程式`
   - **免費或付費**：`免費`

### 1.1 公開網址與本機上傳檔案對照清單

| 欄位項目 | 直接貼上／選擇內容 |
| --- | --- |
| **隱私權政策網址** | `https://jrh2025.github.io/hereOn/privacy-policy.html` |
| **邀請著陸頁（僅供參考／測試）** | `https://jrh2025.github.io/hereOn/invite.html` |
| **官方網站 / 支援網站** | `https://github.com/jrh2025/hereOn` |
| **聯絡電子郵件** | `jrh2005@gmail.com` |
| **應用程式類別** | `社交`（Social） |
| **首版正式簽章 AAB** | `dist/Hereon-play-release.aab` |
| **R8 混淆映射檔（選填上傳）** | `mobile/android/app/build/outputs/mapping/playRelease/mapping.txt` |
| **應用程式圖示（512×512 PNG）** | `mobile/android/play-assets/ic_launcher_512.png` |
| **置頂圖片（1024×500 PNG）** | `mobile/android/play-assets/feature_graphic_1024x500.png` |
| **手機螢幕截圖（5 張 1080×1920）** | `mobile/android/play-assets/screenshots/01_unlock.png` ～ `05_friends_qr.png` |
| **簡短說明 / 完整說明 / 更新日誌** | 見 `mobile/android/fastlane/metadata/android/{zh-TW,en-US,ja-JP,zh-CN}/` |

### 1.2 「應用程式內容（App Content）」必填聲明速查

| 聲明項目 | 建議填答 |
| --- | --- |
| **應用程式存取權（App Access）** | **所有功能皆無存取限制**（附加說明見下方英文範本，免提供帳號密碼） |
| **廣告（Ads）** | **否**，我的應用程式不含廣告 |
| **目標對象（Target Audience）** | **18 歲以上** |
| **新聞 / 政府 / 金融 / 健康應用程式** | 皆選 **否 / 未提供相關功能** |
| **資料安全性（Data Safety）** | **是否收集或分享資料：否（No）**；若系統詢問資料刪除網址，填 `https://jrh2025.github.io/hereOn/privacy-policy.html` 並勾選「不須帳號／本機刪除」 |
| **內容分級（IARC）** | 類別選 **社交網路**；無暴力、血腥、性暗示與賭博；含「使用者互動與數位內容分享」（僅限互加好友） |
| **UGC 社交安全控制** | 支援雙方同意才連線、一鍵封鎖好友、關鍵字靜音規則、拒絕邀請與簽章刪文墓碑 |

#### 給審查員的測試指引（可直接複製貼入 App Access 備註欄）
```text
HereOn is a zero-server, local-first P2P social application. No central login credentials are required.

Quick Review Guide:
1. Launch the app and create any local profile (e.g., nickname + 4+ character passcode).
2. On the home Feed, you will see the "First-Run Onboarding Hub" and the "Interactive Local Demo Feed" (marked as local preview only).
3. Tap "Simulate Alex Offline" on the demo post to test our core "Strict Ephemeral Mode" (posts clear immediately when a peer goes offline) and switch between "For You (Whitebox)" and "Latest" modes.
4. Tap any quick prompt or the compose button to publish a locally signed post.
5. To test live P2P sync across two devices, open HereOn on two devices on the same Wi-Fi and tap the "Friends" tab to connect via Nearby Discovery or QR code.
```

---

## 二、前景服務（`FOREGROUND_SERVICE_DATA_SYNC`）30 秒實機錄影分鏡表

Play Console 上傳含 `FOREGROUND_SERVICE_DATA_SYNC` 的 AAB 時，須附上一段簡短操作影片網址（建議上傳至 YouTube 設為「**不公開 / Unlisted**」）：

| 時間軸 | 手機錄影畫面動作 | 對應審查重點 |
| --- | --- | --- |
| **00:00 – 00:06** | 點開安裝好的 HereOn App，輸入測試密碼進入首頁，**往下拉出 Android 通知欄**，清楚拍到常駐通知「HereOn 私密網路連線中」 | 證明使用者明確知情且可見前景服務運作中 |
| **00:07 – 00:15** | 回到動態牆，點擊示範貼文上的 **「模擬阿哲離線」** 展示「在場才同步、離線即抹除」，並切換 **「為你推薦 / 最新動態」** | 證明應用為純本機節點即時 P2P 同步工具 |
| **00:16 – 00:25** | 切換至底部 **「好友」** 頁，展示個人 QR Code 名片與「附近在線的人」區網掃描 | 證明前景服務用於維持本機節點在場探索與同步 |
| **00:26 – 00:30** | 回到手機桌面再切回 App，展示連線正常維持不中斷 | 完成完整 30 秒實機佐證 |

- **表單英文說明範本（可直接複製貼上）**：
  > HereOn is a zero-server peer-to-peer (P2P) social application where the user's Android device runs a local `iroh` QUIC P2P node. A `dataSync` foreground service is required while actively using the app to maintain local Wi-Fi multicast discovery and encrypted direct synchronization of posts and messages with accepted peers, showing an ongoing status notification and terminating gracefully via `onTimeout`.

---

## 三、12 位封閉測試者（14 天）招募與留存工具包

Google Play 個人開發者帳號須於 **封閉測試（Closed Testing - Alpha）** 累積 **至少 12 位測試者連續 14 天啟用測試**，方能申請正式版上架。建議實際招募 **16～20 位**（預留部分中途未每日開啟或更換手機的緩衝）。

### 3.1 LINE 親友／小圈招募版（轉換率最高）
> 大家好！我寫了一個完全沒有伺服器、沒有演算法廣告的私人社群 App「HereOn（在場）」，最近準備上架 Google Play，卡在個人開發者需要 **12 位 Android 朋友幫忙加入封閉測試 14 天** 🙏
> 測試完全免費、也不用填手機號碼或 Email（只有打開頁面時需留個本機暱稱），只要：
> 1. 傳給我你手機 Google Play 商店用的 **Gmail 信箱**（我加入測試名單）
> 2. 點開測試連結安裝 App，**兩週內偶爾打開點幾下裡面的互動範例**（或跟我用 QR Code 加好友互傳一張照片測試）
> 真的非常感謝大家幫忙！願意幫忙的請直接回覆或私訊我 Gmail～

### 3.2 Threads / Facebook 公開社群徵集版
> 【求救徵 15 位 Android 測試夥伴】我做了一個「沒有伺服器」的開源社群 App **HereOn（在場）**，想把動態牆還給自己！
> 因為 Google Play 個人帳號規定上架前必須有 12 位測試者連續參與封閉測試 14 天，想徵求對 **Local-First / P2P / 無演算法社群** 有興趣的 Android 用戶協助試用：
> - 完全免註冊帳號、零廣告、零追蹤（所有資料只留你手機本機 SQLite）
> - 內建本機「互動體驗範例」，就算身邊還沒朋友裝，也能一鍵體驗「離線即抹除」與白箱推薦調音台
> - 開源專案位置：https://github.com/jrh2025/hereOn
> 願意幫忙的朋友請留言或私訊我您的 Google Play Gmail，我會把測試加入連結傳給您！

### 3.3 PTT / 開發者社團徵集版
> **標題**：[徵求] 無伺服器 P2P 社群 App「HereOn」Google Play 封閉測試夥伴（Rust + iroh）
> **內文**：大家好，HereOn 是一套用 Rust（`iroh` QUIC + bundled SQLite + Argon2id/Ed25519）寫的純本機無伺服器社群軟體，目前準備上 Google Play。依新制個人開發者需募集至少 12 位 Android 測試者進行 14 天封閉測試，懇請板友協助！
> - 特色：無中央伺服器、嚴格即時模式（對方離線即清 RAM）、白箱本機推薦、四語介面
> - GitHub 開源碼：https://github.com/jrh2025/hereOn
> - 參加方式：站內信提供 Play Store 登入 Gmail，加入測試群組後安裝體驗即可。感謝每一位願意幫忙的開發者！

### 3.4 維持 14 天有效活躍的追蹤提醒話術（第 1 / 7 / 14 天）
- **第 1 天（發連結時）**：
  > 已經把您的 Gmail 加入測試名單囉！請先點這個「加入測試計劃」連結按「成為測試人員」，再點「從 Google Play 下載」安裝。安裝後隨意取個暱稱進入首頁，試玩一下「模擬阿哲離線」或調整推薦權重就完成第一天了！
- **第 7 天（期中暖心提醒）**：
  > 封閉測試已經滿一半（第 7 天）囉！再麻煩這幾天有空打開 HereOn 滑一下或寫一句測試心得（也歡迎跟我交換邀請碼測跨裝置 P2P），再撐一週就達標了，超感謝！
- **第 14 天（達標結案感謝）**：
  > 已經滿 14 天囉！我已經送出正式版審查申請，在審核通過前 App 先保留在手機裡幾天，非常感謝這兩週的測試協助與回饋！

---

## 四、GitHub Actions 一鍵自動更新設定速查

待首版 AAB 手動於 Play Console 上傳完成（綁定 App 與 Play App Signing）後，之後每次版本更新皆可透過 `.github/workflows/google-play.yml` 全自動上架。請至 GitHub Repo → **Settings → Secrets and variables → Actions** 新增 5 個 Secrets：

1. 執行下列 PowerShell 取得 `ANDROID_KEYSTORE_BASE64`（已自動複製到剪貼簿）：
   ```powershell
   [Convert]::ToBase64String([IO.File]::ReadAllBytes('mobile\android\keystore\hereon-upload.jks')) | Set-Clipboard
   ```
2. 打開本機 `mobile\android\keystore.properties`（受 `.gitignore` 保護），將 `storePassword`、`keyAlias`、`keyPassword` 依序填入 GitHub Secrets：
   - `ANDROID_KEYSTORE_PASSWORD`
   - `ANDROID_KEY_ALIAS`（預設 `hereon-upload`）
   - `ANDROID_KEY_PASSWORD`
3. 依 `docs/GOOGLE_PLAY_RELEASE.md` 第四節設定 Google Cloud Service Account JSON 並存入 `GOOGLE_PLAY_SERVICE_ACCOUNT_JSON`。
