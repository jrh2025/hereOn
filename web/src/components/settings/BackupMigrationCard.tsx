import React, { useState } from 'react';
import { Download, Upload } from 'lucide-react';
import { api } from '../../api';
import { useI18n } from '../../i18n';
import { downloadBlobSafely } from '../../mobileBridge';

interface Props {
  onToast: (msg: string) => void;
}

export const BackupMigrationCard: React.FC<Props> = ({ onToast }) => {
  const { t } = useI18n();
  const [backupPw, setBackupPw] = useState('');
  const [restorePw, setRestorePw] = useState('');
  const [restoreFile, setRestoreFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);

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
  );
};
