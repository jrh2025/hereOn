import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  Fingerprint,
  HelpCircle,
  KeyRound,
  LifeBuoy,
  Lock,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import { LanguageSelector } from './LanguageSelector';
import {
  clearLoginCredentials,
  downloadBlobSafely,
  getAuthCapabilities,
  getAutoLoginPassword,
  isManualLogout,
  markManualLogout,
  requestBiometricUnlock,
  saveLoginCredentials,
} from '../mobileBridge';
import type { NodeStatus, RecoveryStatus } from '../types';

interface Props {
  hasIdentity: boolean;
  recovery?: RecoveryStatus;
  onUnlocked: (status: NodeStatus) => void;
  onResetIdentity?: (status: NodeStatus) => void;
}

type ScreenMode = 'main' | 'created_recovery' | 'forgot' | 'restore';
type ForgotMethod = 'recovery_key' | 'security_answer' | 'biometric';

export const UnlockScreen: React.FC<Props> = ({
  hasIdentity,
  recovery,
  onUnlocked,
  onResetIdentity,
}) => {
  const { t, formatDateTime } = useI18n();
  const presetQuestions = [
    t('unlock.presetQ1'),
    t('unlock.presetQ2'),
    t('unlock.presetQ3'),
    t('unlock.presetQ4'),
  ];
  const [caps, setCaps] = useState(() => getAuthCapabilities());
  const [screenMode, setScreenMode] = useState<ScreenMode>('main');
  const [recoveryInfo, setRecoveryInfo] = useState<RecoveryStatus | undefined>(recovery);

  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [showInitRecoveryOpts, setShowInitRecoveryOpts] = useState(false);
  const [initHint, setInitHint] = useState('');
  const [initQuestion, setInitQuestion] = useState('');
  const [initAnswer, setInitAnswer] = useState('');

  // 初次註冊完成後暫存，待使用者備份緊急救援碼後再進入動態牆
  const [issuedRecoveryKey, setIssuedRecoveryKey] = useState('');
  const [pendingUnlockedStatus, setPendingUnlockedStatus] = useState<NodeStatus | null>(null);
  const [copiedRecovery, setCopiedRecovery] = useState(false);

  // 忘記密碼救援表單狀態
  const [forgotMethod, setForgotMethod] = useState<ForgotMethod>('recovery_key');
  const [recoveryCodeInput, setRecoveryCodeInput] = useState('');
  const [secAnswerInput, setSecAnswerInput] = useState('');
  const [recoverNewPw, setRecoverNewPw] = useState('');
  const [recoverConfirmPw, setRecoverConfirmPw] = useState('');
  const [showDangerReset, setShowDangerReset] = useState(false);
  const [resetConfirmText, setResetConfirmText] = useState('');

  // 以初始值決定勾選狀態，不再於每次 render 重置，確保使用者勾選立刻保留
  const [rememberPassword, setRememberPassword] = useState<boolean>(() => {
    const initial = getAuthCapabilities();
    return !hasIdentity || initial.autoLoginEnabled || initial.hasSavedPassword;
  });
  const [enableBiometric, setEnableBiometric] = useState<boolean>(() => {
    return getAuthCapabilities().biometricEnabled;
  });

  const [backupFile, setBackupFile] = useState<File | null>(null);
  const [backupPassword, setBackupPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [autoTrying, setAutoTrying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const autoAttemptedRef = useRef(false);
  const onUnlockedRef = useRef(onUnlocked);
  useEffect(() => {
    onUnlockedRef.current = onUnlocked;
  }, [onUnlocked]);

  useEffect(() => {
    if (recovery) {
      setRecoveryInfo(recovery);
    }
  }, [recovery]);

  const handleBiometricLogin = useCallback(async () => {
    setError(null);
    setNotice(null);
    setLoading(true);
    try {
      const savedPw = await requestBiometricUnlock(
        t('unlock.bioPromptTitle'),
        t('unlock.bioPromptSubtitle'),
      );
      const next = await api.unlockIdentity(savedPw);
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      const msg = err instanceof Error ? err.message : t('bridge.biometricNotPassed');
      const lower = msg.toLowerCase();
      if (
        msg &&
        !msg.includes('改用密碼') &&
        !msg.includes('改用密码') &&
        !msg.includes('取消') &&
        !msg.includes('キャンセル') &&
        !msg.includes('パスワード') &&
        !lower.includes('cancel') &&
        !lower.includes('use password')
      ) {
        setError(msg);
      }
    } finally {
      setLoading(false);
    }
  }, [t]);

  // 僅於進入畫面且 hasIdentity 確定時執行一次自動登入或生物辨識檢查，絕不覆蓋使用者手動勾選狀態
  useEffect(() => {
    if (!hasIdentity || autoAttemptedRef.current || isManualLogout()) {
      return;
    }
    autoAttemptedRef.current = true;
    const freshCaps = getAuthCapabilities();
    setCaps(freshCaps);

    if (freshCaps.biometricEnabled && freshCaps.biometricAvailable && freshCaps.hasSavedPassword) {
      void handleBiometricLogin();
      return;
    }

    if (freshCaps.autoLoginEnabled && freshCaps.hasSavedPassword) {
      const autoPw = getAutoLoginPassword();
      if (autoPw) {
        setAutoTrying(true);
        api
          .unlockIdentity(autoPw)
          .then((next) => {
            markManualLogout(false);
            onUnlockedRef.current(next);
          })
          .catch(() => {
            clearLoginCredentials();
            setCaps(getAuthCapabilities());
            setError(t('unlock.savedPwInvalid'));
          })
          .finally(() => {
            setAutoTrying(false);
          });
      }
    }
  }, [hasIdentity, handleBiometricLogin]);

  const openForgotMode = async () => {
    setError(null);
    setNotice(null);
    setRecoveryCodeInput('');
    setSecAnswerInput('');
    setRecoverNewPw('');
    setRecoverConfirmPw('');
    setShowDangerReset(false);
    setResetConfirmText('');

    const freshCaps = getAuthCapabilities();
    setCaps(freshCaps);

    let latest = recoveryInfo;
    try {
      latest = await api.getRecoveryStatus();
      setRecoveryInfo(latest);
    } catch {
      // 沿用既有狀態
    }

    if (latest?.has_recovery_key) {
      setForgotMethod('recovery_key');
    } else if (latest?.has_security_question) {
      setForgotMethod('security_answer');
    } else if (freshCaps.isMobileApp && freshCaps.biometricAvailable && freshCaps.hasSavedPassword) {
      setForgotMethod('biometric');
    } else {
      setForgotMethod('recovery_key');
    }
    setScreenMode('forgot');
  };

  const handleInitOrUnlock = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (!hasIdentity) {
      if (!displayName.trim()) {
        setError(t('unlock.errNameRequired'));
        return;
      }
      if (password.length < 4) {
        setError(t('unlock.errPwMin'));
        return;
      }
      if (password !== confirmPassword) {
        setError(t('unlock.errPwMismatch'));
        return;
      }
      if ((initQuestion.trim() && !initAnswer.trim()) || (!initQuestion.trim() && initAnswer.trim())) {
        setError(t('unlock.errSecQAPair'));
        return;
      }
    } else if (!password) {
      setError(t('unlock.errPwRequired'));
      return;
    }

    setLoading(true);
    try {
      const next = hasIdentity
        ? await api.unlockIdentity(password)
        : await api.initIdentity(displayName.trim(), password, {
            password_hint: initHint.trim() || undefined,
            security_question: initQuestion.trim() || undefined,
            security_answer: initAnswer.trim() || undefined,
          });

      const bioWanted = caps.isMobileApp && caps.biometricAvailable && enableBiometric;
      if (rememberPassword || bioWanted) {
        saveLoginCredentials(password, rememberPassword, bioWanted);
      } else {
        clearLoginCredentials();
      }
      markManualLogout(false);

      if (!hasIdentity && next.recovery_key) {
        setIssuedRecoveryKey(next.recovery_key);
        setPendingUnlockedStatus(next);
        setScreenMode('created_recovery');
      } else {
        onUnlockedRef.current(next);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : t('common.unknownError'));
    } finally {
      setLoading(false);
    }
  };

  const handleRecoverSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (recoverNewPw.length < 4) {
      setError(t('unlock.errNewPwMin'));
      return;
    }
    if (recoverNewPw !== recoverConfirmPw) {
      setError(t('unlock.errNewPwMismatch'));
      return;
    }

    setLoading(true);
    try {
      if (forgotMethod === 'biometric') {
        const oldSavedPw = await requestBiometricUnlock(
          t('unlock.bioResetTitle'),
          t('unlock.bioResetSubtitle'),
        );
        await api.unlockIdentity(oldSavedPw);
        await api.changePassword(oldSavedPw, recoverNewPw);
        saveLoginCredentials(recoverNewPw, caps.autoLoginEnabled, caps.biometricEnabled);
        markManualLogout(false);
        const fresh = await api.getStatus();
        onUnlockedRef.current(fresh);
        return;
      }

      const secret = forgotMethod === 'recovery_key' ? recoveryCodeInput.trim() : secAnswerInput.trim();
      if (!secret) {
        setError(
          forgotMethod === 'recovery_key'
            ? t('unlock.errRecoveryRequired')
            : t('unlock.errSecARequired'),
        );
        return;
      }

      const next = await api.recoverPassword(forgotMethod, secret, recoverNewPw);
      if (caps.hasSavedPassword) {
        saveLoginCredentials(recoverNewPw, caps.autoLoginEnabled, caps.biometricEnabled);
      }
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : t('unlock.errResetFailed'));
    } finally {
      setLoading(false);
    }
  };

  const handleResetIdentityConfirm = async () => {
    setError(null);
    if (resetConfirmText.trim() !== 'RESET') {
      setError(t('unlock.errResetKeyword'));
      return;
    }
    setLoading(true);
    try {
      const fresh = await api.resetLocalIdentity('RESET');
      clearLoginCredentials();
      markManualLogout(false);
      setCaps(getAuthCapabilities());
      setPassword('');
      setConfirmPassword('');
      setDisplayName('');
      setRecoveryInfo(fresh.recovery);
      setScreenMode('main');
      setNotice(t('unlock.resetSuccessNotice'));
      onResetIdentity?.(fresh);
    } catch (err) {
      setError(err instanceof Error ? err.message : t('unlock.resetFailed'));
    } finally {
      setLoading(false);
    }
  };

  const handleQuickSavedUnlock = async () => {
    const saved = getAutoLoginPassword(true);
    if (!saved) {
      setError(t('unlock.noSavedPw'));
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const next = await api.unlockIdentity(saved);
      markManualLogout(false);
      onUnlockedRef.current(next);
    } catch (err) {
      clearLoginCredentials();
      setCaps(getAuthCapabilities());
      setError(err instanceof Error ? err.message : t('unlock.savedPwInvalid'));
    } finally {
      setLoading(false);
    }
  };

  const handleRestore = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!backupFile) {
      setError(t('unlock.errBackupFile'));
      return;
    }
    if (!backupPassword) {
      setError(t('unlock.errBackupPw'));
      return;
    }
    setLoading(true);
    try {
      await api.restoreBackup(backupFile, backupPassword);
      clearLoginCredentials();
      setNotice(t('unlock.restoreSuccessNotice'));
      setScreenMode('main');
      setTimeout(() => window.location.reload(), 800);
    } catch (err) {
      setError(err instanceof Error ? err.message : t('unlock.restoreFailed'));
    } finally {
      setLoading(false);
    }
  };

  const canBiometricRecover =
    caps.isMobileApp && caps.biometricAvailable && caps.hasSavedPassword;

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-[var(--bg)]">
      <div className="w-full max-w-md rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-6 sm:p-8 shadow-sm">
        <div className="flex items-start justify-between gap-2 mb-5">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-12 h-12 rounded-2xl bg-[var(--accent)] text-white flex items-center justify-center shadow-sm shrink-0">
              <ShieldCheck className="w-7 h-7" />
            </div>
            <div className="min-w-0">
              <h1 className="text-2xl font-bold tracking-tight">{t('app.name')}</h1>
              <p className="text-xs text-[var(--text-muted)]">{t('unlock.subtitle')}</p>
            </div>
          </div>
          <LanguageSelector compact />
        </div>

        {screenMode === 'main' && (
          <div className="mb-6 rounded-2xl bg-[var(--surface-muted)] p-3.5 text-xs leading-relaxed text-[var(--text-muted)] space-y-1">
            <p className="font-semibold text-[var(--text)] flex items-center gap-1.5">
              <Sparkles className="w-3.5 h-3.5 text-[var(--accent)]" />
              {t('unlock.bannerTitle')}
            </p>
            <p>{t('unlock.bannerBody')}</p>
          </div>
        )}

        {autoTrying && (
          <div className="mb-4 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent)]/10 px-3.5 py-2.5 text-sm text-[var(--accent)] font-medium text-center">
            {t('unlock.autoTrying')}
          </div>
        )}

        {error && (
          <div className="mb-4 rounded-xl border border-red-300 bg-red-50 dark:bg-red-950/40 dark:border-red-800 px-3.5 py-2.5 text-sm text-red-700 dark:text-red-300">
            {error}
          </div>
        )}
        {notice && (
          <div className="mb-4 rounded-xl border border-emerald-300 bg-emerald-50 dark:bg-emerald-950/40 px-3.5 py-2.5 text-sm text-emerald-700 dark:text-emerald-300">
            {notice}
          </div>
        )}

        {screenMode === 'created_recovery' && pendingUnlockedStatus && (
          <div className="space-y-4">
            <div className="rounded-2xl border-2 border-amber-400/70 bg-amber-50/70 dark:bg-amber-950/25 p-4 space-y-2.5">
              <div className="flex items-center gap-2 text-amber-800 dark:text-amber-300 font-bold text-sm">
                <LifeBuoy className="w-4 h-4 shrink-0" />
                {t('unlock.recoveryTitle')}
              </div>
              <p className="text-xs text-[var(--text-muted)] leading-relaxed">
                {t('unlock.recoveryDesc')}
              </p>
              <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-3 text-center font-mono text-sm font-bold tracking-wider select-all break-all">
                {issuedRecoveryKey}
              </div>
              <div className="grid grid-cols-2 gap-2 pt-1">
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(issuedRecoveryKey);
                      setCopiedRecovery(true);
                      setTimeout(() => setCopiedRecovery(false), 2000);
                    } catch {
                      setError(t('unlock.copyRecoveryFailed'));
                    }
                  }}
                  className="flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                >
                  {copiedRecovery ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                  {copiedRecovery ? t('common.copied') : t('unlock.copyRecovery')}
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    const id = pendingUnlockedStatus.identity;
                    const text = [
                      '========================================',
                      t('unlock.cardHeader'),
                      '========================================',
                      t('unlock.cardName', { name: id?.display_name || displayName }),
                      t('unlock.cardPubkey', { pubkey: id?.pubkey || '' }),
                      t('unlock.cardTime', {
                        time: formatDateTime(Math.floor(Date.now() / 1000)),
                      }),
                      '',
                      t('unlock.cardKey', { key: issuedRecoveryKey }),
                      '',
                      t('unlock.cardNotesTitle'),
                      t('unlock.cardNote1'),
                      t('unlock.cardNote2'),
                      t('unlock.cardNote3'),
                    ].join('\n');
                    const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
                    await downloadBlobSafely(
                      blob,
                      `hereon-recovery-card-${new Date().toISOString().slice(0, 10)}.txt`,
                    );
                  }}
                  className="flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] py-2 text-xs font-semibold hover:bg-[var(--surface-muted)] cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  {t('unlock.downloadCard')}
                </button>
              </div>
            </div>

            <button
              type="button"
              onClick={() => onUnlockedRef.current(pendingUnlockedStatus)}
              className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-3 text-sm transition cursor-pointer"
            >
              {t('unlock.recoveryDone')}
            </button>
          </div>
        )}

        {screenMode === 'main' && (
          <div className="space-y-4">
            {/* 手機版已保存密碼且系統支援生物辨識時的快速按鈕 */}
            {hasIdentity && caps.isMobileApp && caps.biometricAvailable && caps.hasSavedPassword && (
              <button
                type="button"
                disabled={loading || autoTrying}
                onClick={handleBiometricLogin}
                className="w-full flex items-center justify-center gap-2 rounded-2xl border-2 border-[var(--accent)] bg-[var(--accent)]/10 hover:bg-[var(--accent)]/15 text-[var(--accent)] font-bold py-3 text-sm transition cursor-pointer disabled:opacity-60"
              >
                <Fingerprint className="w-5 h-5" />
                {t('unlock.bioBtn')}
              </button>
            )}

            {/* 若已有記住密碼，提供一鍵快捷登入與清除選項 */}
            {hasIdentity && caps.hasSavedPassword && !caps.biometricEnabled && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={loading || autoTrying}
                  onClick={handleQuickSavedUnlock}
                  className="flex-1 flex items-center justify-center gap-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-700 text-white font-semibold py-2.5 text-xs transition cursor-pointer disabled:opacity-60"
                >
                  <KeyRound className="w-4 h-4" />
                  {t('unlock.quickSavedBtn')}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    clearLoginCredentials();
                    setCaps(getAuthCapabilities());
                    setRememberPassword(false);
                    setEnableBiometric(false);
                    setNotice(t('unlock.savedCleared'));
                  }}
                  title={t('unlock.clearSavedTitle')}
                  className="p-2.5 rounded-xl border border-[var(--border)] text-[var(--text-muted)] hover:text-red-600 hover:bg-red-500/10 cursor-pointer"
                >
                  <Trash2 className="w-4 h-4" />
                </button>
              </div>
            )}

            <form onSubmit={handleInitOrUnlock} className="space-y-4">
              {!hasIdentity && (
                <div>
                  <label className="block text-sm font-medium mb-1.5">
                    {t('unlock.nameLabel')}
                  </label>
                  <input
                    type="text"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder={t('unlock.namePlaceholder')}
                    className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    autoFocus
                  />
                </div>
              )}

              <div>
                <label className="block text-sm font-medium mb-1.5">
                  {hasIdentity ? t('unlock.pwLabelUnlock') : t('unlock.pwLabelInit')}
                </label>
                <div className="relative">
                  <Lock className="w-4 h-4 text-[var(--text-muted)] absolute left-3.5 top-1/2 -translate-y-1/2" />
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={t('unlock.pwPlaceholder')}
                    className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] pl-10 pr-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    autoFocus={hasIdentity && !caps.biometricEnabled && !caps.hasSavedPassword}
                  />
                </div>
              </div>

              {!hasIdentity && (
                <>
                  <div>
                    <label className="block text-sm font-medium mb-1.5">
                      {t('unlock.confirmPwLabel')}
                    </label>
                    <div className="relative">
                      <KeyRound className="w-4 h-4 text-[var(--text-muted)] absolute left-3.5 top-1/2 -translate-y-1/2" />
                      <input
                        type="password"
                        value={confirmPassword}
                        onChange={(e) => setConfirmPassword(e.target.value)}
                        placeholder={t('unlock.confirmPwPlaceholder')}
                        className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] pl-10 pr-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                      />
                    </div>
                  </div>

                  {/* 選填：密碼提示與安全問題 */}
                  <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] overflow-hidden">
                    <button
                      type="button"
                      onClick={() => setShowInitRecoveryOpts((v) => !v)}
                      className="w-full flex items-center justify-between px-3.5 py-2.5 text-xs font-semibold text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer"
                    >
                      <span className="flex items-center gap-1.5">
                        <LifeBuoy className="w-3.5 h-3.5 text-[var(--accent)]" />
                        {t('unlock.optRecoveryToggle')}
                      </span>
                      {showInitRecoveryOpts ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
                    </button>
                    {showInitRecoveryOpts && (
                      <div className="p-3.5 pt-2 border-t border-[var(--border)] space-y-2.5">
                        <p className="text-[11px] text-[var(--text-muted)]">
                          {t('unlock.optRecoveryHintDesc')}
                        </p>
                        <div>
                          <label className="block text-xs font-medium mb-1">
                            {t('unlock.hintLabel')}
                          </label>
                          <input
                            type="text"
                            value={initHint}
                            onChange={(e) => setInitHint(e.target.value)}
                            placeholder={t('unlock.hintPlaceholder')}
                            className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                          />
                        </div>
                        <div>
                          <label className="block text-xs font-medium mb-1">
                            {t('unlock.secQLabel')}
                          </label>
                          <input
                            type="text"
                            value={initQuestion}
                            onChange={(e) => setInitQuestion(e.target.value)}
                            placeholder={t('unlock.secQPlaceholder')}
                            className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                          />
                          <div className="flex flex-wrap gap-1 mt-1.5">
                            {presetQuestions.map((q) => (
                              <button
                                key={q}
                                type="button"
                                onClick={() => setInitQuestion(q)}
                                className="rounded-lg border border-[var(--border)] px-2 py-0.5 text-[10px] text-[var(--text-muted)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
                              >
                                {q}
                              </button>
                            ))}
                          </div>
                        </div>
                        {initQuestion.trim().length > 0 && (
                          <div>
                            <label className="block text-xs font-medium mb-1">
                              {t('unlock.secALabel')}
                            </label>
                            <input
                              type="text"
                              value={initAnswer}
                              onChange={(e) => setInitAnswer(e.target.value)}
                              placeholder={t('unlock.secAPlaceholder')}
                              className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                            />
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                </>
              )}

              {/* 記住密碼與手機指紋／人臉選項 */}
              <div className="rounded-2xl bg-[var(--bg)] border border-[var(--border)] p-3 space-y-2.5">
                <label className="flex items-center gap-2.5 text-xs font-medium cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={rememberPassword}
                    onChange={(e) => setRememberPassword(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent)] cursor-pointer shrink-0"
                  />
                  <span>{t('unlock.rememberPw')}</span>
                </label>

                {caps.isMobileApp && (
                  <div className="pt-2 border-t border-[var(--border)]">
                    <label
                      className={`flex items-center gap-2.5 text-xs font-medium select-none ${
                        caps.biometricAvailable ? 'cursor-pointer' : 'opacity-65 cursor-not-allowed'
                      }`}
                    >
                      <input
                        type="checkbox"
                        disabled={!caps.biometricAvailable}
                        checked={enableBiometric}
                        onChange={(e) => setEnableBiometric(e.target.checked)}
                        className="h-4 w-4 accent-[var(--accent)] cursor-pointer shrink-0"
                      />
                      <span className="flex items-center gap-1">
                        <Fingerprint className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                        {t('unlock.enableBio')}
                      </span>
                    </label>
                    {caps.biometricStatus === 'none_enrolled' && (
                      <p className="mt-1 pl-6 text-[11px] text-amber-600 dark:text-amber-400">
                        {t('unlock.bioNotEnrolled')}
                      </p>
                    )}
                    {caps.biometricStatus === 'unavailable' && (
                      <p className="mt-1 pl-6 text-[11px] text-[var(--text-muted)]">
                        {t('unlock.bioUnavailable')}
                      </p>
                    )}
                  </div>
                )}
              </div>

              <button
                type="submit"
                disabled={loading || autoTrying}
                data-testid="unlock-submit-btn"
                className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-3 text-sm transition active:scale-[0.99] disabled:opacity-60 cursor-pointer"
              >
                {loading
                  ? t('unlock.submitting')
                  : hasIdentity
                    ? t('unlock.submitLogin')
                    : t('unlock.submitInit')}
              </button>

              {hasIdentity && (
                <button
                  type="button"
                  onClick={() => void openForgotMode()}
                  className="w-full flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] py-2.5 text-xs font-semibold text-[var(--accent)] hover:bg-[var(--accent)]/8 transition cursor-pointer"
                >
                  <HelpCircle className="w-3.5 h-3.5" />
                  {t('unlock.forgotBtn')}
                </button>
              )}

              <button
                type="button"
                onClick={() => {
                  setScreenMode('restore');
                  setError(null);
                  setNotice(null);
                }}
                className="w-full flex items-center justify-center gap-2 rounded-xl border border-[var(--border)] py-2.5 text-xs font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] transition cursor-pointer"
              >
                <Upload className="w-3.5 h-3.5" />
                {t('unlock.restoreEntryBtn')}
              </button>
            </form>
          </div>
        )}

        {screenMode === 'forgot' && (
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <button
                type="button"
                onClick={() => {
                  setScreenMode('main');
                  setError(null);
                  setNotice(null);
                }}
                className="inline-flex items-center gap-1 text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text)] cursor-pointer"
              >
                <ArrowLeft className="w-3.5 h-3.5" />
                {t('unlock.backToLogin')}
              </button>
              <span className="text-xs font-bold text-[var(--accent)]">{t('unlock.forgotHeader')}</span>
            </div>

            {recoveryInfo?.password_hint && (
              <div className="rounded-2xl border border-amber-300/70 bg-amber-50/70 dark:bg-amber-950/30 p-3 text-xs space-y-1">
                <p className="font-semibold text-amber-800 dark:text-amber-300">{t('unlock.yourHint')}</p>
                <p className="text-[var(--text)]">{recoveryInfo.password_hint}</p>
              </div>
            )}

            {/* 選擇救援管道頁籤 */}
            <div className="grid grid-cols-2 sm:grid-cols-3 gap-1.5">
              <button
                type="button"
                onClick={() => {
                  setForgotMethod('recovery_key');
                  setError(null);
                }}
                className={`rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                  forgotMethod === 'recovery_key'
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                    : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                }`}
              >
                {t('unlock.methodKey')}
              </button>
              <button
                type="button"
                onClick={() => {
                  setForgotMethod('security_answer');
                  setError(null);
                }}
                className={`rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                  forgotMethod === 'security_answer'
                    ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                    : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                }`}
              >
                {t('unlock.methodSecQ')}
              </button>
              {canBiometricRecover && (
                <button
                  type="button"
                  onClick={() => {
                    setForgotMethod('biometric');
                    setError(null);
                  }}
                  className={`col-span-2 sm:col-span-1 rounded-xl border px-2.5 py-2 text-xs font-semibold transition cursor-pointer ${
                    forgotMethod === 'biometric'
                      ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                      : 'border-[var(--border)] text-[var(--text-muted)] hover:bg-[var(--surface-muted)]'
                  }`}
                >
                  {t('unlock.methodBio')}
                </button>
              )}
            </div>

            <form onSubmit={handleRecoverSubmit} className="space-y-3">
              {forgotMethod === 'recovery_key' && (
                recoveryInfo?.has_recovery_key ? (
                  <div>
                    <label className="block text-xs font-medium mb-1">
                      {t('unlock.inputKeyLabel')}
                    </label>
                    <input
                      type="text"
                      value={recoveryCodeInput}
                      onChange={(e) => setRecoveryCodeInput(e.target.value)}
                      placeholder="HRN1-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
                      className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-xs font-mono uppercase outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                ) : (
                  <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs text-[var(--text-muted)]">
                    {t('unlock.noRecoveryKey')}
                  </div>
                )
              )}

              {forgotMethod === 'security_answer' && (
                recoveryInfo?.has_security_question ? (
                  <div className="space-y-2">
                    <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs">
                      <span className="text-[var(--text-muted)] block mb-0.5">
                        {t('unlock.secQDisplayLabel')}
                      </span>
                      <span className="font-semibold text-[var(--text)]">{recoveryInfo.security_question}</span>
                    </div>
                    <input
                      type="text"
                      value={secAnswerInput}
                      onChange={(e) => setSecAnswerInput(e.target.value)}
                      placeholder={t('unlock.secAInputPlaceholder')}
                      className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                ) : (
                  <div className="rounded-xl bg-[var(--surface-muted)] p-3 text-xs text-[var(--text-muted)]">
                    {t('unlock.noSecQ')}
                  </div>
                )
              )}

              {forgotMethod === 'biometric' && canBiometricRecover && (
                <div className="rounded-xl bg-[var(--accent)]/10 border border-[var(--accent)]/30 p-3 text-xs text-[var(--text)]">
                  {t('unlock.bioRecoverDesc')}
                </div>
              )}

              {((forgotMethod === 'recovery_key' && recoveryInfo?.has_recovery_key) ||
                (forgotMethod === 'security_answer' && recoveryInfo?.has_security_question) ||
                (forgotMethod === 'biometric' && canBiometricRecover)) && (
                <>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="password"
                      value={recoverNewPw}
                      onChange={(e) => setRecoverNewPw(e.target.value)}
                      placeholder={t('unlock.newPwPlaceholder')}
                      className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2.5 text-xs outline-none focus:border-[var(--accent)]"
                    />
                    <input
                      type="password"
                      value={recoverConfirmPw}
                      onChange={(e) => setRecoverConfirmPw(e.target.value)}
                      placeholder={t('unlock.confirmNewPwPlaceholder')}
                      className="rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2.5 text-xs outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={loading}
                    className="w-full rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm transition cursor-pointer disabled:opacity-60"
                  >
                    {loading
                      ? t('unlock.recovering')
                      : forgotMethod === 'biometric'
                        ? t('unlock.recoverBioBtn')
                        : t('unlock.recoverSubmitBtn')}
                  </button>
                </>
              )}
            </form>

            <button
              type="button"
              onClick={() => {
                setScreenMode('restore');
                setError(null);
              }}
              className="w-full flex items-center justify-center gap-1.5 rounded-xl border border-[var(--border)] py-2 text-xs font-medium text-[var(--text-muted)] hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5" />
              {t('unlock.switchToRestore')}
            </button>

            {/* 最後手段：無任何救援方式時安全重置本機空間 */}
            <div className="rounded-2xl border border-red-300/70 dark:border-red-900/70 bg-red-50/40 dark:bg-red-950/20 overflow-hidden">
              <button
                type="button"
                onClick={() => setShowDangerReset((v) => !v)}
                className="w-full flex items-center justify-between px-3.5 py-2.5 text-xs font-semibold text-red-600 dark:text-red-400 cursor-pointer"
              >
                <span className="flex items-center gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5" />
                  {t('unlock.dangerToggle')}
                </span>
                {showDangerReset ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
              </button>
              {showDangerReset && (
                <div className="p-3.5 pt-2 border-t border-red-200 dark:border-red-900/50 space-y-2.5">
                  <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                    {t('unlock.dangerDesc')}
                  </p>
                  <input
                    type="text"
                    value={resetConfirmText}
                    onChange={(e) => setResetConfirmText(e.target.value)}
                    placeholder={t('unlock.dangerPlaceholder')}
                    className="w-full rounded-xl border border-red-300 dark:border-red-800 bg-[var(--surface)] px-3 py-2 text-xs font-mono outline-none"
                  />
                  <button
                    type="button"
                    disabled={loading || resetConfirmText.trim() !== 'RESET'}
                    onClick={handleResetIdentityConfirm}
                    className="w-full rounded-xl bg-red-600 hover:bg-red-700 text-white font-semibold py-2 text-xs cursor-pointer disabled:opacity-45"
                  >
                    {loading ? t('unlock.resetting') : t('unlock.dangerSubmit')}
                  </button>
                </div>
              )}
            </div>
          </div>
        )}

        {screenMode === 'restore' && (
          <form onSubmit={handleRestore} className="space-y-4">
            <div>
              <label className="block text-sm font-medium mb-1.5">
                {t('unlock.restoreFileLabel')}
              </label>
              <label className="flex items-center gap-3 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3 py-2 text-sm cursor-pointer">
                <span className="shrink-0 rounded-lg bg-[var(--surface-muted)] px-3 py-1.5 text-xs font-medium text-[var(--text)]">
                  {t('common.chooseFile')}
                </span>
                <span className="truncate text-xs text-[var(--text-muted)]">
                  {backupFile ? backupFile.name : t('common.noFileChosen')}
                </span>
                <input
                  type="file"
                  accept=".hereon-backup"
                  onChange={(e) => setBackupFile(e.target.files?.[0] || null)}
                  className="hidden"
                />
              </label>
            </div>
            <div>
              <label className="block text-sm font-medium mb-1.5">
                {t('unlock.restorePwLabel')}
              </label>
              <input
                type="password"
                value={backupPassword}
                onChange={(e) => setBackupPassword(e.target.value)}
                placeholder={t('unlock.restorePwPlaceholder')}
                className="w-full rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
              />
            </div>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setScreenMode('main')}
                className="flex-1 rounded-xl border border-[var(--border)] py-2.5 text-sm font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
              >
                {t('common.back')}
              </button>
              <button
                type="submit"
                disabled={loading}
                className="flex-1 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-2.5 text-sm cursor-pointer disabled:opacity-60"
              >
                {loading ? t('unlock.restoring') : t('unlock.restoreSubmit')}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
};
