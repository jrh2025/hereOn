#!/usr/bin/env python3
"""
為 HereOn 產出 Google Play Console 所需的標準高解析度商店素材：
1. mobile/android/play-assets/ic_launcher_512.png (512x512 RGBA，高解析度應用程式圖示)
2. mobile/android/play-assets/feature_graphic_1024x500.png (1024x500 RGB 無透明層，置頂宣傳橫幅)

繪製幾何完全對齊 mobile/android/app/src/main/res/drawable/ic_launcher.xml（橘底白盾 H 品牌標誌）。
"""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "mobile" / "android" / "play-assets"

ACCENT = (217, 107, 39, 255)       # #D96B27
ACCENT_DARK = (182, 82, 22, 255)   # #B65216
SHIELD_WHITE = (255, 253, 249, 255) # #FFFDF9
BG_WARM = (250, 248, 244, 255)     # #FAF8F4
SURFACE_SOFT = (242, 234, 223, 255)
LINE_SOFT = (229, 212, 194, 255)
TEXT_MAIN = (30, 28, 26, 255)      # #1E1C1A
TEXT_MUTED = (110, 101, 94, 255)   # #6E655E


def draw_rounded_rect(draw: ImageDraw.ImageDraw, box, radius: float, fill):
    draw.rounded_rectangle(box, radius=radius, fill=fill)


def draw_shield_and_h(draw: ImageDraw.ImageDraw, ox: float, oy: float, scale: float):
    """依 ic_launcher.xml 108x108 座標系繪製置中白盾與橘色 H 字標。"""
    def pt(x: float, y: float):
        return (ox + x * scale, oy + y * scale)

    # 白色盾牌（上方尖角 + 兩側直線 + 底部圓弧曲線逼近）
    shield_pts = [
        pt(54, 24),
        pt(78, 33.5),
        pt(78, 55),
        pt(77.2, 62.5),
        pt(74.8, 69.0),
        pt(70.5, 74.8),
        pt(64.5, 79.6),
        pt(54, 84.5),
        pt(43.5, 79.6),
        pt(37.5, 74.8),
        pt(33.2, 69.0),
        pt(30.8, 62.5),
        pt(30, 55),
        pt(30, 33.5),
    ]
    draw.polygon(shield_pts, fill=SHIELD_WHITE)

    # 盾牌內橘色 H 字母
    # 左柱 (42.5..48.5, 41..67.5)
    draw.rectangle([pt(42.5, 41), pt(48.5, 67.5)], fill=ACCENT)
    # 右柱 (59.5..65.5, 41..67.5)
    draw.rectangle([pt(59.5, 41), pt(65.5, 67.5)], fill=ACCENT)
    # 橫槓 (48.5..59.5, 50.5..56.5)
    draw.rectangle([pt(48.5, 50.5), pt(59.5, 56.5)], fill=ACCENT)


def generate_icon_512():
    """以 4x 超取樣生成 512x512 RGBA App Icon。"""
    ss = 4
    size = 512 * ss
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # 對齊 108x108 viewport 中圓角矩形 (8..100, radius=12) 或滿版微圓角圖示
    # Google Play 會自動套用遮罩，建議底色填滿安全外框並保有立體比例
    pad = 0
    draw_rounded_rect(draw, [pad, pad, size - pad, size - pad], radius=0, fill=ACCENT)
    # 微微漸層感：底部深橘光影帶
    draw.rectangle([0, int(size * 0.68), size, size], fill=(207, 98, 32, 255))

    scale = size / 108.0
    draw_shield_and_h(draw, 0, 0, scale)

    final = img.resize((512, 512), Image.Resampling.LANCZOS)
    out_path = OUT_DIR / "ic_launcher_512.png"
    final.save(out_path, format="PNG", optimize=True)
    return out_path


