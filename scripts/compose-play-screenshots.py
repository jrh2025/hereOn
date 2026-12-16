#!/usr/bin/env python3
"""
將本機擷取的 HereOn 真實手機操作畫面原圖，合成為 Google Play 商店規格的
1080×1920 (9:16) 高解析展示截圖：
- 輸出 1：mobile/android/play-assets/screenshots/01_unlock.png .. 05_friends_qr.png
- 輸出 2：mobile/android/fastlane/metadata/android/zh-TW/images/phoneScreenshots/1.png .. 5.png
"""

from pathlib import Path
import shutil
import tempfile
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
RAW_DIR = Path(tempfile.gettempdir()) / "hereon-shots-raw"
OUT_DIR = ROOT / "mobile" / "android" / "play-assets" / "screenshots"
FASTLANE_DIR = (
    ROOT
    / "mobile"
    / "android"
    / "fastlane"
    / "metadata"
    / "android"
    / "zh-TW"
    / "images"
    / "phoneScreenshots"
)

CANVAS_W = 1080
CANVAS_H = 1920

BG_TOP = (250, 248, 244)      # #FAF8F4
BG_BOTTOM = (242, 231, 216)   # #F2E7D8
ACCENT = (217, 107, 39)       # #D96B27
ACCENT_SOFT = (246, 228, 212) # #F6E4D4
TEXT_MAIN = (30, 28, 26)      # #1E1C1A
TEXT_MUTED = (102, 93, 86)    # #665D56
PHONE_BODY = (36, 33, 30)     # #24211E
PHONE_INNER = (250, 248, 244)

SLIDES = [
    {
        "raw": "raw_01_unlock.png",
        "out": "01_unlock.png",
        "fastlane": "1.png",
        "badge": "ZERO-SERVER · 本機加密身分",
        "title": "免註冊帳號・私鑰只留本機",
        "subtitle": "不綁手機門號與 Email，打開就能建立私人空間",
    },
    {
        "raw": "raw_02_onboarding.png",
        "out": "02_onboarding_feed.png",
        "fastlane": "2.png",
        "badge": "FIRST-RUN · 四步輕鬆啟用",
        "title": "新手啟動台・首次使用即刻上手",
        "subtitle": "內建破冰筆記範本與互動範例，一個人也能先玩",
    },
    {
        "raw": "raw_03_ephemeral.png",
        "out": "03_ephemeral_offline.png",
        "fastlane": "3.png",
        "badge": "STRICT EPHEMERAL · 裝置在場哲學",
        "title": "在場即同步・離線即不留痕跡",
        "subtitle": "嚴格即時模式下好友離線立即抹除，隱私自己掌握",
    },
    {
        "raw": "raw_04_tuner.png",
        "out": "04_whitebox_tuner.png",
        "fastlane": "4.png",
        "badge": "WHITEBOX FEED · 拒絕黑箱綁架",
        "title": "白箱本機推薦・排序權重自己調",
        "subtitle": "學習紀錄 100% 留存本機，可隨時切換純時間軸",
    },
    {
        "raw": "raw_05_friends_qr.png",
        "out": "05_friends_qr.png",
        "fastlane": "5.png",
        "badge": "PURE P2P · 端對端加密直連",
        "title": "QR 名片直連・一鍵分享加密邀請",
        "subtitle": "點對點加密傳輸，同 Wi-Fi 也能自動探索互加",
    },
]


