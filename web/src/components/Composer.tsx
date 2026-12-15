import React, { useEffect, useState } from 'react';
import { Globe, Hash, ImagePlus, Link2, Lock, Send, Video, X } from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import {
  formatBytesCompact,
  isImageCompressionEnabled,
  prepareFilesForUpload,
  setImageCompressionEnabled,
} from '../mediaUtils';
import { extractUrlsFromText } from './RichText';

interface Props {
  onPublished: () => void;
  compact?: boolean;
  initialText?: string;
  onConsumeInitialText?: () => void;
}

const VIDEO_EXT_RE = /\.(mp4|mov|webm|m4v|3gp|mkv|avi)$/i;

export const Composer: React.FC<Props> = ({
  onPublished,
  compact = false,
  initialText,
  onConsumeInitialText,
}) => {
  const { t } = useI18n();
  const [content, setContent] = useState(initialText ?? '');

  useEffect(() => {
    if (initialText && initialText.trim()) {
      setContent(initialText);
      onConsumeInitialText?.();
    }
  }, [initialText, onConsumeInitialText]);
  const [visibility, setVisibility] = useState<'friends' | 'public'>('friends');
  const [files, setFiles] = useState<File[]>([]);
  const [previews, setPreviews] = useState<{ url: string; isVideo: boolean; name: string }[]>([]);
  const [compressImages, setCompressImages] = useState<boolean>(() => isImageCompressionEnabled());
  const [uploadProgress, setUploadProgress] = useState<number | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const detectedUrls = extractUrlsFromText(content);

  const handleSelectFiles = (selected: FileList | null) => {
    if (!selected || selected.length === 0) return;
    const nextFiles = [...files];
    const nextPreviews = [...previews];
    Array.from(selected).forEach((file) => {
      nextFiles.push(file);
      const isVideo = file.type.startsWith('video/') || VIDEO_EXT_RE.test(file.name);
      nextPreviews.push({
        url: URL.createObjectURL(file),
        isVideo,
        name: file.name,
      });
    });
    setFiles(nextFiles);
    setPreviews(nextPreviews);
  };

  const removeFile = (idx: number) => {
    URL.revokeObjectURL(previews[idx].url);
    setFiles((prev) => prev.filter((_, i) => i !== idx));
    setPreviews((prev) => prev.filter((_, i) => i !== idx));
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!content.trim() && files.length === 0) {
      setError(t('composer.needContent'));
      return;
    }
    setSubmitting(true);
    setUploadProgress(files.length > 0 ? 5 : null);
    try {
      const preparedFiles = await prepareFilesForUpload(files, compressImages);
      await api.createPost(
        content.trim(),
        [],
        preparedFiles,
        visibility,
        preparedFiles.length > 0 ? (pct) => setUploadProgress(pct) : undefined,
      );
      previews.forEach((p) => URL.revokeObjectURL(p.url));
      setContent('');
      setFiles([]);
      setPreviews([]);
      setVisibility('friends');
      onPublished();
    } catch (err) {
      setError(err instanceof Error ? err.message : t('composer.publishFailed'));
    } finally {
      setSubmitting(false);
      setUploadProgress(null);
    }
  };

  return (
    <form
      onSubmit={handleSubmit}
      className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] p-4 sm:p-5 shadow-2xs"
    >
      <textarea
        value={content}
        onChange={(e) => setContent(e.target.value)}
        rows={compact ? 3 : 3}
        placeholder={t('composer.placeholder')}
        className="w-full resize-none bg-transparent text-sm sm:text-base outline-none placeholder:text-[var(--text-muted)] leading-relaxed"
      />

      {detectedUrls.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-1.5">
          {detectedUrls.map((url) => (
            <span
              key={url}
              className="inline-flex items-center gap-1 rounded-full bg-[var(--surface-muted)] px-2.5 py-1 text-[11px] text-[var(--accent)] max-w-full"
            >
              <Link2 className="w-3 h-3 shrink-0" />
              <span className="truncate max-w-[240px]">{t('composer.detectedLink', { url })}</span>
            </span>
          ))}
        </div>
      )}

      {previews.length > 0 && (
        <div className="mt-3 space-y-2">
          <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
            {previews.map((p, idx) => (
              <div
                key={`${p.name}-${idx}`}
                className="relative rounded-2xl overflow-hidden border border-[var(--border)] bg-black/5 aspect-video"
              >
                {p.isVideo ? (
                  <video src={p.url} className="w-full h-full object-cover" muted />
                ) : (
                  <img src={p.url} alt={p.name} className="w-full h-full object-cover" />
                )}
                <button
                  type="button"
                  onClick={() => removeFile(idx)}
                  className="absolute top-1.5 right-1.5 w-6 h-6 rounded-full bg-black/65 text-white flex items-center justify-center cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
            <label className="inline-flex items-center gap-1.5 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={compressImages}
                onChange={(e) => {
                  setCompressImages(e.target.checked);
                  setImageCompressionEnabled(e.target.checked);
                }}
                className="h-3.5 w-3.5 accent-[var(--accent)] cursor-pointer"
              />
              <span>{t('composer.compressImages')}</span>
            </label>
            <span>
              {t('composer.filesSummary', {
                count: files.length,
                size: formatBytesCompact(files.reduce((sum, f) => sum + f.size, 0)),
              })}
            </span>
          </div>
        </div>
      )}

      {uploadProgress !== null && (
        <div className="mt-2.5 space-y-1">
          <div className="flex justify-between text-[11px] text-[var(--text-muted)]">
            <span>{t('composer.uploading')}</span>
            <span>{uploadProgress}%</span>
          </div>
          <div className="h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
            <div
              className="h-full bg-[var(--accent)] transition-all"
              style={{ width: `${uploadProgress}%` }}
            />
          </div>
        </div>
      )}

      {error && (
        <p className="mt-2 text-xs text-red-600 dark:text-red-400">{error}</p>
      )}

      <div className="mt-3 pt-3 border-t border-[var(--border)] flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <label className="inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium bg-[var(--surface-muted)] hover:opacity-85 cursor-pointer transition">
            <ImagePlus className="w-4 h-4 text-[var(--accent)]" />
            <span>{t('composer.photo')}</span>
            <input
              type="file"
              accept="image/*"
              multiple
              onChange={(e) => {
                handleSelectFiles(e.target.files);
                e.target.value = '';
              }}
              className="hidden"
            />
          </label>
          <label className="inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium bg-[var(--surface-muted)] hover:opacity-85 cursor-pointer transition">
            <Video className="w-4 h-4 text-[var(--accent)]" />
            <span>{t('composer.video')}</span>
            <input
              type="file"
              accept="video/*"
              multiple
              onChange={(e) => {
                handleSelectFiles(e.target.files);
                e.target.value = '';
              }}
              className="hidden"
            />
          </label>
          <button
            type="button"
            onClick={() => setVisibility((v) => (v === 'friends' ? 'public' : 'friends'))}
            title={t('composer.visibilityTitle')}
            className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium border transition cursor-pointer ${
              visibility === 'public'
                ? 'border-sky-500/50 bg-sky-500/12 text-sky-700 dark:text-sky-300'
                : 'border-[var(--border)] bg-[var(--surface-muted)] text-[var(--text-muted)]'
            }`}
          >
            {visibility === 'public' ? (
              <>
                <Globe className="w-3.5 h-3.5" />
                <span>{t('composer.visibilityPublic')}</span>
              </>
            ) : (
              <>
                <Lock className="w-3.5 h-3.5" />
                <span>{t('composer.visibilityFriends')}</span>
              </>
            )}
          </button>
        </div>

        <button
          type="submit"
          disabled={submitting}
          data-testid="publish-post-btn"
          className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white px-4 py-2 text-xs sm:text-sm font-semibold transition cursor-pointer disabled:opacity-60"
        >
          <Send className="w-3.5 h-3.5" />
          {submitting ? t('composer.publishing') : t('composer.publish')}
        </button>
      </div>
      {(visibility === 'public' || /#[A-Za-z0-9_\u4e00-\u9fff]+/.test(content)) && (
        <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-muted)]">
          {visibility === 'public' && (
            <span className="inline-flex items-center gap-1 text-sky-700 dark:text-sky-300">
              <Globe className="w-3 h-3" />
              {t('composer.publicHint')}
            </span>
          )}
          {Array.from(
            new Set((content.match(/#([A-Za-z0-9_\u4e00-\u9fff]{1,32})/g) || []).map((t) => t.slice(1))),
          ).map((tag) => (
            <span
              key={tag}
              className="inline-flex items-center gap-0.5 rounded-full bg-[var(--surface-muted)] px-2 py-0.5 font-medium"
            >
              <Hash className="w-2.5 h-2.5 text-[var(--accent)]" />
              {tag}
            </span>
          ))}
        </div>
      )}
    </form>
  );
};