def load_font(size: int, bold: bool = False):
    candidates = (
        [
            "C:/Windows/Fonts/segoeuib.ttf",
            "C:/Windows/Fonts/arialbd.ttf",
            "C:/Windows/Fonts/msjhbd.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
        if bold
        else [
            "C:/Windows/Fonts/seguisb.ttf",
            "C:/Windows/Fonts/segoeui.ttf",
            "C:/Windows/Fonts/arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    )
    for path in candidates:
        p = Path(path)
        if p.exists():
            try:
                return ImageFont.truetype(str(p), size)
            except OSError:
                continue
    return ImageFont.load_default()


def generate_feature_graphic():
    """以 2x 超取樣生成 1024x500 無透明層 RGB Google Play Feature Graphic。"""
    ss = 2
    w, h = 1024 * ss, 500 * ss
    img = Image.new("RGBA", (w, h), BG_WARM)
    draw = ImageDraw.Draw(img)

    # 右側留白處柔和 P2P 節點網路幾何裝飾（完全避開文字與標籤膠囊區域）
    nodes = [
        (1640, 120),
        (1930, 150),
        (1780, 320),
        (1960, 440),
        (1580, 470),
        (1740, 190),
    ]
    edges = [(0, 1), (0, 2), (0, 5), (1, 2), (1, 3), (2, 3), (2, 4), (4, 5), (1, 5)]
    for i, j in edges:
        draw.line([nodes[i], nodes[j]], fill=LINE_SOFT, width=5 * ss)
    for idx, (nx, ny) in enumerate(nodes):
        r = (18 if idx == 2 else 13) * ss
        fill = ACCENT if idx == 2 else (245, 224, 206, 255)
        draw.ellipse([nx - r, ny - r, nx + r, ny + r], fill=fill, outline=ACCENT, width=3 * ss)

    # 左側立體圓角品牌圖示卡
    card_x, card_y = 92 * ss, 130 * ss
    card_size = 240 * ss
    draw_rounded_rect(
        draw,
        [card_x + 6 * ss, card_y + 10 * ss, card_x + card_size + 6 * ss, card_y + card_size + 10 * ss],
        radius=52 * ss,
        fill=SURFACE_SOFT,
    )
    draw_rounded_rect(
        draw,
        [card_x, card_y, card_x + card_size, card_y + card_size],
        radius=52 * ss,
        fill=ACCENT,
    )
    draw_shield_and_h(draw, card_x, card_y, card_size / 108.0)

    # 品牌文字排版（全英文主視覺確保跨語系商店都能清晰閱讀）
    title_font = load_font(92 * ss, bold=True)
    sub_font = load_font(34 * ss, bold=False)
    pill_font = load_font(22 * ss, bold=True)

    text_x = 382 * ss
    draw.text((text_x, 132 * ss), "HereOn", font=title_font, fill=TEXT_MAIN)
    draw.text(
        (text_x, 248 * ss),
        "Zero-Server Private P2P Social",
        font=sub_font,
        fill=TEXT_MUTED,
    )

    # 三個簡潔核心特性標籤膠囊
    pills = ["Local-First SQLite", "Whitebox Feed", "E2E QUIC P2P"]
    px = text_x
    py = 318 * ss
    for label in pills:
        bbox = draw.textbbox((0, 0), label, font=pill_font)
        tw = bbox[2] - bbox[0]
        th = bbox[3] - bbox[1]
        pw = tw + 34 * ss
        ph = th + 24 * ss
        draw_rounded_rect(draw, [px, py, px + pw, py + ph], radius=ph / 2, fill=SURFACE_SOFT)
        draw.text((px + 17 * ss, py + 9 * ss), label, font=pill_font, fill=ACCENT_DARK)
        px += pw + 14 * ss

    final = img.resize((1024, 500), Image.Resampling.LANCZOS).convert("RGB")
    out_path = OUT_DIR / "feature_graphic_1024x500.png"
    final.save(out_path, format="PNG", optimize=True)
    return out_path


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    p1 = generate_icon_512()
    p2 = generate_feature_graphic()
    print(f"[OK] 已產出商店圖示：{p1}")
    print(f"[OK] 已產出宣傳橫幅：{p2}")


if __name__ == "__main__":
    main()
