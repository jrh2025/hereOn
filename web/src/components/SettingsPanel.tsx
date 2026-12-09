import React, { useEffect, useState } from 'react';
import {
  Check,
  Copy,
  Download,
  Fingerprint,
  KeyRound,
  LifeBuoy,
  LogOut,
  Moon,
  RefreshCw,
  Shield,
  Smartphone,
  Sun,
  Trash2,
  Type,
  Upload,
  User,
  Wifi,
} from 'lucide-react';
import { api } from '../api';
import {
  clearLoginCredentials,
  downloadBlobSafely,
  getAuthCapabilities,
  isStandaloneMobileApp,
  markManualLogout,
  requestBiometricUnlock,
  saveLoginCredentials,
  updateAuthPreferences,
} from '../mobileBridge';
import {
  isImageCompressionEnabled,
  setImageCompressionEnabled,
} from '../mediaUtils';
import type { AppSettings, IdentityInfo, LanQrPayload, RecoveryStatus } from '../types';
import { AiControlPanel } from './AiControlPanel';

interface Props {
  identity: IdentityInfo;
  settings: AppSettings;
  recovery?: RecoveryStatus;
  darkMode: boolean;
  fontScale: number;
  onToggleDark: () => void;
  onChangeFontScale: (scale: number) => void;
  onSettingsUpdated: (s: AppSettings) => void;
  onRecoveryUpdated?: (r: RecoveryStatus) => void;
  onProfileUpdated: (id: IdentityInfo) => void;
  onOpenAboutMe?: () => void;
  onLocked: () => void;
  onToast: (msg: string) => void;
}

