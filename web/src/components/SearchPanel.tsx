import React, { useState } from 'react';
import { Clock, Film, Image as ImageIcon, Search, Sparkles, User, X } from 'lucide-react';
import { api } from '../api';
import type { FeedItem, PeerWithStatus } from '../types';
import { PostCard } from './PostCard';

interface Props {
  ownPubkey: string;
  peers?: PeerWithStatus[];
  avatarMap?: Record<string, string | null | undefined>;
  onOpenAuthor?: (pubkey: string) => void;
}

const HISTORY_KEY = 'hereon_search_history_v1';

function loadSearchHistory(): string[] {
  try {
    const raw = localStorage.getItem(HISTORY_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((s) => typeof s === 'string').slice(0, 8) : [];
  } catch {
    return [];
  }
}

function saveSearchHistory(list: string[]) {
  try {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(list.slice(0, 8)));
  } catch {
    // ignore
  }
}

export const SearchPanel: React.FC<Props> = ({
  ownPubkey,
  peers = [],
  avatarMap = {},
  onOpenAuthor,
}) => {
  const [query, setQuery] = useState('');
  const [mediaType, setMediaType] = useState<'all' | 'image' | 'video' | 'media'>('all');
  const [authorPubkey, setAuthorPubkey] = useState<string>('');
  const [days, setDays] = useState<number>(0);
  const [history, setHistory] = useState<string[]>(() => loadSearchHistory());
  const [results, setResults] = useState<FeedItem[] | null>(null);
  const [searching, setSearching] = useState(false);

  const acceptedPeers = peers.filter((p) => p.peer.relationship === 'accepted');

  const executeSearch = async (opts?: {
    q?: string;
    mt?: 'all' | 'image' | 'video' | 'media';
    author?: string;
    d?: number;
  }) => {
    const cleanQ = (opts?.q ?? query).trim();
    const useMt = opts?.mt ?? mediaType;
    const useAuthor = opts?.author ?? authorPubkey;
    const useDays = opts?.d ?? days;

    const hasFilter = useMt !== 'all' || Boolean(useAuthor) || useDays > 0;
    if (!cleanQ && !hasFilter) {
      setResults(null);
      return;
    }

    if (cleanQ) {
      const nextHist = [cleanQ, ...history.filter((h) => h !== cleanQ)].slice(0, 8);
      setHistory(nextHist);
      saveSearchHistory(nextHist);
    }

    setSearching(true);
    try {
      const res = await api.searchPosts({
        q: cleanQ || undefined,
        media_type: useMt !== 'all' ? useMt : undefined,
        author_pubkey: useAuthor || undefined,
        days: useDays > 0 ? useDays : undefined,
        limit: 120,
      });
      setResults(res.items);
    } finally {
      setSearching(false);
    }
  };

  const runSearch = async (e?: React.FormEvent) => {
    e?.preventDefault();
    await executeSearch();
  };

  return (
    <div className="space-y-4">
      <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-5 space-y-3">
        <div>
          <h2 className="font-bold text-base mb-1 flex items-center gap-2">
            <Search className="w-5 h-5 text-[var(--accent)]" />
            進階搜尋貼文、相片與話題
          </h2>
          <p className="text-xs text-[var(--text-muted)] flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5 text-[var(--verified)]" />
            可依關鍵字、相片／影片類型、指定好友或日期範圍搜尋，搜尋紀錄僅留在自己裝置上。
          </p>
        </div>

        <form onSubmit={runSearch} className="flex gap-2">
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="輸入關鍵字或網址（留空可只用下方篩選找出相片／影片）…"
            className="flex-1 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-3.5 py-2.5 text-sm outline-none focus:border-[var(--accent)]"
          />
          <button
            type="submit"
            disabled={searching}
            className="rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2.5 text-sm font-semibold cursor-pointer shrink-0"
          >
            {searching ? '搜尋中…' : '搜尋'}
          </button>
        </form>

        {/* 篩選條件列 */}
        <div className="pt-1 space-y-2">
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                { id: 'all', label: '全部類型', icon: Search },
                { id: 'image', label: '只看相片', icon: ImageIcon },
                { id: 'video', label: '只看影片', icon: Film },
                { id: 'media', label: '相片＋影片', icon: Sparkles },
              ] as const
            ).map((opt) => {
              const Icon = opt.icon;
              const active = mediaType === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => {
                    setMediaType(opt.id);
                    if (opt.id !== 'all' || query.trim() || authorPubkey || days > 0) {
                      void executeSearch({ mt: opt.id });
                    }
                  }}
                  className={`inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium border cursor-pointer transition ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent)] text-white'
                      : 'border-[var(--border)] bg-[var(--bg)] text-[var(--text-muted)] hover:border-[var(--accent)]/50'
                  }`}
                >
                  <Icon className="w-3 h-3" />
                  {opt.label}
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-2 text-xs">
            <label className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5">
              <User className="w-3.5 h-3.5 text-[var(--accent)]" />
              <select
                value={authorPubkey}
                onChange={(e) => {
                  const val = e.target.value;
                  setAuthorPubkey(val);
                  if (val || query.trim() || mediaType !== 'all' || days > 0) {
                    void executeSearch({ author: val });
                  }
                }}
                className="bg-transparent outline-none cursor-pointer"
              >
                <option value="">所有作者</option>
                <option value={ownPubkey}>只看我的貼文</option>
                {acceptedPeers.map((p) => (
                  <option key={p.peer.peer_pubkey} value={p.peer.peer_pubkey}>
                    {p.peer.alias}
                  </option>
                ))}
              </select>
            </label>

            <label className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--bg)] px-2.5 py-1.5">
              <Clock className="w-3.5 h-3.5 text-[var(--accent)]" />
              <select
                value={days}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  setDays(val);
                  if (val > 0 || query.trim() || mediaType !== 'all' || authorPubkey) {
                    void executeSearch({ d: val });
                  }
                }}
                className="bg-transparent outline-none cursor-pointer"
              >
                <option value={0}>不限時間</option>
                <option value={7}>最近 7 天</option>
                <option value={30}>最近 30 天</option>
                <option value={90}>最近 90 天</option>
              </select>
            </label>
          </div>
        </div>

        {/* 近期搜尋紀錄 */}
        {history.length > 0 && (
          <div className="pt-2 border-t border-[var(--border)] flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] text-[var(--text-muted)]">最近搜尋：</span>
            {history.map((term) => (
              <button
                key={term}
                type="button"
                onClick={() => {
                  setQuery(term);
                  void executeSearch({ q: term });
                }}
                className="rounded-full bg-[var(--surface-muted)] hover:opacity-80 px-2.5 py-0.5 text-[11px] font-medium cursor-pointer"
              >
                {term}
              </button>
            ))}
            <button
              type="button"
              onClick={() => {
                setHistory([]);
                saveSearchHistory([]);
              }}
              title="清除搜尋紀錄"
              className="p-1 text-[var(--text-muted)] hover:text-red-500 cursor-pointer"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
        )}
      </div>

      {results && (
        <div className="space-y-3">
          <p className="text-xs text-[var(--text-muted)] px-1">
            找到 {results.length} 筆符合條件的貼文
          </p>
          {results.length === 0 ? (
            <div className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-8 text-center text-sm text-[var(--text-muted)]">
              找不到符合條件的貼文（可試試調整關鍵字、時間範圍，或等好友上線後重新整理再搜一次）。
            </div>
          ) : (
            results.map((item) => (
              <PostCard
                key={item.post.post_id}
                item={item}
                ownPubkey={ownPubkey}
                authorAvatarId={avatarMap[item.post.author_pubkey]}
                onRefresh={() => void executeSearch()}
                onOpenAuthor={onOpenAuthor}
              />
            ))
          )}
        </div>
      )}
    </div>
  );
};
