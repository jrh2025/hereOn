const COMPRESS_PREF_KEY = 'hereon_auto_compress_images_v1';

export function isImageCompressionEnabled(): boolean {
  try {
    const raw = localStorage.getItem(COMPRESS_PREF_KEY);
    return raw === null ? true : raw === '1';
  } catch {
    return true;
  }
}

export function setImageCompressionEnabled(enabled: boolean): void {
  try {
    localStorage.setItem(COMPRESS_PREF_KEY, enabled ? '1' : '0');
  } catch {
    // 忽略儲存例外
  }
}

export interface CompressOptions {
  maxWidth?: number;
  maxHeight?: number;
  quality?: number;
  squareCrop?: boolean;
}

/**
 * 在上傳前透過瀏覽器原生 Canvas 自動縮圖與壓縮相片（保留 GIF 原檔，壓縮後若未變小則維持原檔）。
 */
export async function compressImageFile(
  file: File,
  opts: CompressOptions = {},
): Promise<File> {
  const isImage =
    file.type.startsWith('image/') ||
    /\.(jpg|jpeg|png|webp|heic|heif)$/i.test(file.name);
  if (!isImage || file.type === 'image/gif') {
    return file;
  }

  const maxW = opts.maxWidth ?? 1920;
  const maxH = opts.maxHeight ?? 1920;
  const quality = opts.quality ?? 0.82;
  const squareCrop = Boolean(opts.squareCrop);

  try {
    const imgUrl = URL.createObjectURL(file);
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('load failed'));
      el.src = imgUrl;
    });
    URL.revokeObjectURL(imgUrl);

    const srcW = img.naturalWidth;
    const srcH = img.naturalHeight;
    if (!srcW || !srcH) return file;

    let sx = 0;
    let sy = 0;
    let sw = srcW;
    let sh = srcH;
    let targetW = srcW;
    let targetH = srcH;

    if (squareCrop) {
      const side = Math.min(srcW, srcH);
      sx = Math.floor((srcW - side) / 2);
      sy = Math.floor((srcH - side) / 2);
      sw = side;
      sh = side;
      const outSide = Math.min(side, maxW);
      targetW = outSide;
      targetH = outSide;
    } else {
      const ratio = Math.min(maxW / srcW, maxH / srcH, 1);
      targetW = Math.max(1, Math.round(srcW * ratio));
      targetH = Math.max(1, Math.round(srcH * ratio));
    }

    const canvas = document.createElement('canvas');
    canvas.width = targetW;
    canvas.height = targetH;
    const ctx = canvas.getContext('2d');
    if (!ctx) return file;
    ctx.drawImage(img, sx, sy, sw, sh, 0, 0, targetW, targetH);

    const outMime = file.type === 'image/png' && file.size < 450 * 1024 ? 'image/png' : 'image/jpeg';
    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, outMime, quality),
    );
    if (!blob) return file;
    if (!squareCrop && blob.size >= file.size && srcW <= maxW && srcH <= maxH) {
      return file;
    }

    const baseName = file.name.replace(/\.[^.]+$/, '') || 'photo';
    const ext = outMime === 'image/png' ? 'png' : 'jpg';
    return new File([blob], `${baseName}.${ext}`, {
      type: outMime,
      lastModified: Date.now(),
    });
  } catch {
    return file;
  }
}

/** 批次處理檔案陣列：僅針對啟用壓縮時的圖片壓縮，影片維持原樣直接上傳。 */
export async function prepareFilesForUpload(
  files: File[],
  compressImages: boolean,
): Promise<File[]> {
  if (!compressImages || files.length === 0) return files;
  const out: File[] = [];
  for (const f of files) {
    if (f.type.startsWith('image/') || /\.(jpg|jpeg|png|webp|heic|heif)$/i.test(f.name)) {
      out.push(await compressImageFile(f));
    } else {
      out.push(f);
    }
  }
  return out;
}

export function formatBytesCompact(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