export const SettingsPanel: React.FC<Props> = ({
  identity,
  settings,
  recovery,
  darkMode,
  fontScale,
  onToggleDark,
  onChangeFontScale,
  onSettingsUpdated,
  onRecoveryUpdated,
  onProfileUpdated: _onProfileUpdated,
  onOpenAboutMe,
  onLocked,
  onToast,
}) => {
  const [lanQr, setLanQr] = useState<LanQrPayload | null>(null);
  const [authCaps, setAuthCaps] = useState(() => getAuthCapabilities());
  const [pendingAuthAction, setPendingAuthAction] = useState<'auto' | 'bio' | null>(null);
  const [verifyPwInput, setVerifyPwInput] = useState('');
  const [verifyingAuth, setVerifyingAuth] = useState(false);

  const [recoveryStatus, setRecoveryStatus] = useState<RecoveryStatus | undefined>(recovery);
  const [recoveryVerifyPw, setRecoveryVerifyPw] = useState('');
  const [generatedRecoveryKey, setGeneratedRecoveryKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState(false);
  const [hintInput, setHintInput] = useState(recovery?.password_hint ?? '');
  const [secQuestionInput, setSecQuestionInput] = useState(recovery?.security_question ?? '');
  const [secAnswerInput, setSecAnswerInput] = useState('');
  const [savingRecovery, setSavingRecovery] = useState(false);

  const [oldPassword, setOldPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmNewPassword, setConfirmNewPassword] = useState('');
  const [changingPw, setChangingPw] = useState(false);

  const [compressImages, setCompressImages] = useState(() => isImageCompressionEnabled());
  const [backupPw, setBackupPw] = useState('');
  const [restorePw, setRestorePw] = useState('');
  const [restoreFile, setRestoreFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const isMobileApp = isStandaloneMobileApp();

  useEffect(() => {
    api
      .getRecoveryStatus()
      .then((res) => {
        setRecoveryStatus(res);
        setHintInput(res.password_hint);
        setSecQuestionInput(res.security_question);
        onRecoveryUpdated?.(res);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (isMobileApp) return;
    api
      .getLanQr()
      .then(setLanQr)
      .catch(() => {});
  }, [isMobileApp]);

  const handleToggleStrict = async () => {
    const next = await api.updateSettings({
      ...settings,
      strict_ephemeral_mode: !settings.strict_ephemeral_mode,
    });
    onSettingsUpdated(next);
    onToast(
      next.strict_ephemeral_mode
        ? '已開啟嚴格即時模式：好友離線將自動從記憶體清除動態'
        : '已關閉嚴格離線清除'
    );
  };

  const handleToggleCache = async () => {
    const next = await api.updateSettings({
      ...settings,
      cache_peer_posts: !settings.cache_peer_posts,
    });
    onSettingsUpdated(next);
    onToast(
      next.cache_peer_posts
        ? '已啟用本機閱讀快取模式（支援 FTS5 搜尋與簽章刪文同步）'
        : '已關閉本機閱讀快取模式'
    );
  };

  const handleToggleDirectOnly = async () => {
    const next = await api.updateSettings({
      ...settings,
      direct_only_p2p: !settings.direct_only_p2p,
    });
    onSettingsUpdated(next);
    onToast('已更新網路設定，重新解鎖後生效');
  };

  const handleToggleFriendRecommendations = async () => {
    const next = await api.updateSettings({
      ...settings,
      allow_friend_recommendations: !settings.allow_friend_recommendations,
    });
    onSettingsUpdated(next);
    onToast(
      next.allow_friend_recommendations
        ? '已開啟：共同好友可在不同網路時互相推薦認識'
        : '已關閉好友間交叉推薦',
    );
  };

  const handleClearCache = async () => {
    const res = await api.clearPeerCache();
    onToast(`已清空 ${res.removed_posts} 筆好友快取貼文與暫存媒體`);
  };

  const handleExportBackup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!backupPw) {
      onToast('請先設定備份檔案保護密碼');
      return;
    }
    setBusy(true);
    try {
      const blob = await api.exportBackup(backupPw);
      await downloadBlobSafely(
        blob,
        `hereon-backup-${new Date().toISOString().slice(0, 10)}.hereon-backup`,
      );
      setBackupPw('');
      onToast('已匯出單檔加密備份（含 SQLite 資料庫與所有本機媒體）');
    } catch (err) {
      onToast(err instanceof Error ? err.message : '匯出失敗');
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreBackup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!restoreFile || !restorePw) {
      onToast('請選取備份檔案並輸入密碼');
      return;
    }
    setBusy(true);
    try {
      const res = await api.restoreBackup(restoreFile, restorePw);
      onToast(res.message);
      setTimeout(() => window.location.reload(), 900);
    } catch (err) {
      onToast(err instanceof Error ? err.message : '還原失敗');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* 手機獨立運行狀態或電腦／區網配對卡片 */}
      {isMobileApp ? (
        <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-2.5">
          <h2 className="font-bold text-base flex items-center gap-2">
            <Smartphone className="w-5 h-5 text-emerald-600" />
            手機獨立版運行中（無須電腦）
          </h2>
          <p className="text-xs text-[var(--text-muted)] leading-relaxed">
            你正在使用獨立版 Hereon 手機 App，好友互動、推薦偏好與相片資料都安心留在你的手機裡，外出不帶電腦也能隨時使用。
          </p>
        </section>
      ) : (
        <>
          <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-2.5">
            <h2 className="font-bold text-base flex items-center gap-2">
              <Smartphone className="w-5 h-5 text-emerald-600" />
              手機獨立版 App（免開電腦就能用）
            </h2>
            <p className="text-xs text-[var(--text-muted)] leading-relaxed">
              在手機安裝專屬的 <code className="px-1 py-0.5 rounded bg-[var(--surface-muted)]">Hereon-android-arm64.apk</code> 後，隨時隨地打開手機就能獨立發貼文、認識好友，完全不用搭配電腦。
            </p>
          </section>

          <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
            <h2 className="font-bold text-base mb-1 flex items-center gap-2">
              <Smartphone className="w-5 h-5 text-[var(--accent)]" />
              同一台 Wi-Fi 用手機瀏覽器共用（選用）
            </h2>
            <p className="text-xs text-[var(--text-muted)] mb-4">
              如果想用手機瀏覽器臨時打開這台電腦的帳號，只要連著同一個 Wi-Fi 掃描這個 QR Code 即可。
            </p>

            {lanQr?.lan_url && lanQr.qr_svg ? (
              <div className="flex flex-col sm:flex-row items-center gap-4">
                <div
                  className="w-40 h-40 rounded-2xl bg-white p-2 border border-[var(--border)] shrink-0 [&>svg]:w-full [&>svg]:h-full"
                  dangerouslySetInnerHTML={{ __html: lanQr.qr_svg }}
                />
                <div className="space-y-2.5 min-w-0 w-full">
                  <div className="rounded-xl bg-[var(--surface-muted)] p-2.5 text-xs font-mono break-all">
                    {lanQr.lan_url}
                  </div>
                  <button
                    type="button"
                    onClick={async () => {
                      const next = await api.rotateLanQr();
                      setLanQr(next);
                      onToast('已更新安全配對連結，舊連結將失效');
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    更新配對 QR Code
                  </button>
                </div>
              </div>
            ) : (
              <p className="text-xs text-[var(--text-muted)]">
                目前僅開放本機視窗開啟，未開放同 Wi-Fi 裝置瀏覽。
              </p>
            )}
          </section>
        </>
      )}

      {/* AI 助手操作控制面板 */}
      <AiControlPanel
        settings={settings}
        onSettingsUpdated={onSettingsUpdated}
        onChanged={() => {}}
        onToast={onToast}
      />

      {/* 隱私與朋友推薦控制 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base flex items-center gap-2">
          <Shield className="w-5 h-5 text-[var(--verified)]" />
          隱私與離線閱讀設定
        </h2>

        <label className="flex items-start justify-between gap-4 cursor-pointer">
          <div>
            <p className="text-sm font-semibold">允許透過共同好友推薦認識新朋友</p>
            <p className="text-xs text-[var(--text-muted)]">
              開啟後，即使不在同一個 Wi-Fi，彼此的共同好友也能跨網路介紹你們在「你可能認識的人」遇見彼此。
            </p>
          </div>
          <input
            type="checkbox"
            checked={settings.allow_friend_recommendations}
            onChange={handleToggleFriendRecommendations}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <label className="flex items-start justify-between gap-4 cursor-pointer pt-3 border-t border-[var(--border)]">
          <div>
            <p className="text-sm font-semibold">即時限時瀏覽（好友離線即不留存）</p>
            <p className="text-xs text-[var(--text-muted)]">
              好友一旦離線，剛剛看過的好友貼文與相片會立即從暫存移除，不佔手機空間。
            </p>
          </div>
          <input
            type="checkbox"
            checked={settings.strict_ephemeral_mode}
            onChange={handleToggleStrict}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <label className="flex items-start justify-between gap-4 cursor-pointer pt-3 border-t border-[var(--border)]">
          <div>
            <p className="text-sm font-semibold">保存好友動態以供離線閱讀</p>
            <p className="text-xs text-[var(--text-muted)]">
              開啟後，好友不在線上時也能重溫過去貼文與搜尋內容；若作者刪文仍會自動同步刪除。
            </p>
          </div>
          <input
            type="checkbox"
            checked={settings.cache_peer_posts}
            onChange={handleToggleCache}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <label className="flex items-start justify-between gap-4 cursor-pointer pt-3 border-t border-[var(--border)]">
          <div>
            <p className="text-sm font-semibold flex items-center gap-1.5">
              <Wifi className="w-4 h-4 text-[var(--accent)]" />
              僅限直接連線（關閉跨網路協助連線）
            </p>
            <p className="text-xs text-[var(--text-muted)]">
              預設保持關閉，這樣不同 Wi-Fi 或使用 4G/5G 行動網路的好友都能順利互相傳送貼文與邀請。
            </p>
          </div>
          <input
            type="checkbox"
            checked={settings.direct_only_p2p}
            onChange={handleToggleDirectOnly}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer"
          />
        </label>

        <div className="pt-2">
          <button
            type="button"
            onClick={handleClearCache}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3.5 py-2 text-xs font-medium text-red-600 hover:bg-red-500/10 cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
            清空已保存的好友動態
          </button>
        </div>
      </section>

      {/* 外觀與字體縮放 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">外觀主題與閱讀字級</h2>

        <div className="flex items-center justify-between">
          <span className="text-sm font-medium">顯示主題</span>
          <button
            type="button"
            onClick={onToggleDark}
            className="inline-flex items-center gap-2 rounded-xl border border-[var(--border)] px-3.5 py-2 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
          >
            {darkMode ? <Sun className="w-4 h-4 text-amber-400" /> : <Moon className="w-4 h-4" />}
            {darkMode ? '切換回日光紙感主題' : '切換為夜間深色模式'}
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-[var(--border)]">
          <span className="text-sm font-medium flex items-center gap-1.5">
            <Type className="w-4 h-4" />
            介面字體大小
          </span>
          <div className="flex gap-1.5">
            {[
              { label: '小', val: 0.9 },
              { label: '標準', val: 1 },
              { label: '大', val: 1.12 },
              { label: '特大', val: 1.25 },
            ].map((opt) => (
              <button
                key={opt.label}
                type="button"
                onClick={() => onChangeFontScale(opt.val)}
                className={`rounded-xl px-3 py-1.5 text-xs font-medium border cursor-pointer ${
                  Math.abs(fontScale - opt.val) < 0.02
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                    : 'border-[var(--border)] text-[var(--text-muted)]'
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
      </section>

      {/* 記憶密碼與快速登入（指紋／人臉辨識）設定 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base flex items-center gap-2">
          <KeyRound className="w-5 h-5 text-[var(--accent)]" />
          登入與快速解鎖設定
        </h2>

        <div className="space-y-3">
          <label className="flex items-start justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-semibold">記住密碼並自動登入</p>
              <p className="text-xs text-[var(--text-muted)]">
                開啟 Hereon 時自動登入你的個人空間，不必每次手動輸入密碼。
              </p>
            </div>
            <input
              type="checkbox"
              checked={authCaps.autoLoginEnabled}
              onChange={() => {
                const nextAuto = !authCaps.autoLoginEnabled;
                if (!nextAuto) {
                  updateAuthPreferences(false, authCaps.biometricEnabled);
                  setAuthCaps(getAuthCapabilities());
                  onToast('已關閉自動登入');
                  return;
                }
                if (authCaps.hasSavedPassword) {
                  updateAuthPreferences(true, authCaps.biometricEnabled);
                  setAuthCaps(getAuthCapabilities());
                  onToast('已開啟記憶密碼自動登入');
                } else {
                  setPendingAuthAction('auto');
                  setVerifyPwInput('');
                }
              }}
              className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
            />
          </label>

          {authCaps.isMobileApp && (
            <div className="pt-3 border-t border-[var(--border)]">
              <label
                className={`flex items-start justify-between gap-4 ${
                  authCaps.biometricAvailable ? 'cursor-pointer' : 'opacity-65 cursor-not-allowed'
                }`}
              >
                <div>
                  <p className="text-sm font-semibold flex items-center gap-1.5">
                    <Fingerprint className="w-4 h-4 text-[var(--accent)]" />
                    使用手機指紋／人臉辨識登入
                  </p>
                  <p className="text-xs text-[var(--text-muted)]">
                    開啟後，進入 App 時會先要求驗證指紋或人臉才登入。
                  </p>
                  {authCaps.biometricStatus === 'none_enrolled' && (
                    <p className="mt-1 text-[11px] text-amber-600 dark:text-amber-400">
                      手機尚未設定指紋或人臉，請先至手機系統「設定 → 密碼與安全性」註冊。
                    </p>
                  )}
                </div>
                <input
                  type="checkbox"
                  disabled={!authCaps.biometricAvailable}
                  checked={authCaps.biometricEnabled}
                  onChange={() => {
                    const nextBio = !authCaps.biometricEnabled;
                    if (!nextBio) {
                      updateAuthPreferences(authCaps.autoLoginEnabled, false);
                      setAuthCaps(getAuthCapabilities());
                      onToast('已關閉指紋／人臉登入');
                      return;
                    }
                    if (authCaps.hasSavedPassword) {
                      updateAuthPreferences(authCaps.autoLoginEnabled, true);
                      setAuthCaps(getAuthCapabilities());
                      onToast('已開啟手機指紋／人臉快速登入');
                    } else {
                      setPendingAuthAction('bio');
                      setVerifyPwInput('');
                    }
                  }}
                  className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
                />
              </label>
            </div>
          )}

          {pendingAuthAction && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                if (!verifyPwInput) return;
                setVerifyingAuth(true);
                try {
                  const res = await api.verifyPassword(verifyPwInput);
                  if (!res.valid) {
                    onToast('密碼不正確，請再試一次');
                    return;
                  }
                  const wantAuto = pendingAuthAction === 'auto' || authCaps.autoLoginEnabled;
                  const wantBio = pendingAuthAction === 'bio' || authCaps.biometricEnabled;
                  saveLoginCredentials(verifyPwInput, wantAuto, wantBio);
                  setAuthCaps(getAuthCapabilities());
                  setPendingAuthAction(null);
                  setVerifyPwInput('');
                  onToast(
                    pendingAuthAction === 'bio'
                      ? '已驗證並開啟指紋／人臉快速登入！'
                      : '已驗證並開啟記憶密碼自動登入！',
                  );
                } catch (err) {
                  onToast(err instanceof Error ? err.message : '驗證失敗');
                } finally {
                  setVerifyingAuth(false);
                }
              }}
              className="rounded-2xl border border-[var(--accent)]/40 bg-[var(--bg)] p-3.5 space-y-2.5"
            >
              <p className="text-xs font-medium text-[var(--accent)]">
                請輸入一次目前登入密碼以安全啟用{pendingAuthAction === 'bio' ? '指紋／人臉辨識' : '記憶密碼'}：
              </p>
              <div className="flex flex-wrap gap-2">
                <input
                  type="password"
                  value={verifyPwInput}
                  onChange={(e) => setVerifyPwInput(e.target.value)}
                  placeholder="輸入目前登入密碼"
                  className="flex-1 min-w-[160px] rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
                  autoFocus
                />
                <button
                  type="button"
                  onClick={() => setPendingAuthAction(null)}
                  className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs text-[var(--text-muted)] cursor-pointer"
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={verifyingAuth || !verifyPwInput}
                  className="rounded-xl bg-[var(--accent)] text-white px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-50"
                >
                  {verifyingAuth ? '驗證中…' : '確認啟用'}
                </button>
              </div>
            </form>
          )}

          {authCaps.hasSavedPassword && (
            <div className="pt-1">
              <button
                type="button"
                onClick={() => {
                  clearLoginCredentials();
                  setAuthCaps(getAuthCapabilities());
                  onToast('已清除此裝置記住的密碼與快速登入設定');
                }}
                className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3.5 py-2 text-xs font-medium text-red-600 hover:bg-red-500/10 cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
                清除已記住的密碼
              </button>
            </div>
          )}
        </div>
      </section>

      {/* 變更登入密碼 + 相片上傳最佳化 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">帳號密碼與媒體省流量設定</h2>

        <label className="flex items-start justify-between gap-4 cursor-pointer">
          <div>
            <p className="text-sm font-semibold">上傳相片前自動壓縮</p>
            <p className="text-xs text-[var(--text-muted)]">
              傳送貼文、留言、私訊相片前先自動縮小成高畫質省流量尺寸，手機傳圖更快且不吃爆空間。
            </p>
          </div>
          <input
            type="checkbox"
            checked={compressImages}
            onChange={(e) => {
              setCompressImages(e.target.checked);
              setImageCompressionEnabled(e.target.checked);
              onToast(e.target.checked ? '已開啟相片自動壓縮' : '已關閉自動壓縮，將傳送原始圖片');
            }}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
          />
        </label>

        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (!oldPassword) {
              onToast('請輸入目前使用的舊密碼');
              return;
            }
            if (newPassword.length < 4) {
              onToast('新密碼長度至少需 4 個字元');
              return;
            }
            if (newPassword !== confirmNewPassword) {
              onToast('兩次輸入的新密碼不一致');
              return;
            }
            setChangingPw(true);
            try {
              await api.changePassword(oldPassword, newPassword);
              if (authCaps.hasSavedPassword) {
                saveLoginCredentials(newPassword, authCaps.autoLoginEnabled, authCaps.biometricEnabled);
                setAuthCaps(getAuthCapabilities());
              }
              setOldPassword('');
              setNewPassword('');
              setConfirmNewPassword('');
              onToast('登入密碼已成功更新！');
            } catch (err) {
              onToast(err instanceof Error ? err.message : '變更密碼失敗');
            } finally {
              setChangingPw(false);
            }
          }}
          className="pt-3 border-t border-[var(--border)] space-y-2.5"
        >
          <p className="text-sm font-semibold">變更登入密碼</p>
          <input
            type="password"
            value={oldPassword}
            onChange={(e) => setOldPassword(e.target.value)}
            placeholder="輸入目前舊密碼"
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="password"
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
              placeholder="設定新密碼（至少 4 字元）"
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
            />
            <input
              type="password"
              value={confirmNewPassword}
              onChange={(e) => setConfirmNewPassword(e.target.value)}
              placeholder="再次確認新密碼"
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
            />
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="submit"
              disabled={changingPw}
              className="rounded-xl bg-[var(--surface-muted)] hover:opacity-85 px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              {changingPw ? '更新密碼中…' : '確認變更登入密碼'}
            </button>
            {authCaps.isMobileApp && authCaps.biometricAvailable && authCaps.hasSavedPassword && (
              <button
                type="button"
                disabled={changingPw}
                onClick={async () => {
                  if (newPassword.length < 4) {
                    onToast('請先於上方輸入至少 4 個字元的新密碼');
                    return;
                  }
                  if (newPassword !== confirmNewPassword) {
                    onToast('兩次輸入的新密碼不一致');
                    return;
                  }
                  setChangingPw(true);
                  try {
                    const verifiedOldPw = await requestBiometricUnlock(
                      '驗證指紋／人臉變更密碼',
                      '驗證通過後將直接套用你設定的新密碼',
                    );
                    await api.changePassword(verifiedOldPw, newPassword);
                    saveLoginCredentials(newPassword, authCaps.autoLoginEnabled, authCaps.biometricEnabled);
                    setAuthCaps(getAuthCapabilities());
                    setOldPassword('');
                    setNewPassword('');
                    setConfirmNewPassword('');
                    onToast('已透過指紋／人臉驗證並成功更新登入密碼！');
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : '變更密碼失敗');
                  } finally {
                    setChangingPw(false);
                  }
                }}
                className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--accent)]/50 bg-[var(--accent)]/10 text-[var(--accent)] px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
              >
                <Fingerprint className="w-3.5 h-3.5" />
                忘記舊密碼？改用指紋／人臉驗證變更
              </button>
            )}
          </div>
        </form>
      </section>

      {/* 忘記密碼救援保護（緊急救援碼、安全問題與密碼提示） */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-bold text-base flex items-center gap-2">
            <LifeBuoy className="w-5 h-5 text-[var(--accent)]" />
            忘記密碼救援保護
          </h2>
          <div className="flex flex-wrap gap-1.5 text-[11px]">
            <span
              className={`rounded-full px-2.5 py-0.5 font-medium ${
                recoveryStatus?.has_recovery_key
                  ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
                  : 'bg-amber-500/15 text-amber-700 dark:text-amber-300'
              }`}
            >
              {recoveryStatus?.has_recovery_key ? '救援碼已建立' : '未建立救援碼'}
            </span>
            <span
              className={`rounded-full px-2.5 py-0.5 font-medium ${
                recoveryStatus?.has_security_question
                  ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
                  : 'bg-[var(--surface-muted)] text-[var(--text-muted)]'
              }`}
            >
              {recoveryStatus?.has_security_question ? '安全問題已設定' : '未設定安全問題'}
            </span>
          </div>
        </div>

        {recoveryStatus && !recoveryStatus.has_recovery_key && !recoveryStatus.has_security_question && (
          <div className="rounded-2xl border border-amber-300/70 bg-amber-50/70 dark:bg-amber-950/30 p-3 text-xs text-amber-800 dark:text-amber-300">
            建議立即產生一組「緊急救援碼」或設定「安全問題」，避免日後忘記登入密碼時無法找回既有身分與貼文！
          </div>
        )}

        <div className="space-y-2.5">
          <label className="block text-xs font-medium text-[var(--text-muted)]">
            輸入目前登入密碼以管理救援設定（若手機已啟用指紋亦可直接點選指紋驗證）：
          </label>
          <input
            type="password"
            value={recoveryVerifyPw}
            onChange={(e) => setRecoveryVerifyPw(e.target.value)}
            placeholder="輸入目前登入密碼"
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={savingRecovery}
              onClick={async () => {
                let pw = recoveryVerifyPw;
                if (!pw && authCaps.isMobileApp && authCaps.biometricAvailable && authCaps.hasSavedPassword) {
                  try {
                    pw = await requestBiometricUnlock('驗證指紋以產生救援碼', '確認身分後將建立全新緊急救援碼');
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : '指紋驗證未完成');
                    return;
                  }
                }
                if (!pw) {
                  onToast('請先輸入目前登入密碼');
                  return;
                }
                setSavingRecovery(true);
                try {
                  const res = await api.regenerateRecoveryKey(pw);
                  setGeneratedRecoveryKey(res.recovery_key);
                  setRecoveryStatus(res.recovery);
                  onRecoveryUpdated?.(res.recovery);
                  setRecoveryVerifyPw('');
                  onToast('已產生全新緊急救援碼，請立即複製或下載保存（舊救援碼已失效）');
                } catch (err) {
                  onToast(err instanceof Error ? err.message : '產生救援碼失敗');
                } finally {
                  setSavingRecovery(false);
                }
              }}
              className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              {recoveryStatus?.has_recovery_key ? '重新產生緊急救援碼（舊碼將失效）' : '立即產生緊急救援碼'}
            </button>
          </div>
        </div>

        {generatedRecoveryKey && (
          <div className="rounded-2xl border-2 border-amber-400/70 bg-amber-50/70 dark:bg-amber-950/25 p-3.5 space-y-2">
            <p className="text-xs font-bold text-amber-800 dark:text-amber-300">
              你的新緊急救援碼（僅此顯示一次，請立即妥善保管）：
            </p>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2.5 text-center font-mono text-xs sm:text-sm font-bold tracking-wider select-all break-all">
              {generatedRecoveryKey}
            </div>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={async () => {
                  await navigator.clipboard.writeText(generatedRecoveryKey);
                  setCopiedKey(true);
                  setTimeout(() => setCopiedKey(false), 2000);
                }}
                className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-semibold cursor-pointer"
              >
                {copiedKey ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                {copiedKey ? '已複製' : '複製救援碼'}
              </button>
              <button
                type="button"
                onClick={async () => {
                  const text = [
                    '========================================',
                    'Hereon 緊急密碼救援卡（請妥善離線保管）',
                    '========================================',
                    `顯示名稱：${identity.display_name}`,
                    `身分公鑰：${identity.pubkey}`,
                    `產生時間：${new Date().toLocaleString('zh-TW')}`,
                    '',
                    `緊急救援碼：${generatedRecoveryKey}`,
                  ].join('\n');
                  const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
                  await downloadBlobSafely(
                    blob,
                    `hereon-recovery-card-${new Date().toISOString().slice(0, 10)}.txt`,
                  );
                }}
                className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-semibold cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                下載救援卡 (.txt)
              </button>
            </div>
          </div>
        )}

        <form
          onSubmit={async (e) => {
            e.preventDefault();
            let pw = recoveryVerifyPw;
            if (!pw && authCaps.isMobileApp && authCaps.biometricAvailable && authCaps.hasSavedPassword) {
              try {
                pw = await requestBiometricUnlock('驗證指紋以更新救援設定', '確認身分後將儲存密碼提示與安全問題');
              } catch (err) {
                onToast(err instanceof Error ? err.message : '指紋驗證未完成');
                return;
              }
            }
            if (!pw) {
              onToast('請先在上方輸入目前登入密碼');
              return;
            }
            setSavingRecovery(true);
            try {
              const updated = await api.updateRecoveryOptions({
                current_password: pw,
                password_hint: hintInput,
                security_question: secQuestionInput.trim() || undefined,
                security_answer: secAnswerInput.trim() || undefined,
              });
              setRecoveryStatus(updated);
              onRecoveryUpdated?.(updated);
              setSecAnswerInput('');
              setRecoveryVerifyPw('');
              onToast('已更新密碼提示與安全問題設定！');
            } catch (err) {
              onToast(err instanceof Error ? err.message : '儲存救援設定失敗');
            } finally {
              setSavingRecovery(false);
            }
          }}
          className="pt-3 border-t border-[var(--border)] space-y-2.5"
        >
          <p className="text-sm font-semibold">密碼提示與安全提示問題</p>
          <input
            type="text"
            value={hintInput}
            onChange={(e) => setHintInput(e.target.value)}
            placeholder="密碼提示（選填，例如：常用英文名＋紀念年份）"
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="text"
              value={secQuestionInput}
              onChange={(e) => setSecQuestionInput(e.target.value)}
              placeholder="安全問題（例如：第一隻寵物的名字？）"
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
            />
            <input
              type="text"
              value={secAnswerInput}
              onChange={(e) => setSecAnswerInput(e.target.value)}
              placeholder={recoveryStatus?.has_security_question ? '欲修改答案請輸入新答案' : '輸入問題答案'}
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
            />
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="submit"
              disabled={savingRecovery}
              className="rounded-xl bg-[var(--surface-muted)] hover:opacity-85 px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              {savingRecovery ? '儲存中…' : '儲存密碼提示／安全問題'}
            </button>
            {recoveryStatus?.has_security_question && (
              <button
                type="button"
                disabled={savingRecovery}
                onClick={async () => {
                  if (!recoveryVerifyPw) {
                    onToast('請先在上方輸入目前登入密碼再移除安全問題');
                    return;
                  }
                  setSavingRecovery(true);
                  try {
                    const updated = await api.updateRecoveryOptions({
                      current_password: recoveryVerifyPw,
                      clear_security_question: true,
                    });
                    setRecoveryStatus(updated);
                    onRecoveryUpdated?.(updated);
                    setSecQuestionInput('');
                    setSecAnswerInput('');
                    setRecoveryVerifyPw('');
                    onToast('已移除安全提示問題');
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : '移除失敗');
                  } finally {
                    setSavingRecovery(false);
                  }
                }}
                className="rounded-xl border border-[var(--border)] px-3 py-2 text-xs text-red-600 hover:bg-red-500/10 cursor-pointer"
              >
                移除安全問題
              </button>
            )}
          </div>
        </form>
      </section>

      {/* 關於我快捷管理與金鑰備份 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h2 className="font-bold text-base flex items-center gap-2">
              <User className="w-5 h-5 text-[var(--accent)]" />
              關於我（個人基本資料與公開隱私）
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-1">
              目前暱稱：{identity.display_name}。可自訂所在地、生日、專長、興趣等資料，並單獨設定每一項要公開給好友或隱藏。
            </p>
          </div>
          {onOpenAboutMe && (
            <button
              type="button"
              onClick={onOpenAboutMe}
              className="shrink-0 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
            >
              前往設定
            </button>
          )}
        </div>
      </section>

      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">資料備份與換機搬家</h2>
        <form onSubmit={handleExportBackup} className="flex flex-col sm:flex-row gap-2">
          <input
            type="password"
            value={backupPw}
            onChange={(e) => setBackupPw(e.target.value)}
            placeholder="設定備份檔案加密密碼"
            className="flex-1 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <button
            type="submit"
            disabled={busy}
            className="inline-flex items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
          >
            <Download className="w-4 h-4" />
            匯出加密備份
          </button>
        </form>

        <form
          onSubmit={handleRestoreBackup}
          className="pt-3 border-t border-[var(--border)] space-y-2"
        >
          <p className="text-xs text-[var(--text-muted)]">從既有 `.hereon-backup` 檔案還原：</p>
          <div className="flex flex-col sm:flex-row gap-2">
            <input
              type="file"
              accept=".hereon-backup"
              onChange={(e) => setRestoreFile(e.target.files?.[0] || null)}
              className="flex-1 text-xs file:mr-2 file:rounded-lg file:border-0 file:bg-[var(--surface-muted)] file:px-3 file:py-1.5"
            />
            <input
              type="password"
              value={restorePw}
              onChange={(e) => setRestorePw(e.target.value)}
              placeholder="備份解密密碼"
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-1.5 text-xs outline-none"
            />
            <button
              type="submit"
              disabled={busy}
              className="inline-flex items-center justify-center gap-1 rounded-xl border border-[var(--border)] px-3.5 py-1.5 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5" />
              還原
            </button>
          </div>
        </form>
      </section>

      <div className="pt-2">
        <button
          type="button"
          onClick={async () => {
            markManualLogout(true);
            await api.lockIdentity();
            onLocked();
          }}
          className="w-full inline-flex items-center justify-center gap-2 rounded-2xl border border-red-300 dark:border-red-900 py-3 text-sm font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/10 cursor-pointer"
        >
          <LogOut className="w-4 h-4" />
          登出帳號
        </button>
      </div>
    </div>
  );
};
