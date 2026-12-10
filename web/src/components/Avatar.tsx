import React, { useState } from 'react';

interface Props {
  name: string;
  avatarMediaId?: string | null;
  sizeClass?: string;
  textClass?: string;
  className?: string;
}

/** 共用使用者頭像元件：有頭像相片時自動顯示，載入前或無頭像時優雅退回暱稱首字。 */
export const Avatar: React.FC<Props> = ({
  name,
  avatarMediaId,
  sizeClass = 'w-10 h-10',
  textClass = 'text-sm',
  className = '',
}) => {
  const [failed, setFailed] = useState(false);
  const initial = (name || 'U').trim().slice(0, 1).toUpperCase();

  if (avatarMediaId && !failed) {
    return (
      <img
        src={`/api/media/${encodeURIComponent(avatarMediaId)}`}
        alt={name}
        onError={() => setFailed(true)}
        className={`${sizeClass} rounded-2xl object-cover shrink-0 border border-[var(--border)] bg-[var(--surface-muted)] ${className}`}
      />
    );
  }

  return (
    <div
      className={`${sizeClass} rounded-2xl bg-[var(--accent)]/15 text-[var(--accent)] font-bold flex items-center justify-center shrink-0 ${textClass} ${className}`}
    >
      {initial}
    </div>
  );
};
