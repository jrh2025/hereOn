import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  compressImageFile,
  formatBytesCompact,
  isImageCompressionEnabled,
  prepareFilesForUpload,
  setImageCompressionEnabled,
} from '../mediaUtils';

function createMemoryStorage(initial: Record<string, string> = {}): Storage {
  const store = new Map<string, string>(Object.entries(initial));
  return {
    get length() {
      return store.size;
    },
    clear: () => store.clear(),
    getItem: (key: string) => store.get(key) ?? null,
    key: (index: number) => Array.from(store.keys())[index] ?? null,
    removeItem: (key: string) => {
      store.delete(key);
    },
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
  };
}

describe('mediaUtils 多媒體處理工具', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('應正確格式化檔案大小單位（B / KB / MB）', () => {
    expect(formatBytesCompact(512)).toBe('512 B');
    expect(formatBytesCompact(2048)).toBe('2 KB');
    expect(formatBytesCompact(1_572_864)).toBe('1.5 MB');
  });

  it('應能讀取與切換圖片壓縮偏好，並在儲存異常時安全回退', () => {
    vi.stubGlobal('localStorage', createMemoryStorage());
    expect(isImageCompressionEnabled()).toBe(true);

    setImageCompressionEnabled(false);
    expect(isImageCompressionEnabled()).toBe(false);

    setImageCompressionEnabled(true);
    expect(isImageCompressionEnabled()).toBe(true);

    // 模擬隱私瀏覽模式或儲存受限時拋出例外
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('storage blocked');
      },
      setItem: () => {
        throw new Error('storage blocked');
      },
    });
    expect(isImageCompressionEnabled()).toBe(true);
    expect(() => setImageCompressionEnabled(false)).not.toThrow();
  });

  it('非圖片檔案與 GIF 應直接保留原檔而不重新編碼', async () => {
    const videoFile = new File([new Uint8Array([1, 2, 3])], 'clip.mp4', { type: 'video/mp4' });
    const gifFile = new File([new Uint8Array([71, 73, 70])], 'anim.gif', { type: 'image/gif' });

    expect(await compressImageFile(videoFile)).toBe(videoFile);
    expect(await compressImageFile(gifFile)).toBe(gifFile);
  });

  it('prepareFilesForUpload 在關閉壓縮或空陣列時應原樣回傳', async () => {
    expect(await prepareFilesForUpload([], true)).toEqual([]);

    const photo = new File([new Uint8Array([1, 2, 3])], 'photo.jpg', { type: 'image/jpeg' });
    const video = new File([new Uint8Array([4, 5, 6])], 'movie.mp4', { type: 'video/mp4' });

    expect(await prepareFilesForUpload([photo, video], false)).toEqual([photo, video]);
    expect(await prepareFilesForUpload([video], true)).toEqual([video]);
  });
});
