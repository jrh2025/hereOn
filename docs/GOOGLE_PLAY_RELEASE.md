# HereOn（在場）Google Play Store 上架實戰與合規手冊

本文件說明如何將 HereOn Android App 打包為符合 Google Play 2025/2026 規範的 Android App Bundle（`.aab`），並完成開發者驗證、14 天封閉測試、商店素材上傳、Data Safety 與前景服務審查填報，以及 GitHub Actions 自動化發佈。

---

## 一、雙渠道設計總覽（`play` vs `direct`）

為同時滿足 Google Play 政策審查與官網 / GitHub Releases 側載使用者的完整背景保活體驗，專案於 `mobile/android/app/build.gradle.kts` 拆分為兩個 Product Flavors：

| 項目 | `play` 渠道（Google Play 上架版） | `direct` 渠道（GitHub Releases 側載版） |
| --- | --- | --- |
| 輸出格式 | `.aab`（`Hereon-play-release.aab`） | `.apk`（`Hereon-android-arm64.apk`） |
| `BuildConfig.IS_PLAY_STORE` | `true` | `false` |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` 權限 | **已透過 `src/play/AndroidManifest.xml` 移除** | 保留，支援一鍵跳出系統豁免彈窗 |
| 電池優化引導行為 | 跳轉合規之系統電池最佳化清單／App 詳細設定 | 直接開啟一鍵豁免對話框 |
| Target SDK / 16 KB 頁對齊 | `targetSdk = 36`，`useLegacyPackaging = false`，`-Wl,-z,max-page-size=16384` | 同左 |
| R8 壓縮與原生符號表 | 啟用 `isMinifyEnabled = true`、`isShrinkResources = true`、`SYMBOL_TABLE` | 同左 |

---

## 二、事前準備清單（帳號與公開網址）

1. **Google Play Console 開發者帳號**：註冊費 USD $25（個人帳號需準備身分證／護照與電話驗證）。
2. **啟用 GitHub Pages（公開隱私權政策與邀請頁）**：
   - 本專案已於 `docs/` 備妥 `docs/privacy-policy.html` 與 `docs/invite.html`。
   - 前往 GitHub Repo → **Settings → Pages** → Source 選擇 `main` 分支的 `/docs` 目錄（或自行託管至靜態網站），取得公開網址：
     - 隱私權政策 URL：`https://jrh2025.github.io/hereOn/privacy-policy.html`
     - 邀請著陸頁 URL：`https://jrh2025.github.io/hereOn/invite.html`
3. **本機／CI 建置環境**：
   - JDK 17、Android SDK 36（`platforms;android-36`, `build-tools;36.0.0`, `ndk;27.2.12479018`）、Rust + `aarch64-linux-android` + `cargo-ndk`。

---

## 三、建立上傳金鑰庫（Upload Keystore）與本機打包

> **安全提醒**：`*.jks`、`upload_certificate.pem`、`keystore.properties` 已全部加入 `.gitignore`，絕對不可提交至 Git！

### 3.1 產生上傳金鑰庫
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\generate-upload-keystore.ps1
```
完成後會產出：
- `mobile\android\keystore\hereon-upload.jks`（上傳金鑰庫，請自行離線備份至安全密碼管理器）
- `mobile\android\keystore\upload_certificate.pem`（首次於 Play Console 啟用 Play App Signing 時若有需要可上傳核對）

### 3.2 本機建置 16 KB 頁對齊 Play AAB 與圖素檢核
```powershell
# 1. 產出 512x512 圖示與 1024x500 宣傳橫幅（位於 mobile/android/play-assets/）
python scripts/generate-play-assets.py

# 2. 編譯 Web + 16KB 對齊 Rust .so + 打包 Release AAB（需先設定 HEREON_KEYSTORE_* 或 keystore.properties）
powershell -ExecutionPolicy Bypass -File .\scripts\build-android.ps1 -Flavor play -Format aab -BuildType release

