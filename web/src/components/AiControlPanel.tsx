import React, { useCallback, useEffect, useState } from 'react';
import { Bot, CheckCircle2, Copy, KeyRound, Play, RefreshCw, XCircle } from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type { AiConfigResponse, AppSettings } from '../types';

interface Props {
  settings: AppSettings;
  onSettingsUpdated: (next: AppSettings) => void;
  onChanged: () => void;
  onToast: (msg: string) => void;
}

export const AiControlPanel: React.FC<Props> = ({
  settings,
  onSettingsUpdated,
  onChanged,
  onToast,
}) => {
  const { t } = useI18n();
  const [config, setConfig] = useState<AiConfigResponse | null>(null);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [aiResult, setAiResult] = useState<string | null>(null);
  const [busyTool, setBusyTool] = useState<string | null>(null);

  const loadConfig = useCallback(() => {
    api
      .getAiConfig()
      .then(setConfig)
      .catch(() => {});
  }, []);

  useEffect(() => {
    loadConfig();
  }, [loadConfig]);

  const handleToggleAi = async () => {
    const next = await api.updateSettings({
      ...settings,
      ai_control_enabled: !settings.ai_control_enabled,
    });
    onSettingsUpdated(next);
    loadConfig();
    onToast(next.ai_control_enabled ? t('ai.enabledToast') : t('ai.disabledToast'));
  };

  const handleQuickDemo = async (
    tool: string,
    args: Record<string, unknown>,
    label: string,
  ) => {
    setBusyTool(tool);
    try {
      const res = await api.callAiTool(tool, args);
      const summary =
        typeof res.result?.summary === 'string'
          ? res.result.summary
          : t('ai.doneFallback', { label });
      setAiResult(JSON.stringify(res.result, null, 2));
      onToast(t('ai.toastPrefix', { summary }));
      loadConfig();
      onChanged();
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('common.unknownError'));
    } finally {
      setBusyTool(null);
    }
  };

  const copyText = async (text: string, msg: string) => {
    await navigator.clipboard.writeText(text);
    onToast(msg);
  };

  return (
    <section
      data-testid="ai-control-panel"
      className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-4"
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="font-bold text-base flex items-center gap-2">
            <Bot className="w-5 h-5 text-[var(--accent)]" />
            {t('ai.title')}
          </h2>
          <p className="text-xs text-[var(--text-muted)] mt-1 leading-relaxed">
            {t('ai.desc')}
          </p>
        </div>
        <input
          type="checkbox"
          aria-label={t('ai.toggleAria')}
          checked={settings.ai_control_enabled}
          onChange={handleToggleAi}
          className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
        />
      </div>

      {/* 立即體驗 AI 工具動作 */}
      <div className="rounded-2xl bg-[var(--bg)] p-3.5 space-y-2.5">
        <p className="text-xs font-semibold">{t('ai.tryTitle')}</p>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() =>
              handleQuickDemo(
                'hereon_get_feed',
                { mode: 'recommended', limit: 5 },
                t('ai.demoFeedLabel'),
              )
            }
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            {t('ai.demoFeedBtn')}
          </button>
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() => handleQuickDemo('hereon_list_friends', {}, t('ai.demoFriendsLabel'))}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            {t('ai.demoFriendsBtn')}
          </button>
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() => handleQuickDemo('hereon_get_overview', {}, t('ai.demoOverviewLabel'))}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            {t('ai.demoOverviewBtn')}
          </button>
        </div>

        {aiResult && (
          <pre className="rounded-xl bg-[var(--surface-muted)] p-2.5 text-[11px] font-mono overflow-x-auto max-h-40 whitespace-pre-wrap">
            {aiResult}
          </pre>
        )}
      </div>

      {/* 連接外部 AI 助手的簡易設定資訊 */}
      {config && (
        <div className="space-y-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => setShowAdvanced((v) => !v)}
              className="text-xs font-semibold text-[var(--accent)] underline cursor-pointer"
            >
              {showAdvanced ? t('ai.hideConfig') : t('ai.showConfig')}
            </button>
            <button
              type="button"
              onClick={() => copyText(config.mcp_config_json, t('ai.copiedConfigToast'))}
              className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Copy className="w-3.5 h-3.5 text-[var(--accent)]" />
              {t('ai.copyConfig')}
            </button>
          </div>

          {showAdvanced && (
            <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-2.5 text-xs">
              <div>
                <p className="text-[var(--text-muted)] mb-1">{t('ai.endpointLabel')}</p>
                <div className="rounded-xl bg-[var(--surface-muted)] p-2 font-mono break-all text-[11px]">
                  {config.mcp_url}
                </div>
              </div>
              <div>
                <div className="flex items-center justify-between mb-1">
                  <span className="text-[var(--text-muted)] flex items-center gap-1">
                    <KeyRound className="w-3 h-3" />
                    {t('ai.tokenLabel')}
                  </span>
                  <button
                    type="button"
                    onClick={async () => {
                      await api.rotateAiToken();
                      loadConfig();
                      onToast(t('ai.rotatedTokenToast'));
                    }}
                    className="inline-flex items-center gap-1 text-[11px] text-[var(--accent)] hover:underline cursor-pointer"
                  >
                    <RefreshCw className="w-3 h-3" />
                    {t('ai.rotateToken')}
                  </button>
                </div>
                <div className="rounded-xl bg-[var(--surface-muted)] p-2 font-mono break-all text-[11px]">
                  {config.token}
                </div>
              </div>
              <div>
                <p className="text-[var(--text-muted)] mb-1">{t('ai.mcpJsonLabel')}</p>
                <pre className="rounded-xl bg-[var(--surface-muted)] p-2.5 font-mono text-[11px] overflow-x-auto">
                  {config.mcp_config_json}
                </pre>
              </div>
            </div>
          )}

          {/* AI 操作透明紀錄 */}
          {config.logs.length > 0 && (
            <div className="pt-2 border-t border-[var(--border)] space-y-1.5">
              <p className="text-xs font-semibold">
                {t('ai.logsTitle', { count: config.logs.length })}
              </p>
              <div className="space-y-1 max-h-40 overflow-y-auto">
                {config.logs.slice(0, 8).map((log) => (
                  <div
                    key={log.id}
                    className="flex items-center justify-between gap-2 rounded-xl bg-[var(--bg)] px-3 py-1.5 text-[11px]"
                  >
                    <span className="inline-flex items-center gap-1.5 min-w-0">
                      {log.success ? (
                        <CheckCircle2 className="w-3.5 h-3.5 text-emerald-600 shrink-0" />
                      ) : (
                        <XCircle className="w-3.5 h-3.5 text-red-500 shrink-0" />
                      )}
                      <span className="truncate">{log.summary}</span>
                    </span>
                    <span className="font-mono text-[10px] text-[var(--text-muted)] shrink-0">
                      {log.tool}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
};
