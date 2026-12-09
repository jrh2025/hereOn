import React, { useCallback, useEffect, useState } from 'react';
import { Bot, CheckCircle2, Copy, KeyRound, Play, RefreshCw, XCircle } from 'lucide-react';
import { api } from '../api';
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
    onToast(
      next.ai_control_enabled
        ? '已允許你信任的 AI 助手協助操作 Hereon'
        : '已暫停外部 AI 助手操作權限',
    );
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
        typeof res.result?.summary === 'string' ? res.result.summary : `已完成「${label}」`;
      setAiResult(JSON.stringify(res.result, null, 2));
      onToast(`AI 助手：${summary}`);
      loadConfig();
      onChanged();
    } catch (err) {
      onToast(err instanceof Error ? err.message : '操作失敗');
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
            讓 AI 助手幫你操作 Hereon
          </h2>
          <p className="text-xs text-[var(--text-muted)] mt-1 leading-relaxed">
            開啟後，你信任的 AI 助手（例如電腦或手機上的 AI 工具）可以直接幫你讀動態、找朋友推薦、發貼文或調整喜好；隨時可一鍵關閉。
          </p>
        </div>
        <input
          type="checkbox"
          aria-label="允許 AI 助手操作本 App"
          checked={settings.ai_control_enabled}
          onChange={handleToggleAi}
          className="mt-1 h-5 w-5 accent-[var(--accent)] cursor-pointer shrink-0"
        />
      </div>

      {/* 立即體驗 AI 工具動作 */}
      <div className="rounded-2xl bg-[var(--bg)] p-3.5 space-y-2.5">
        <p className="text-xs font-semibold">試試讓 AI 立即幫你做一件事：</p>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() =>
              handleQuickDemo('hereon_get_feed', { mode: 'recommended', limit: 5 }, '整理推薦動態')
            }
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            整理為你推薦動態
          </button>
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() => handleQuickDemo('hereon_list_friends', {}, '查看好友與推薦名單')}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            查看好友與可能認識的人
          </button>
          <button
            type="button"
            disabled={busyTool !== null || !settings.ai_control_enabled}
            onClick={() => handleQuickDemo('hereon_get_overview', {}, '檢查帳號總覽')}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer disabled:opacity-50"
          >
            <Play className="w-3 h-3 text-[var(--accent)]" />
            檢查目前狀態摘要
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
              {showAdvanced ? '收起 AI 連線設定資訊' : '連接外部 AI 助手（MCP / API 設定）'}
            </button>
            <button
              type="button"
              onClick={() => copyText(config.mcp_config_json, '已複製 AI 助手連線設定')}
              className="inline-flex items-center gap-1 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              <Copy className="w-3.5 h-3.5 text-[var(--accent)]" />
              一鍵複製設定
            </button>
          </div>

          {showAdvanced && (
            <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-2.5 text-xs">
              <div>
                <p className="text-[var(--text-muted)] mb-1">AI 工具連線網址：</p>
                <div className="rounded-xl bg-[var(--surface-muted)] p-2 font-mono break-all text-[11px]">
                  {config.mcp_url}
                </div>
              </div>
              <div>
                <div className="flex items-center justify-between mb-1">
                  <span className="text-[var(--text-muted)] flex items-center gap-1">
                    <KeyRound className="w-3 h-3" />
                    專屬安全金鑰：
                  </span>
                  <button
                    type="button"
                    onClick={async () => {
                      await api.rotateAiToken();
                      loadConfig();
                      onToast('已更新 AI 安全金鑰，舊金鑰將失效');
                    }}
                    className="inline-flex items-center gap-1 text-[11px] text-[var(--accent)] hover:underline cursor-pointer"
                  >
                    <RefreshCw className="w-3 h-3" />
                    重新產生金鑰
                  </button>
                </div>
                <div className="rounded-xl bg-[var(--surface-muted)] p-2 font-mono break-all text-[11px]">
                  {config.token}
                </div>
              </div>
              <div>
                <p className="text-[var(--text-muted)] mb-1">貼入 AI 助手設定檔（MCP）：</p>
                <pre className="rounded-xl bg-[var(--surface-muted)] p-2.5 font-mono text-[11px] overflow-x-auto">
                  {config.mcp_config_json}
                </pre>
              </div>
            </div>
          )}

          {/* AI 操作透明紀錄 */}
          {config.logs.length > 0 && (
            <div className="pt-2 border-t border-[var(--border)] space-y-1.5">
              <p className="text-xs font-semibold">最近 AI 幫你執行的紀錄（{config.logs.length}）：</p>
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