# 3. 執行上架前置完整性檢核
node scripts/verify-play-readiness.mjs
```
產出檔案位於 `dist\Hereon-play-release.aab`。

---

## 四、GitHub Secrets 設定與一鍵上傳 Google Play

若希望透過 GitHub Actions（`.github/workflows/google-play.yml`）自動編譯並推播至 Play Console：

1. 前往 **Google Cloud Console**（與 Play Console 綁定 API 存取）建立 Service Account，下載 JSON 金鑰。
2. 於 **Google Play Console → Users and permissions** 邀請該 Service Account Email，並授予「發佈到測試軌道 / 管理商店資訊」權限。
3. 於 GitHub Repo → **Settings → Secrets and variables → Actions** 設定以下 5 個 Secrets：

| Secret 名稱 | 內容說明 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | 執行 `[Convert]::ToBase64String([IO.File]::ReadAllBytes('mobile\android\keystore\hereon-upload.jks')) \| Set-Clipboard` 後貼上 |
| `ANDROID_KEYSTORE_PASSWORD` | 金鑰庫 Store 密碼 |
| `ANDROID_KEY_ALIAS` | 金鑰別名（預設 `hereon-upload`） |
| `ANDROID_KEY_PASSWORD` | 金鑰 Key 密碼 |
| `GOOGLE_PLAY_SERVICE_ACCOUNT_JSON` | Google Cloud Service Account JSON 金鑰完整內容 |

4. 到 GitHub Actions 頁籤執行 **`發佈 HereOn 至 Google Play (AAB)`**，選擇軌道（建議首次選擇 `internal` 或 `alpha`，`release_status` 選 `draft`），即可自動建置並上傳至 Play Console。

> **注意**：Google Play 規範 **第一版 AAB 必須先手動於 Play Console 網頁上傳一次**（以完成應用程式註冊與 Play App Signing 綁定），後續所有版本更新皆可透過 GitHub Actions API 全自動上傳。

---

## 五、Google Play Console 必填合規表單逐題對照

### 5.1 商店頁面與四語文案（已備妥於 `mobile/android/fastlane/metadata/android/`）
- **應用程式名稱 / 簡短說明 / 完整說明 / 更新日誌**：直接對應 `zh-TW`、`en-US`、`ja-JP`、`zh-CN` 四語目錄（`verify-play-readiness.mjs` 已驗證全數符合 30 / 80 / 4000 / 500 字元限制）。
- **圖示 (512×512)**：`mobile/android/play-assets/ic_launcher_512.png`
- **置頂宣傳橫幅 (1024×500)**：`mobile/android/play-assets/feature_graphic_1024x500.png`
- **手機螢幕截圖（建議 4～6 張，1080×1920 或 1080×2400）**：
  1. 解鎖與建立私人空間畫面
  2. 動態牆「新手啟動台 + 本機互動體驗範例」（含白箱推薦理由標籤）
  3. 推薦調音台（權重滑桿與興趣關鍵字）
  4. 好友管理頁面（QR Code 名片、區網探索）
  5. 一對一私訊與端對端加密驗簽證明

### 5.2 資料安全性（Data Safety）填答對照表
| 問題 | 填答內容 |
| --- | --- |
| 您的應用程式是否會收集或分享任何必要的用戶資料類型？ | **否（No）** — 本應用程式無中央伺服器，不收集亦不分享任何使用者資料至開發者或第三方。 |
| 本應用程式是否提供帳號建立功能？ | 選「是（本機加密密碼學身分）」，或說明不需註冊中央帳號；若系統要求填寫「刪除帳號網址」，填寫 `https://jrh2025.github.io/hereOn/privacy-policy.html` 並勾選「本應用程式不需要帳號或僅於裝置本機儲存，使用者可於 App 內重置或解除安裝完全刪除資料」。 |
| 資料是否經過加密傳輸？ | **是（Yes）** — 裝置間 P2P 連線採 QUIC / TLS 1.3 加密與 Ed25519 數位簽章。 |

### 5.3 前景服務宣告（Foreground Service — `dataSync`）
Play Console 針對 `FOREGROUND_SERVICE_DATA_SYNC` 要求提供用途說明與 **操作影片連結**（可使用 YouTube 不公開影片）：
- **文字說明範本（English）**：
  > HereOn is a zero-server peer-to-peer (P2P) social application where the user's device acts as the local P2P node (`iroh` QUIC). A `dataSync` foreground service is required while the user is actively using the app to maintain local Wi-Fi multicast discovery and direct encrypted synchronization of posts and direct messages with accepted peers, with a visible ongoing notification and automatic shutdown upon `onTimeout`.
- **建議錄影腳本（30 秒實機錄影）**：
  1. 開啟 HereOn App 並顯示狀態列「HereOn 私密網路連線中」前景通知。
  2. 進入「動態牆」發佈一則測試貼文或點擊「互動體驗範例」模擬好友離線即時抹除。
  3. 進入「好友」頁展示 QR Code 與區網掃描，說明前景服務僅用於本機 P2P 節點同步。

### 5.4 社群應用程式（UGC / Social App）合規聲明
- 內容審核與使用者保護機制：
  - **僅限互加好友同步**：陌生人無法直接推播內容至使用者動態牆。
  - **App 內檢舉／封鎖／靜音機制**：支援一鍵 **封鎖好友（Block）**、**拒絕／取消邀請**、**靜音關鍵字（Mute Filter Rules）** 及 **「減少推薦」降權**；且所有內容均由使用者本機與其直接社交圈管理。

### 5.5 給 Google Play 審查員的 App Access 測試指引（可直接複製貼入 Play Console）
> **App Access 勾選**：**All functionality in my app is available without any access restrictions**（不須登入測試帳號；但為協助審查員快速評估無好友狀態下的核心功能，建議於 App Review Notes 附上以下說明）：
>
> ```text
> HereOn is a zero-server, local-first P2P social application. No central login credentials are required.
>
> Quick Review Guide:
> 1. Launch the app and create any local profile (e.g., nickname + 4+ character passcode).
> 2. On the home Feed, you will see the "First-Run Onboarding Hub" and the "Interactive Local Demo Feed" (marked as local preview only).
> 3. Tap "Simulate Peer Offline" on the demo post to test our core "Strict Ephemeral Mode" (posts clear immediately when a peer goes offline) and switch between "For You (Whitebox)" and "Latest" modes.
> 4. Tap "Write Your First Post" or use an icebreaker template to publish a locally signed post with photos/videos.
> 5. To test live P2P sync across two devices, open HereOn on two devices on the same Wi-Fi and tap the "Friends" tab to add each other via Nearby Discovery or QR code.
> ```

---

## 六、個人開發者帳號「12 位測試者 × 14 天封閉測試」落地流程

若您的 Google Play Console 為 2023 年 11 月後註冊的 **個人帳號**，正式上架前必須通過封閉測試門檻：
1. 在 Play Console 建立 **封閉測試（Closed Testing - Alpha）** 軌道，上傳 `Hereon-play-release.aab`。
2. 招募至少 **12 位（建議 15～20 位以防中途退出）** 測試者，於測試者清單加入其 Google 帳號 Email，並透過 GitHub / 社群徵集連結發送 Opt-in 加入網址。
3. 請測試者安裝後**連續 14 天保持安裝並至少開啟互動幾次**（可請測試者使用內建「本機互動體驗範例」與「雙裝置互加」回報體驗）。
4. 滿 14 天後回答 Play Console 的測試摘要問卷，即可解鎖 **正式版（Production）** 送審資格。
