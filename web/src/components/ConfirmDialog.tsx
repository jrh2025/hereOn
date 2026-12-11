import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react';
import { AlertTriangle, HelpCircle, X } from 'lucide-react';
import { useI18n } from '../i18n';

export interface ConfirmOptions {
  title?: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: 'danger' | 'default';
}

type ConfirmFn = (options: ConfirmOptions) => Promise<boolean>;

interface PendingConfirm {
  options: ConfirmOptions;
  resolve: (confirmed: boolean) => void;
}

const ConfirmContext = createContext<ConfirmFn | null>(null);

export const ConfirmProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const { t } = useI18n();
  const [pending, setPending] = useState<PendingConfirm | null>(null);
  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);
  const confirmBtnRef = useRef<HTMLButtonElement | null>(null);
  const titleId = useId();
  const descId = useId();

  const closeWith = useCallback((result: boolean) => {
    setPending((prev) => {
      if (prev) prev.resolve(result);
      return null;
    });
  }, []);

  const confirm = useCallback<ConfirmFn>((options) => {
    return new Promise<boolean>((resolve) => {
      setPending((prev) => {
        if (prev) prev.resolve(false);
        return { options, resolve };
      });
    });
  }, []);

  useEffect(() => {
    if (!pending) return;
    const isDanger = pending.options.tone === 'danger';
    const focusTimer = window.setTimeout(() => {
      if (isDanger) {
        cancelBtnRef.current?.focus();
      } else {
        confirmBtnRef.current?.focus();
      }
    }, 0);
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        closeWith(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.clearTimeout(focusTimer);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [pending, closeWith]);

  const isDanger = pending?.options.tone === 'danger';

  return (
    <ConfirmContext.Provider value={confirm}>
      {children}
      {pending && (
        <div
          role="alertdialog"
          aria-modal="true"
          aria-labelledby={titleId}
          aria-describedby={descId}
          onClick={() => closeWith(false)}
          className="fixed inset-0 z-50 bg-black/55 backdrop-blur-[2px] flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-sm rounded-3xl border border-[var(--border)] bg-[var(--surface)] shadow-2xl p-5 space-y-4"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <div
                  className={`w-9 h-9 rounded-2xl flex items-center justify-center shrink-0 ${
                    isDanger
                      ? 'bg-red-500/12 text-red-600'
                      : 'bg-[var(--accent)]/12 text-[var(--accent)]'
                  }`}
                >
                  {isDanger ? (
                    <AlertTriangle className="w-4.5 h-4.5" />
                  ) : (
                    <HelpCircle className="w-4.5 h-4.5" />
                  )}
                </div>
                <h2 id={titleId} className="font-bold text-base text-[var(--text)] leading-snug">
                  {pending.options.title || t('common.confirmTitle')}
                </h2>
              </div>
              <button
                type="button"
                onClick={() => closeWith(false)}
                aria-label={t('common.close')}
                className="p-1.5 rounded-full hover:bg-[var(--surface-muted)] text-[var(--text-muted)] cursor-pointer shrink-0"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <p id={descId} className="text-sm text-[var(--text-muted)] leading-relaxed whitespace-pre-line">
              {pending.options.message}
            </p>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                ref={cancelBtnRef}
                type="button"
                onClick={() => closeWith(false)}
                className="rounded-xl border border-[var(--border)] bg-[var(--bg)] hover:bg-[var(--surface-muted)] px-4 py-2 text-xs font-semibold text-[var(--text)] cursor-pointer"
              >
                {pending.options.cancelLabel || t('common.cancel')}
              </button>
              <button
                ref={confirmBtnRef}
                type="button"
                onClick={() => closeWith(true)}
                className={`rounded-xl px-4 py-2 text-xs font-semibold text-white cursor-pointer ${
                  isDanger
                    ? 'bg-red-600 hover:bg-red-700'
                    : 'bg-[var(--accent)] hover:bg-[var(--accent-hover)]'
                }`}
              >
                {pending.options.confirmLabel ||
                  (isDanger ? t('common.delete') : t('common.confirm'))}
              </button>
            </div>
          </div>
        </div>
      )}
    </ConfirmContext.Provider>
  );
};

export function useConfirm(): ConfirmFn {
  const ctx = useContext(ConfirmContext);
  if (!ctx) {
    throw new Error('useConfirm must be used inside ConfirmProvider');
  }
  return ctx;
}