def load_cjk_font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont:
    candidates = (
        [
            "C:/Windows/Fonts/msjhbd.ttc",
            "C:/Windows/Fonts/seguisb.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        ]
        if bold
        else [
            "C:/Windows/Fonts/msjh.ttc",
            "C:/Windows/Fonts/segoeui.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ]
    )
    for p in candidates:
        if Path(p).exists():
            try:
                return ImageFont.truetype(p, size)
            except OSError:
                continue
    return ImageFont.load_default()


def create_gradient_bg(w: int, h: int) -> Image.Image:
    base = Image.new("RGBA", (w, h))
    px = base.load()
    for y in range(h):
        t = y / max(1, h - 1)
        r = int(BG_TOP[0] + (BG_BOTTOM[0] - BG_TOP[0]) * t)
        g = int(BG_TOP[1] + (BG_BOTTOM[1] - BG_TOP[1]) * t)
        b = int(BG_TOP[2] + (BG_BOTTOM[2] - BG_TOP[2]) * t)
        for x in range(w):
            px[x, y] = (r, g, b, 255)
    return base


def draw_centered_text(
    draw: ImageDraw.ImageDraw,
    y: int,
    text: str,
    font: ImageFont.FreeTypeFont,
    fill,
):
    bbox = draw.textbbox((0, 0), text, font=font)
    tw = bbox[2] - bbox[0]
    x = (CANVAS_W - tw) // 2 - bbox[0]
    draw.text((x, y), text, font=font, fill=fill)


def rounded_mask(size: tuple[int, int], radius: int) -> Image.Image:
    mask = Image.new("L", size, 0)
    d = ImageDraw.Draw(mask)
    d.rounded_rectangle([0, 0, size[0], size[1]], radius=radius, fill=255)
    return mask


def compose_slide(slide: dict, bg_template: Image.Image):
    raw_path = RAW_DIR / slide["raw"]
    if not raw_path.exists():
        raise FileNotFoundError(f"找不到原始截圖：{raw_path}")

    canvas = bg_template.copy()
    draw = ImageDraw.Draw(canvas)

    badge_font = load_cjk_font(23, bold=True)
    title_font = load_cjk_font(56, bold=True)
    sub_font = load_cjk_font(29, bold=False)

    # 1. 上方徽章膠囊
    badge_text = slide["badge"]
    bb = draw.textbbox((0, 0), badge_text, font=badge_font)
    bw = (bb[2] - bb[0]) + 46
    bh = (bb[3] - bb[1]) + 22
    bx = (CANVAS_W - bw) // 2
    by = 68
    draw.rounded_rectangle(
        [bx, by, bx + bw, by + bh],
        radius=bh // 2,
        fill=ACCENT_SOFT,
        outline=(232, 187, 152),
        width=2,
    )
    draw_centered_text(draw, by + 8, badge_text, badge_font, ACCENT)

    # 2. 主標題與副標
    draw_centered_text(draw, 134, slide["title"], title_font, TEXT_MAIN)
    draw_centered_text(draw, 214, slide["subtitle"], sub_font, TEXT_MUTED)

    # 3. 圓角手機外框與投影
    screen_w, screen_h = 740, 1480
    bezel = 18
    top_chin = 34
    bot_chin = 24
    phone_w = screen_w + bezel * 2
    phone_h = screen_h + top_chin + bot_chin
    phone_x = (CANVAS_W - phone_w) // 2
    phone_y = 296

    # 柔和陰影層
    shadow_layer = Image.new("RGBA", (CANVAS_W, CANVAS_H), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow_layer)
    sd.rounded_rectangle(
        [phone_x + 8, phone_y + 18, phone_x + phone_w + 8, phone_y + phone_h + 18],
        radius=52,
        fill=(65, 45, 30, 55),
    )
    shadow_layer = shadow_layer.filter(ImageFilter.GaussianBlur(radius=22))
    canvas = Image.alpha_composite(canvas, shadow_layer)
    draw = ImageDraw.Draw(canvas)

    # 手機主體深色外框
    draw.rounded_rectangle(
        [phone_x, phone_y, phone_x + phone_w, phone_y + phone_h],
        radius=50,
        fill=PHONE_BODY,
        outline=(75, 68, 62),
        width=3,
    )
    # 聽筒孔裝飾
    spk_w, spk_h = 96, 8
    spk_x = (CANVAS_W - spk_w) // 2
    spk_y = phone_y + 14
    draw.rounded_rectangle(
        [spk_x, spk_y, spk_x + spk_w, spk_y + spk_h],
        radius=4,
        fill=(68, 62, 57),
    )

    # 貼入真實 App 截圖（圓角遮罩）
    raw_img = Image.open(raw_path).convert("RGBA")
    resized = raw_img.resize((screen_w, screen_h), Image.Resampling.LANCZOS)
    mask = rounded_mask((screen_w, screen_h), radius=34)

    sx = phone_x + bezel
    sy = phone_y + top_chin
    draw.rounded_rectangle(
        [sx, sy, sx + screen_w, sy + screen_h],
        radius=34,
        fill=PHONE_INNER,
    )
    canvas.paste(resized, (sx, sy), mask)

    final_rgb = canvas.convert("RGB")
    out_file = OUT_DIR / slide["out"]
    final_rgb.save(out_file, format="PNG", optimize=True)

    fastlane_file = FASTLANE_DIR / slide["fastlane"]
    shutil.copy2(out_file, fastlane_file)
    return out_file, fastlane_file


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    FASTLANE_DIR.mkdir(parents=True, exist_ok=True)
    bg = create_gradient_bg(CANVAS_W, CANVAS_H)
    for slide in SLIDES:
        out_f, fl_f = compose_slide(slide, bg)
        print(f"[OK] {out_f.relative_to(ROOT)} -> {fl_f.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
