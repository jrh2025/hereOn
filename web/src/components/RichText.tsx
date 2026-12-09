import React from 'react';

const URL_REGEX = /((?:https?:\/\/|www\.)[^\s<>"'「」『』（）()，。！？、；：]+)/gi;

function trimTrailingPunctuation(raw: string): { clean: string; trailing: string } {
  const match = raw.match(/([.,!?;:)\]}"'」』）】、，。！？：；]+)$/);
  if (!match) {
    return { clean: raw, trailing: '' };
  }
  const trailing = match[1];
  return { clean: raw.slice(0, raw.length - trailing.length), trailing };
}

function normalizeHref(rawUrl: string): string {
  return /^https?:\/\//i.test(rawUrl) ? rawUrl : `https://${rawUrl}`;
}

/** 從純文字中自動擷取去重後的網址清單（支援 `http(s)://` 與 `www.`）。 */
export function extractUrlsFromText(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const m of text.matchAll(URL_REGEX)) {
    const { clean } = trimTrailingPunctuation(m[0]);
    if (!clean) continue;
    const href = normalizeHref(clean);
    if (!seen.has(href)) {
      seen.add(href);
      out.push(href);
    }
  }
  return out;
}

interface RichTextProps {
  text: string;
  className?: string;
}

/** 將貼文或留言中的網址自動轉成可點擊外部超連結，並完整保留換行。 */
export const RichText: React.FC<RichTextProps> = ({ text, className = '' }) => {
  if (!text) return null;

  const nodes: React.ReactNode[] = [];
  let lastIndex = 0;
  let keyIdx = 0;

  for (const match of text.matchAll(URL_REGEX)) {
    const start = match.index ?? 0;
    const raw = match[0];
    if (start > lastIndex) {
      nodes.push(text.slice(lastIndex, start));
    }
    const { clean, trailing } = trimTrailingPunctuation(raw);
    if (clean) {
      const href = normalizeHref(clean);
      nodes.push(
        <a
          key={`link-${keyIdx++}`}
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          onClick={(e) => e.stopPropagation()}
          className="text-[var(--accent)] underline underline-offset-2 break-all hover:opacity-80"
        >
          {clean}
        </a>,
      );
      if (trailing) {
        nodes.push(trailing);
      }
    } else {
      nodes.push(raw);
    }
    lastIndex = start + raw.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return <span className={`whitespace-pre-wrap break-words ${className}`}>{nodes}</span>;
};
