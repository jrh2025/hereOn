# HereOn（在場）隱私權政策與資料刪除說明 / Privacy Policy & Data Deletion

> **最後更新日期 / Last Updated**：2026-12-15  
> **聯絡窗口 / Contact**：<https://github.com/jrh2025/hereOn/issues>  
> **公開網頁版本 / Web URL**：<https://jrh2025.github.io/hereOn/privacy-policy.html>

---

## 一、繁體中文版本（Traditional Chinese）

### 1. 零伺服器架構與不收集資料聲明
**HereOn（在場）** 是一款完全無伺服器（Zero-Server）、裝置優先（Local-First）的去中心化點對點社群應用程式。開發者**沒有營運任何中央帳號伺服器、雲端資料庫、廣告追蹤平台或行為遙測服務**，因此開發者本人不會、也無法收集、儲存、存取或販售您的任何個人資料、通訊錄、貼文、照片、影片或瀏覽紀錄。

### 2. 儲存於您裝置本機的資料
您的所有個人資料與社交紀錄皆直接儲存在您手機或電腦的本機加密資料庫（SQLite）與私有媒體目錄中：
- **密碼學身分金鑰**：由本機產生的 Ed25519 金鑰對取代帳號與手機門號，私鑰以 Argon2id + XChaCha20-Poly1305 加密保存，不會離開您的裝置。
- **「關於我」與貼文內容**：您所填寫的暱稱、自我介紹欄位、貼文、留言、表情與一對一私訊僅存於您的本機，並依您的授權傳送給您明確確認的好友節點。
- **白箱推薦學習紀錄**：動態牆排序、興趣關鍵字與互動權重學習 100% 在裝置本機計算與保存，絕不上傳至任何外部伺服器，您可隨時於「調整喜好」中一鍵清空學習紀錄，或切換為純時間軸模式。
- **Android 備份排除**：本應用程式已於系統層級設定 `allowBackup="false"` 及 `dataExtractionRules` 排除清單，防止系統自動將本機加密私鑰與社交資料庫上傳至第三方雲端備份服務。

### 3. 點對點傳輸與加密中繼說明
- 當您與已確認的好友進行點對點（P2P）同步時，連線採 `iroh`（QUIC + TLS 1.3）端對端加密直連，並於所有內容加上 Ed25519 數位簽章。
- 若因跨網 NAT 防火牆無法直連且您未開啟「僅允許直連模式」，連線可能透過去中心化無狀態加密中繼節點（Relay）協助轉發已加密的 QUIC 封包；中繼節點無法解密內容，亦不儲存任何歷史訊息。
- **嚴格即時模式**：開啟嚴格即時模式時，好友貼文僅暫存於執行期記憶體（RAM）；對方離線時即自動清除。若開啟「本機閱讀快取模式」，您亦可隨時在設定中清除快取；當原作者刪除貼文並傳送簽章墓碑時，雙方裝置皆會自動移除對應內容。

