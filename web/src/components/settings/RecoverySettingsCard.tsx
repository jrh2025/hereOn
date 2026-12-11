import React, { useEffect, useState } from 'react';
import { Check, Copy, Download, LifeBuoy, RefreshCw } from 'lucide-react';
import { api } from '../../api';
import { useI18n } from '../../i18n';
import {
  downloadBlobSafely,
  requestBiometricUnlock,
  type AuthCapabilities,
} from '../../mobileBridge';
import type { IdentityInfo, RecoveryStatus } from '../../types';

interface Props {
  identity: IdentityInfo;
  initialRecovery?: RecoveryStatus;
  authCaps: AuthCapabilities;
  onRecoveryUpdated?: (r: RecoveryStatus) => void;
  onToast: (msg: string) => void;
}

export const RecoverySettingsCard: React.FC<Props> = ({
  identity,
  initialRecovery,
  authCaps,
  onRecoveryUpdated,
  onToast,
}) => {
  const { t, formatDateTime } = useI18n();
  const [recoveryStatus, setRecoveryStatus] = useState<RecoveryStatus | undefined>(
    initialRecovery,
  );
  const [recoveryVerifyPw, setRecoveryVerifyPw] = useState('');
  const [generatedRecoveryKey, setGeneratedRecoveryKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState(false);
  const [hintInput, setHintInput] = useState(initialRecovery?.password_hint ?? '');
  const [secQuestionInput, setSecQuestionInput] = useState(
    initialRecovery?.security_question ?? '',
  );
  const [secAnswerInput, setSecAnswerInput] = useState('');
  const [savingRecovery, setSavingRecovery] = useState(false);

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
    // 僅於元件掛載時拉取最新救援狀態
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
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

      {recoveryStatus &&
        !recoveryStatus.has_recovery_key &&
        !recoveryStatus.has_security_question && (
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
              if (
                !pw &&
                authCaps.isMobileApp &&
                authCaps.biometricAvailable &&
                authCaps.hasSavedPassword
              ) {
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
              {copiedKey ? (
                <Check className="w-3.5 h-3.5 text-emerald-600" />
              ) : (
                <Copy className="w-3.5 h-3.5" />
              )}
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
          if (
            !pw &&
            authCaps.isMobileApp &&
            authCaps.biometricAvailable &&
            authCaps.hasSavedPassword
          ) {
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
  );
};
