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
import { useI18n } from '../i18n';
import { LanguageSelector } from './LanguageSelector';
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
  appVersion?: string;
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
  appVersion,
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
  const { t, formatDateTime } = useI18n();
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
    onToast(next.strict_ephemeral_mode ? t('settings.strictOn') : t('settings.strictOff'));
  };

  const handleToggleCache = async () => {
    const next = await api.updateSettings({
      ...settings,
      cache_peer_posts: !settings.cache_peer_posts,
    });
    onSettingsUpdated(next);
    onToast(next.cache_peer_posts ? t('settings.cacheOn') : t('settings.cacheOff'));
  };

  const handleToggleDirectOnly = async () => {
    const next = await api.updateSettings({
      ...settings,
      direct_only_p2p: !settings.direct_only_p2p,
    });
    onSettingsUpdated(next);
    onToast(t('settings.directOnlyToast'));
  };

  const handleToggleFriendRecommendations = async () => {
    const next = await api.updateSettings({
      ...settings,
      allow_friend_recommendations: !settings.allow_friend_recommendations,
    });
    onSettingsUpdated(next);
    onToast(
      next.allow_friend_recommendations ? t('settings.allowRecOn') : t('settings.allowRecOff'),
    );
  };

  const handleClearCache = async () => {
    const res = await api.clearPeerCache();
    onToast(t('settings.clearedCacheToast', { count: res.removed_posts }));
  };

  const handleExportBackup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!backupPw) {
      onToast(t('settings.exportNeedPw'));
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
      onToast(t('settings.exportSuccessToast'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('settings.exportFailed'));
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreBackup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!restoreFile || !restorePw) {
      onToast(t('settings.restoreNeedBoth'));
      return;
    }
    setBusy(true);
    try {
      await api.restoreBackup(restoreFile, restorePw);
      onToast(t('unlock.restoreSuccessNotice'));
      setTimeout(() => window.location.reload(), 900);
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('settings.restoreFailed'));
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
            {t('settings.mobileRunningTitle')}
          </h2>
          <p className="text-xs text-[var(--text-muted)] leading-relaxed">
            {t('settings.mobileRunningDesc')}
          </p>
        </section>
      ) : (
        <>
          <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-2.5">
            <h2 className="font-bold text-base flex items-center gap-2">
              <Smartphone className="w-5 h-5 text-emerald-600" />
              {t('settings.mobileAvailableTitle')}
            </h2>
            <p className="text-xs text-[var(--text-muted)] leading-relaxed">
              {t('settings.mobileAvailableDesc')}
            </p>
          </section>

          <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5">
            <h2 className="font-bold text-base mb-1 flex items-center gap-2">
              <Smartphone className="w-5 h-5 text-[var(--accent)]" />
              {t('settings.lanTitle')}
            </h2>
            <p className="text-xs text-[var(--text-muted)] mb-4">
              {t('settings.lanDesc')}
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
                      onToast(t('settings.lanRotatedToast'));
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    {t('settings.lanRotateBtn')}
                  </button>
                </div>
              </div>
            ) : (
              <p className="text-xs text-[var(--text-muted)]">
                {t('settings.lanLocalOnly')}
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
          {t('settings.privacyTitle')}
        </h2>

        <label className="flex items-start justify-between gap-4 cursor-pointer">
          <div>
            <p className="text-sm font-semibold">{t('settings.allowRecTitle')}</p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('settings.allowRecDesc')}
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
            <p className="text-sm font-semibold">{t('settings.strictTitle')}</p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('settings.strictDesc')}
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
            <p className="text-sm font-semibold">{t('settings.cacheTitle')}</p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('settings.cacheDesc')}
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
              {t('settings.directOnlyTitle')}
            </p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('settings.directOnlyDesc')}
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
            {t('settings.clearCacheBtn')}
          </button>
        </div>
      </section>

      {/* 外觀、語言與字體縮放 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">{t('settings.appearanceTitle')}</h2>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <p className="text-sm font-medium">{t('app.language')}</p>
            <p className="text-[11px] text-[var(--text-muted)]">{t('app.languageDesc')}</p>
          </div>
          <LanguageSelector />
        </div>

        <div className="flex items-center justify-between pt-3 border-t border-[var(--border)]">
          <span className="text-sm font-medium">{t('settings.themeLabel')}</span>
          <button
            type="button"
            onClick={onToggleDark}
            className="inline-flex items-center gap-2 rounded-xl border border-[var(--border)] px-3.5 py-2 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
          >
            {darkMode ? <Sun className="w-4 h-4 text-amber-400" /> : <Moon className="w-4 h-4" />}
            {darkMode ? t('settings.themeToLight') : t('settings.themeToDark')}
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-[var(--border)]">
          <span className="text-sm font-medium flex items-center gap-1.5">
            <Type className="w-4 h-4" />
            {t('settings.fontSizeLabel')}
          </span>
          <div className="flex gap-1.5">
            {[
              { label: t('settings.fontSmall'), val: 0.9 },
              { label: t('settings.fontNormal'), val: 1 },
              { label: t('settings.fontLarge'), val: 1.12 },
              { label: t('settings.fontXLarge'), val: 1.25 },
            ].map((opt) => (
              <button
                key={opt.val}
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
          {t('settings.authTitle')}
        </h2>

        <div className="space-y-3">
          <label className="flex items-start justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-semibold">{t('settings.autoLoginTitle')}</p>
              <p className="text-xs text-[var(--text-muted)]">
                {t('settings.autoLoginDesc')}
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
                  onToast(t('settings.autoLoginOff'));
                  return;
                }
                if (authCaps.hasSavedPassword) {
                  updateAuthPreferences(true, authCaps.biometricEnabled);
                  setAuthCaps(getAuthCapabilities());
                  onToast(t('settings.autoLoginOn'));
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
                    {t('settings.bioLoginTitle')}
                  </p>
                  <p className="text-xs text-[var(--text-muted)]">
                    {t('settings.bioLoginDesc')}
                  </p>
                  {authCaps.biometricStatus === 'none_enrolled' && (
                    <p className="mt-1 text-[11px] text-amber-600 dark:text-amber-400">
                      {t('settings.bioNotEnrolled')}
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
                      onToast(t('settings.bioOff'));
                      return;
                    }
                    if (authCaps.hasSavedPassword) {
                      updateAuthPreferences(authCaps.autoLoginEnabled, true);
                      setAuthCaps(getAuthCapabilities());
                      onToast(t('settings.bioOn'));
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
                    onToast(t('settings.verifyPwInvalid'));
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
                      ? t('settings.verifyBioSuccess')
                      : t('settings.verifyAutoSuccess'),
                  );
                } catch (err) {
                  onToast(err instanceof Error ? err.message : t('settings.verifyFailed'));
                } finally {
                  setVerifyingAuth(false);
                }
              }}
              className="rounded-2xl border border-[var(--accent)]/40 bg-[var(--bg)] p-3.5 space-y-2.5"
            >
              <p className="text-xs font-medium text-[var(--accent)]">
                {pendingAuthAction === 'bio'
                  ? t('settings.verifyPwPromptBio')
                  : t('settings.verifyPwPromptAuto')}
              </p>
              <div className="flex flex-wrap gap-2">
                <input
                  type="password"
                  value={verifyPwInput}
                  onChange={(e) => setVerifyPwInput(e.target.value)}
                  placeholder={t('settings.verifyPlaceholder')}
                  className="flex-1 min-w-[160px] rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
                  autoFocus
                />
                <button
                  type="button"
                  onClick={() => setPendingAuthAction(null)}
                  className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs text-[var(--text-muted)] cursor-pointer"
                >
                  {t('common.cancel')}
                </button>
                <button
                  type="submit"
                  disabled={verifyingAuth || !verifyPwInput}
                  className="rounded-xl bg-[var(--accent)] text-white px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-50"
                >
                  {verifyingAuth ? t('settings.verifying') : t('settings.confirmEnable')}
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
                  onToast(t('settings.clearSavedToast'));
                }}
                className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3.5 py-2 text-xs font-medium text-red-600 hover:bg-red-500/10 cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
                {t('settings.clearSavedBtn')}
              </button>
            </div>
          )}
        </div>
      </section>

      {/* 變更登入密碼 + 相片上傳最佳化 */}
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">{t('settings.pwMediaTitle')}</h2>

        <label className="flex items-start justify-between gap-4 cursor-pointer">
          <div>
            <p className="text-sm font-semibold">{t('settings.compressTitle')}</p>
            <p className="text-xs text-[var(--text-muted)]">
              {t('settings.compressDesc')}
            </p>
          </div>
          <input
            type="checkbox"
            checked={compressImages}
            onChange={(e) => {
              setCompressImages(e.target.checked);
              setImageCompressionEnabled(e.target.checked);
              onToast(e.target.checked ? t('settings.compressOn') : t('settings.compressOff'));
            }}
            className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
          />
        </label>

        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (!oldPassword) {
              onToast(t('settings.changePwNeedOld'));
              return;
            }
            if (newPassword.length < 4) {
              onToast(t('unlock.errNewPwMin'));
              return;
            }
            if (newPassword !== confirmNewPassword) {
              onToast(t('unlock.errNewPwMismatch'));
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
              onToast(t('settings.changePwSuccess'));
            } catch (err) {
              onToast(err instanceof Error ? err.message : t('settings.changePwFailed'));
            } finally {
              setChangingPw(false);
            }
          }}
          className="pt-3 border-t border-[var(--border)] space-y-2.5"
        >
          <p className="text-sm font-semibold">{t('settings.changePwTitle')}</p>
          <input
            type="password"
            value={oldPassword}
            onChange={(e) => setOldPassword(e.target.value)}
            placeholder={t('settings.oldPwPlaceholder')}
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="password"
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
              placeholder={t('unlock.newPwPlaceholder')}
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
            />
            <input
              type="password"
              value={confirmNewPassword}
              onChange={(e) => setConfirmNewPassword(e.target.value)}
              placeholder={t('unlock.confirmNewPwPlaceholder')}
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
            />
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="submit"
              disabled={changingPw}
              className="rounded-xl bg-[var(--surface-muted)] hover:opacity-85 px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              {changingPw ? t('settings.changingPw') : t('settings.changePwBtn')}
            </button>
            {authCaps.isMobileApp && authCaps.biometricAvailable && authCaps.hasSavedPassword && (
              <button
                type="button"
                disabled={changingPw}
                onClick={async () => {
                  if (newPassword.length < 4) {
                    onToast(t('settings.changePwBioNeedNew'));
                    return;
                  }
                  if (newPassword !== confirmNewPassword) {
                    onToast(t('unlock.errNewPwMismatch'));
                    return;
                  }
                  setChangingPw(true);
                  try {
                    const verifiedOldPw = await requestBiometricUnlock(
                      t('settings.changePwBioTitle'),
                      t('settings.changePwBioSub'),
                    );
                    await api.changePassword(verifiedOldPw, newPassword);
                    saveLoginCredentials(newPassword, authCaps.autoLoginEnabled, authCaps.biometricEnabled);
                    setAuthCaps(getAuthCapabilities());
                    setOldPassword('');
                    setNewPassword('');
                    setConfirmNewPassword('');
                    onToast(t('settings.changePwBioSuccess'));
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : t('settings.changePwFailed'));
                  } finally {
                    setChangingPw(false);
                  }
                }}
                className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--accent)]/50 bg-[var(--accent)]/10 text-[var(--accent)] px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
              >
                <Fingerprint className="w-3.5 h-3.5" />
                {t('settings.changePwBioBtn')}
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
            {t('settings.recoveryTitle')}
          </h2>
          <div className="flex flex-wrap gap-1.5 text-[11px]">
            <span
              className={`rounded-full px-2.5 py-0.5 font-medium ${
                recoveryStatus?.has_recovery_key
                  ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
                  : 'bg-amber-500/15 text-amber-700 dark:text-amber-300'
              }`}
            >
              {recoveryStatus?.has_recovery_key
                ? t('settings.recoveryKeyReady')
                : t('settings.recoveryKeyMissing')}
            </span>
            <span
              className={`rounded-full px-2.5 py-0.5 font-medium ${
                recoveryStatus?.has_security_question
                  ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
                  : 'bg-[var(--surface-muted)] text-[var(--text-muted)]'
              }`}
            >
              {recoveryStatus?.has_security_question
                ? t('settings.secQReady')
                : t('settings.secQMissing')}
            </span>
          </div>
        </div>

        {recoveryStatus && !recoveryStatus.has_recovery_key && !recoveryStatus.has_security_question && (
          <div className="rounded-2xl border border-amber-300/70 bg-amber-50/70 dark:bg-amber-950/30 p-3 text-xs text-amber-800 dark:text-amber-300">
            {t('settings.recoveryWarn')}
          </div>
        )}

        <div className="space-y-2.5">
          <label className="block text-xs font-medium text-[var(--text-muted)]">
            {t('settings.recoveryManagePrompt')}
          </label>
          <input
            type="password"
            value={recoveryVerifyPw}
            onChange={(e) => setRecoveryVerifyPw(e.target.value)}
            placeholder={t('settings.verifyPlaceholder')}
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
                    pw = await requestBiometricUnlock(
                      t('settings.bioGenKeyTitle'),
                      t('settings.bioGenKeySub'),
                    );
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : t('settings.bioNotCompleted'));
                    return;
                  }
                }
                if (!pw) {
                  onToast(t('settings.needCurPw'));
                  return;
                }
                setSavingRecovery(true);
                try {
                  const res = await api.regenerateRecoveryKey(pw);
                  setGeneratedRecoveryKey(res.recovery_key);
                  setRecoveryStatus(res.recovery);
                  onRecoveryUpdated?.(res.recovery);
                  setRecoveryVerifyPw('');
                  onToast(t('settings.newKeyGeneratedToast'));
                } catch (err) {
                  onToast(err instanceof Error ? err.message : t('settings.genKeyFailed'));
                } finally {
                  setSavingRecovery(false);
                }
              }}
              className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              {recoveryStatus?.has_recovery_key
                ? t('settings.regenKeyBtn')
                : t('settings.genKeyBtn')}
            </button>
          </div>
        </div>

        {generatedRecoveryKey && (
          <div className="rounded-2xl border-2 border-amber-400/70 bg-amber-50/70 dark:bg-amber-950/25 p-3.5 space-y-2">
            <p className="text-xs font-bold text-amber-800 dark:text-amber-300">
              {t('settings.newKeyBanner')}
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
                {copiedKey ? t('common.copied') : t('settings.copyKey')}
              </button>
              <button
                type="button"
                onClick={async () => {
                  const text = [
                    '========================================',
                    t('unlock.cardHeader'),
                    '========================================',
                    t('unlock.cardName', { name: identity.display_name }),
                    t('unlock.cardPubkey', { pubkey: identity.pubkey }),
                    t('unlock.cardTime', {
                      time: formatDateTime(Math.floor(Date.now() / 1000)),
                    }),
                    '',
                    t('unlock.cardKey', { key: generatedRecoveryKey }),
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
                {t('unlock.downloadCard')}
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
                pw = await requestBiometricUnlock(
                  t('settings.bioUpdateRecoveryTitle'),
                  t('settings.bioUpdateRecoverySub'),
                );
              } catch (err) {
                onToast(err instanceof Error ? err.message : t('settings.bioNotCompleted'));
                return;
              }
            }
            if (!pw) {
              onToast(t('settings.needCurPwAbove'));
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
              onToast(t('settings.recoveryOptsSavedToast'));
            } catch (err) {
              onToast(err instanceof Error ? err.message : t('settings.recoveryOptsFailed'));
            } finally {
              setSavingRecovery(false);
            }
          }}
          className="pt-3 border-t border-[var(--border)] space-y-2.5"
        >
          <p className="text-sm font-semibold">{t('settings.hintAndSecQTitle')}</p>
          <input
            type="text"
            value={hintInput}
            onChange={(e) => setHintInput(e.target.value)}
            placeholder={t('settings.hintPlaceholder')}
            className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="text"
              value={secQuestionInput}
              onChange={(e) => setSecQuestionInput(e.target.value)}
              placeholder={t('settings.secQPlaceholder')}
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
            />
            <input
              type="text"
              value={secAnswerInput}
              onChange={(e) => setSecAnswerInput(e.target.value)}
              placeholder={
                recoveryStatus?.has_security_question
                  ? t('settings.secAEditPlaceholder')
                  : t('settings.secANewPlaceholder')
              }
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-xs outline-none focus:border-[var(--accent)]"
            />
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="submit"
              disabled={savingRecovery}
              className="rounded-xl bg-[var(--surface-muted)] hover:opacity-85 px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              {savingRecovery ? t('common.saving') : t('settings.saveRecoveryOptsBtn')}
            </button>
            {recoveryStatus?.has_security_question && (
              <button
                type="button"
                disabled={savingRecovery}
                onClick={async () => {
                  if (!recoveryVerifyPw) {
                    onToast(t('settings.needCurPwRemoveSecQ'));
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
                    onToast(t('settings.secQRemovedToast'));
                  } catch (err) {
                    onToast(err instanceof Error ? err.message : t('settings.removeFailed'));
                  } finally {
                    setSavingRecovery(false);
                  }
                }}
                className="rounded-xl border border-[var(--border)] px-3 py-2 text-xs text-red-600 hover:bg-red-500/10 cursor-pointer"
              >
                {t('settings.removeSecQBtn')}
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
              {t('nav.aboutTitle')}
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-1">
              {t('settings.aboutSummaryDesc', { name: identity.display_name })}
            </p>
          </div>
          {onOpenAboutMe && (
            <button
              type="button"
              onClick={onOpenAboutMe}
              className="shrink-0 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
            >
              {t('settings.goToSettings')}
            </button>
          )}
        </div>
      </section>

      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4">
        <h2 className="font-bold text-base">{t('settings.backupTitle')}</h2>
        <form onSubmit={handleExportBackup} className="flex flex-col sm:flex-row gap-2">
          <input
            type="password"
            value={backupPw}
            onChange={(e) => setBackupPw(e.target.value)}
            placeholder={t('settings.backupPwPlaceholder')}
            className="flex-1 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <button
            type="submit"
            disabled={busy}
            className="inline-flex items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] text-white px-4 py-2 text-xs font-semibold cursor-pointer"
          >
            <Download className="w-4 h-4" />
            {t('settings.exportBackupBtn')}
          </button>
        </form>

        <form
          onSubmit={handleRestoreBackup}
          className="pt-3 border-t border-[var(--border)] space-y-2"
        >
          <p className="text-xs text-[var(--text-muted)]">{t('settings.restoreDesc')}</p>
          <div className="flex flex-col sm:flex-row gap-2">
            <label className="flex-1 flex items-center gap-2.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5 text-xs cursor-pointer min-w-0">
              <span className="shrink-0 rounded-lg bg-[var(--surface-muted)] px-3 py-1 font-medium text-[var(--text)]">
                {t('common.chooseFile')}
              </span>
              <span className="truncate text-[var(--text-muted)]">
                {restoreFile ? restoreFile.name : t('common.noFileChosen')}
              </span>
              <input
                type="file"
                accept=".hereon-backup"
                onChange={(e) => setRestoreFile(e.target.files?.[0] || null)}
                className="hidden"
              />
            </label>
            <input
              type="password"
              value={restorePw}
              onChange={(e) => setRestorePw(e.target.value)}
              placeholder={t('settings.restorePwPlaceholder')}
              className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-1.5 text-xs outline-none"
            />
            <button
              type="submit"
              disabled={busy}
              className="inline-flex items-center justify-center gap-1 rounded-xl border border-[var(--border)] px-3.5 py-1.5 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5" />
              {t('settings.restoreBtn')}
            </button>
          </div>
        </form>
      </section>

      <div className="pt-2 space-y-2">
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
          {t('settings.logoutBtn')}
        </button>
        <p className="text-center text-[11px] text-[var(--text-muted)]">
          {t('settings.versionLabel', { version: appVersion || '0.1.0' })}
        </p>
      </div>
    </div>
  );
};
