/**
 * Hereon 前端 AI 操作橋接層：
 * 1. 掛載 `window.HereonAI` 供內建瀏覽器代理、WebView 自動化與外部腳本直接操作 App。
 * 2. 若瀏覽器支援 WebMCP（`navigator.modelContext.registerTool`），自動向網頁型 AI 代理註冊工具。
 */
import { api } from './api';
import type { AiToolDefinition } from './types';

export interface AiBridgeHandlers {
  onNavigateTab: (tab: 'feed' | 'messages' | 'search' | 'peers' | 'about' | 'settings') => void;
  onSetFeedMode: (mode: 'recommended' | 'chronological') => void;
  onRefresh: () => void;
}

interface WebMcpContext {
  registerTool?: (tool: {
    name: string;
    description: string;
    inputSchema: Record<string, unknown>;
    execute: (args: Record<string, unknown>) => Promise<unknown>;
  }) => void;
}

declare global {
  interface Window {
    HereonAI?: {
      version: string;
      listTools: () => Promise<AiToolDefinition[]>;
      callTool: (tool: string, argumentsObj?: Record<string, unknown>) => Promise<unknown>;
      navigate: (tab: 'feed' | 'messages' | 'search' | 'peers' | 'about' | 'settings') => void;
      setFeedMode: (mode: 'recommended' | 'chronological') => void;
    };
  }
}

export function initAiBridge(handlers: AiBridgeHandlers): void {
  const callTool = async (tool: string, argumentsObj: Record<string, unknown> = {}) => {
    const res = await api.callAiTool(tool, argumentsObj);
    handlers.onRefresh();
    return res.result;
  };

  window.HereonAI = {
    version: '1.0.0',
    listTools: async () => {
      const res = await api.listAiTools();
      return res.tools;
    },
    callTool,
    navigate: handlers.onNavigateTab,
    setFeedMode: handlers.onSetFeedMode,
  };

  const navWithMcp = navigator as Navigator & { modelContext?: WebMcpContext };
  if (navWithMcp.modelContext?.registerTool) {
    api
      .listAiTools()
      .then(({ tools }) => {
        for (const t of tools) {
          navWithMcp.modelContext?.registerTool?.({
            name: t.name,
            description: t.description,
            inputSchema: t.inputSchema,
            execute: (args) => callTool(t.name, args),
          });
        }
      })
      .catch(() => {});
  }
}