### 4. 應用程式權限使用說明
- **相機（`CAMERA`）**：僅於您主動點擊「掃描 QR Code 加好友」或電腦配對時於裝置端本機解碼使用，不會拍攝、上傳或傳輸影像至任何外部伺服器。
- **生物辨識（`USE_BIOMETRIC` / `USE_FINGERPRINT`）**：僅用於本機解鎖您儲存在 Android Keystore 的應用程式保護密碼，生物特徵資料由 Android 系統安全硬體處理，本應用程式完全無法讀取。
- **網路、Wi-Fi 與區網探索（`INTERNET`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_MULTICAST_STATE`）**：用於建立去中心化 P2P 加密連線及同 Wi-Fi 區網內的「附近在線的人」探測（UDP Multicast/Broadcast）。
- **前景服務與通知（`FOREGROUND_SERVICE_DATA_SYNC`、`POST_NOTIFICATIONS`）**：僅在您使用期間維持本機 P2P 節點在場與接收好友互動／私訊通知。

### 5. 帳號與資料刪除說明（Account & Data Deletion）
由於 HereOn 沒有中央帳號伺服器，沒有任何雲端帳號需要申請刪除。您可以透過以下方式隨時完整抹除您的所有資料：
1. **App 內重置**：在登入畫面點擊「忘記密碼 / 重置」或解除安裝應用程式，即可立即永久刪除本機 SQLite 資料庫、媒體檔案與加密金鑰；若已設定 Android Keystore 記憶密碼，清除系統應用程式資料或解除安裝亦會一併清除。
2. **清除快取與學習紀錄**：在「設定」→「清除所有暫存動態」或「推薦調音台」→「清空學習紀錄」，可單獨清除好友快取或推薦紀錄而不影響您的身分。
3. **跨裝置收回已發出的貼文與私訊**：使用貼文／私訊的「刪除」功能，系統會產生簽章刪除墓碑（Tombstone），於好友在線連線時自動從對方裝置移除對應內容。

### 6. 兒童與青少年安全
本應用程式不提供公開陌生人搜尋或演算法推播成人內容，所有好友連線均需雙方明確交換邀請碼或同意邀請，且提供「封鎖用戶」、「關鍵字靜音」與「拒絕陌生邀請」工具。我們不主動收集任何 13 歲以下兒童或任何年齡層使用者的個人資料。

---

## 二、English Version

### 1. Zero-Server & No Data Collection Statement
**HereOn** is a 100% zero-server, local-first decentralized peer-to-peer (P2P) social application. The developer **does not operate any central account servers, cloud databases, analytics SDKs, advertising networks, or behavioral telemetry services**. Consequently, the developer does not and cannot collect, store, access, or sell your personal information, contacts, posts, media files, or browsing activity.

### 2. Data Stored Locally on Your Device
All identity keys, posts, messages, and preferences are stored exclusively on your own device in a local SQLite database and private media directory:
- **Cryptographic Identity**: Locally generated Ed25519 keypairs replace traditional usernames, phone numbers, or emails. Your private key is encrypted at rest using Argon2id + XChaCha20-Poly1305 and never leaves your device.
- **Profile, Posts & Direct Messages**: Information you create or choose to share is stored locally and transmitted directly only to peers you explicitly accept.
- **On-Device Whitebox Recommender**: Interest tags, ranking weights, and interaction learning signals are computed and stored 100% locally. They are never uploaded anywhere and can be cleared with one tap at any time.
- **Backup Exclusion**: The Android app sets `allowBackup="false"` and explicit `dataExtractionRules` / `backup_rules` exclusions so local cryptographic keys and databases are never automatically backed up to third-party cloud storage.

### 3. Peer-to-Peer Networking & Encrypted Relays
- Direct device-to-device synchronization uses `iroh` (QUIC + TLS 1.3) end-to-end encryption, with Ed25519 signatures verifying authorship.
- When direct NAT traversal is blocked and "Direct-Only Mode" is disabled, encrypted QUIC packets may traverse stateless relay nodes (`iroh` relays). Relays cannot decrypt your traffic and do not retain message payloads.
- **Strict Ephemeral Mode**: Friend posts reside only in volatile memory (RAM) while the peer is online and are wiped upon disconnection. If you opt into local reading cache, you can clear cached posts anytime, and signed deletion tombstones automatically erase deleted posts across connected peers.

### 4. Device Permissions Explained
- **Camera (`CAMERA`)**: Used strictly on-device when scanning a friend's QR code or pairing with your desktop node. No images are recorded or transmitted to external servers.
- **Biometrics (`USE_BIOMETRIC` / `USE_FINGERPRINT`)**: Used solely with Android `BiometricPrompt` / Keystore to unlock your locally stored vault password. Biometric templates remain isolated in Android system hardware.
- **Network, Wi-Fi & Multicast (`INTERNET`, `ACCESS_WIFI_STATE`, `CHANGE_WIFI_MULTICAST_STATE`)**: Required for encrypted P2P connections and local Wi-Fi peer discovery ("Nearby Online").
- **Foreground Service & Notifications (`FOREGROUND_SERVICE_DATA_SYNC`, `POST_NOTIFICATIONS`)**: Keeps your local P2P node reachable while active and delivers local alerts for incoming messages or friend requests.

### 5. Account & Data Deletion
Because HereOn has no central server or cloud account, there is no remote profile to delete. You retain complete control over local deletion:
1. **Full Local Erasure**: Uninstalling the app or using the local space reset option permanently deletes your SQLite database, encrypted private key, media files, and Keystore preferences.
2. **Selective Erasure**: You can clear cached peer posts or clear on-device recommendation history in **Settings** without deleting your identity.
3. **Signed Deletion Tombstones**: Deleting a post or direct message creates a signed tombstone that instructs connected friends' devices to remove the corresponding content upon sync.

### 6. Safety & Contact
HereOn provides user-controlled blocking, keyword muting, and friend request rejection. If you have privacy questions or security concerns, please contact us via <https://github.com/jrh2025/hereOn/issues> or our `SECURITY.md` guidelines.
