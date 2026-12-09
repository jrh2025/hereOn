import React, { useEffect, useRef, useState } from 'react';
import jsQR from 'jsqr';
import { Camera, ImagePlus, X } from 'lucide-react';

interface Props {
  open: boolean;
  onClose: () => void;
  onDecoded: (ticket: string) => void;
}

export const QrScannerModal: React.FC<Props> = ({ open, onClose, onDecoded }) => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [camError, setCamError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let stream: MediaStream | null = null;
    let rafId = 0;
    let stopped = false;

    const startCamera = async () => {
      setCamError(null);
      if (!navigator.mediaDevices?.getUserMedia) {
        setCamError(
          '瀏覽器在非 HTTPS 區網環境可能會限制直接開啟相機，您可改用下方「選取 QR Code 圖片」或直接貼上連線票券。'
        );
        return;
      }
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          video: { facingMode: 'environment' },
        });
        if (stopped) {
          stream.getTracks().forEach((t) => t.stop());
          return;
        }
        if (videoRef.current) {
          videoRef.current.srcObject = stream;
          await videoRef.current.play();
        }
        const scanFrame = () => {
          if (stopped) return;
          const video = videoRef.current;
          const canvas = canvasRef.current;
          if (video && canvas && video.readyState === video.HAVE_ENOUGH_DATA) {
            canvas.width = video.videoWidth;
            canvas.height = video.videoHeight;
            const ctx = canvas.getContext('2d');
            if (ctx) {
              ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
              const imgData = ctx.getImageData(0, 0, canvas.width, canvas.height);
              const code = jsQR(imgData.data, imgData.width, imgData.height);
              if (code?.data) {
                onDecoded(code.data.trim());
                onClose();
                return;
              }
            }
          }
          rafId = requestAnimationFrame(scanFrame);
        };
        rafId = requestAnimationFrame(scanFrame);
      } catch {
        setCamError(
          '無法取得相機權限（手機瀏覽器若透過 HTTP 區網連線可能封鎖相機，請改上傳 QR 截圖或貼上票券文字）。'
        );
      }
    };

    startCamera();

    return () => {
      stopped = true;
      if (rafId) cancelAnimationFrame(rafId);
      if (stream) stream.getTracks().forEach((t) => t.stop());
    };
  }, [open, onClose, onDecoded]);

  const handleImageUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const img = new Image();
    img.onload = () => {
      const canvas = document.createElement('canvas');
      canvas.width = img.width;
      canvas.height = img.height;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.drawImage(img, 0, 0);
      const data = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const code = jsQR(data.data, data.width, data.height);
      if (code?.data) {
        onDecoded(code.data.trim());
        onClose();
      } else {
        setCamError('圖片中未偵測到清晰的 QR Code，請再試一次或貼上票券文字');
      }
    };
    img.src = URL.createObjectURL(file);
  };

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div className="w-full max-w-sm rounded-3xl bg-[var(--surface)] border border-[var(--border)] p-5 shadow-xl">
        <div className="flex items-center justify-between mb-3">
          <h3 className="font-bold flex items-center gap-2 text-base">
            <Camera className="w-4 h-4 text-[var(--accent)]" />
            掃描好友連線票券 QR Code
          </h3>
          <button
            onClick={onClose}
            className="p-1.5 rounded-full hover:bg-[var(--surface-muted)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {camError ? (
          <div className="rounded-2xl bg-[var(--surface-muted)] p-4 text-xs text-[var(--text-muted)] leading-relaxed mb-3">
            {camError}
          </div>
        ) : (
          <div className="relative overflow-hidden rounded-2xl bg-black aspect-square mb-3">
            <video
              ref={videoRef}
              playsInline
              muted
              className="w-full h-full object-cover"
            />
            <canvas ref={canvasRef} className="hidden" />
            <div className="absolute inset-8 border-2 border-white/70 rounded-2xl pointer-events-none" />
          </div>
        )}

        <label className="w-full flex items-center justify-center gap-2 rounded-xl border border-[var(--border)] py-2.5 text-sm font-medium hover:bg-[var(--surface-muted)] cursor-pointer transition">
          <ImagePlus className="w-4 h-4 text-[var(--accent)]" />
          從相簿選取或拍攝 QR Code 圖片
          <input
            type="file"
            accept="image/*"
            onChange={handleImageUpload}
            className="hidden"
          />
        </label>
      </div>
    </div>
  );
};
