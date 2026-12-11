import { useEffect } from 'react';
import { api } from '../api';
import { useI18n } from '../i18n';

interface UseNodeEventsOptions {
  unlocked: boolean;
  onRefreshData: () => Promise<void>;
  onRefreshUnreadDm: () => Promise<void>;
  onBumpNonce: () => void;
  onToast: (msg: string) => void;
}

/**
 * 統一訂閱後端 `/api/events` SSE 即時推播，並於頁面回到前景時主動喚醒 P2P 重連。
 */
export function useNodeEvents({
  unlocked,
  onRefreshData,
  onRefreshUnreadDm,
  onBumpNonce,
  onToast,
}: UseNodeEventsOptions): void {
  const { t } = useI18n();

  useEffect(() => {
    if (!unlocked) return;
    const es = new EventSource('/api/events');
    es.onmessage = (ev) => {
      try {
        const data = JSON.parse(ev.data);
        if (data.event === 'peer_offline' && data.cleared_ephemeral) {
          onToast(t('toast.peerOfflineCleared'));
        } else if (data.event === 'peer_online') {
          onToast(t('toast.peerOnline'));
        } else if (data.event === 'friend_request_received') {
          onToast(
            t('toast.friendRequestReceived', {
              name: data.from_name || t('common.newFriendFallback'),
            }),
          );
        } else if (data.event === 'friend_request_accepted') {
          onToast(
            t('toast.friendRequestAccepted', {
              name: data.display_name || t('common.friendFallback'),
            }),
          );
        } else if (data.event === 'direct_message_received') {
          const rawPreview = typeof data.preview === 'string' ? data.preview : '';
          const displayPreview =
            !rawPreview || rawPreview === '[相片／影片訊息]'
              ? t('messages.mediaPreview')
              : rawPreview;
          onToast(
            t('toast.dmReceived', {
              name: data.from_name || t('common.friendFallback'),
              preview: displayPreview,
            }),
          );
          onBumpNonce();
          onRefreshUnreadDm().catch(() => {});
        } else if (
          data.event === 'direct_message_read' ||
          data.event === 'direct_message_deleted'
        ) {
          onBumpNonce();
          onRefreshUnreadDm().catch(() => {});
        }
      } catch {
        // 忽略非 JSON SSE 心跳事件
      }
      onRefreshData().catch(() => {});
    };
    return () => {
      es.close();
    };
  }, [unlocked, onRefreshData, onRefreshUnreadDm, onBumpNonce, onToast, t]);

  useEffect(() => {
    if (!unlocked) return;
    const handleVisible = () => {
      if (document.visibilityState === 'visible') {
        api.reconnectPeers().catch(() => {});
        onRefreshData().catch(() => {});
      }
    };
    document.addEventListener('visibilitychange', handleVisible);
    return () => document.removeEventListener('visibilitychange', handleVisible);
  }, [unlocked, onRefreshData]);
}
