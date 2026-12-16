#!/usr/bin/env node
/**
 * HereOn Google Play 上架前置自動化檢核腳本（零外部依賴）：
 * 1. 驗證 build.gradle.kts 雙渠道（play / direct）、targetSdk >= 35、16 KB 頁對齊與 R8/符號表設定；
 * 2. 驗證 play 渠道已移除 REQUEST_IGNORE_BATTERY_OPTIMIZATIONS 且前景服務已覆寫 onTimeout；
 * 3. 驗證隱私權政策、邀請著陸頁、冷啟動規劃與上架指南文件齊全；
 * 4. 驗證四語 Fastlane Metadata 字數上限（30 / 80 / 4000 / 500）；
 * 5. 驗證 Google Play 商店圖素 PNG 尺寸（512x512 與 1024x500）。
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

let hasError = false;
function fail(msg) {
  console.error(`[FAIL] ${msg}`);
  hasError = true;
}

function assertExists(relPath) {
  const full = path.join(ROOT, relPath);
  if (!fs.existsSync(full)) {
    fail(`缺少必要檔案：${relPath}`);
    return null;
  }
  return full;
}

function readPngDimensions(filePath) {
  const buf = fs.readFileSync(filePath);
  const sig = buf.subarray(0, 8);
  const expectedSig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (!sig.equals(expectedSig) || buf.length < 24) {
    throw new Error(`${path.relative(ROOT, filePath)} 不是有效的 PNG 檔案`);
  }
  const width = buf.readUInt32BE(16);
  const height = buf.readUInt32BE(20);
  return { width, height };
}

function checkGradleAndManifests() {
  const gradlePath = assertExists('mobile/android/app/build.gradle.kts');
  if (gradlePath) {
    const gradle = fs.readFileSync(gradlePath, 'utf8');
    const targetMatch = gradle.match(/targetSdk\s*=\s*(\d+)/);
    if (!targetMatch || Number(targetMatch[1]) < 35) {
      fail('build.gradle.kts 的 targetSdk 必須 >= 35（建議 36）');
    }
    for (const token of [
      'buildConfig = true',
      'create("play")',
      'create("direct")',
      'useLegacyPackaging = false',
      'isMinifyEnabled = true',
      'isShrinkResources = true',
      'debugSymbolLevel',
    ]) {
      if (!gradle.includes(token)) {
        fail(`build.gradle.kts 缺少 Google Play 必要設定：${token}`);
      }
    }
  }

  const playManifest = assertExists('mobile/android/app/src/play/AndroidManifest.xml');
  if (playManifest) {
    const xml = fs.readFileSync(playManifest, 'utf8');
    if (
      !xml.includes('REQUEST_IGNORE_BATTERY_OPTIMIZATIONS') ||
      !xml.includes('tools:node="remove"')
    ) {
      fail('src/play/AndroidManifest.xml 必須移除 REQUEST_IGNORE_BATTERY_OPTIMIZATIONS');
    }
  }

  const mainManifest = assertExists('mobile/android/app/src/main/AndroidManifest.xml');
  if (mainManifest) {
    const xml = fs.readFileSync(mainManifest, 'utf8');
    if (!xml.includes('dataExtractionRules') || !xml.includes('fullBackupContent')) {
      fail('main AndroidManifest.xml 必須設定 dataExtractionRules 與 fullBackupContent');
    }
  }

  assertExists('mobile/android/app/src/main/res/xml/data_extraction_rules.xml');
  assertExists('mobile/android/app/src/main/res/xml/backup_rules.xml');

  const svcPath = assertExists(
    'mobile/android/app/src/main/java/app/hereon/mobile/HereonNodeService.kt',
  );
  if (svcPath) {
    const kt = fs.readFileSync(svcPath, 'utf8');
    if (!kt.includes('override fun onTimeout(')) {
      fail('HereonNodeService.kt 必須覆寫 onTimeout(startId: Int, fgsType: Int)');
    }
  }

  const actPath = assertExists(
    'mobile/android/app/src/main/java/app/hereon/mobile/MainActivity.kt',
  );
  if (actPath) {
    const kt = fs.readFileSync(actPath, 'utf8');
    if (!kt.includes('BuildConfig.IS_PLAY_STORE')) {
      fail('MainActivity.kt 必須依 BuildConfig.IS_PLAY_STORE 區分電池優化導引行為');
    }
  }
}

function checkDocsAndWorkflows() {
  for (const rel of [
    'docs/PRIVACY_POLICY.md',
    'docs/privacy-policy.html',
    'docs/invite.html',
    'docs/GOOGLE_PLAY_RELEASE.md',
    'docs/PLAY_LAUNCH_KIT.md',
    'docs/COLD_START_STRATEGY.md',
    '.github/workflows/google-play.yml',
    'scripts/generate-upload-keystore.ps1',
    'scripts/build-android.ps1',
  ]) {
    assertExists(rel);
  }
}

function checkFastlaneMetadata() {
  const locales = ['zh-TW', 'en-US', 'ja-JP', 'zh-CN'];
  const limits = [
    ['title.txt', 30],
    ['short_description.txt', 80],
    ['full_description.txt', 4000],
    ['changelogs/default.txt', 500],
  ];

  for (const loc of locales) {
    for (const [file, maxLen] of limits) {
      const rel = `mobile/android/fastlane/metadata/android/${loc}/${file}`;
      const full = assertExists(rel);
      if (!full) continue;
      const content = fs.readFileSync(full, 'utf8').trim();
      const charCount = [...content].length;
      if (charCount === 0) {
        fail(`${rel} 不可為空`);
      } else if (charCount > maxLen) {
        fail(`${rel} 字數超出 Google Play 上限：${charCount} > ${maxLen}`);
      }
    }
  }
}

function checkPlayAssets() {
  const icon = assertExists('mobile/android/play-assets/ic_launcher_512.png');
  if (icon) {
    const { width, height } = readPngDimensions(icon);
    if (width !== 512 || height !== 512) {
      fail(`ic_launcher_512.png 尺寸應為 512x512，目前為 ${width}x${height}`);
    }
  }

  const feature = assertExists('mobile/android/play-assets/feature_graphic_1024x500.png');
  if (feature) {
    const { width, height } = readPngDimensions(feature);
    if (width !== 1024 || height !== 500) {
      fail(`feature_graphic_1024x500.png 尺寸應為 1024x500，目前為 ${width}x${height}`);
    }
  }

  const shotsDir = assertExists('mobile/android/play-assets/screenshots');
  if (shotsDir) {
    const pngs = fs
      .readdirSync(shotsDir)
      .filter((n) => n.toLowerCase().endsWith('.png'))
      .sort();
    if (pngs.length < 2) {
      fail(`play-assets/screenshots 至少需準備 2 張手機截圖，目前僅 ${pngs.length} 張`);
    }
    for (const file of pngs) {
      const { width, height } = readPngDimensions(path.join(shotsDir, file));
      const ratio = Math.max(width / height, height / width);
      if (width < 320 || width > 3840 || height < 320 || height > 3840 || ratio > 2) {
        fail(`截圖 ${file} (${width}x${height}) 不符合 Google Play 尺寸規範（320..3840 px 且長寬比 <= 2:1）`);
      }
    }
  }

  assertExists('mobile/android/fastlane/metadata/android/zh-TW/images/phoneScreenshots/1.png');
}

try {
  checkGradleAndManifests();
  checkDocsAndWorkflows();
  checkFastlaneMetadata();
  checkPlayAssets();
} catch (err) {
  fail(err instanceof Error ? err.message : String(err));
}

if (hasError) {
  process.exit(1);
}
console.log('[PASS] Google Play 上架配置、四語商店文案、合規文件與商店圖素全數通過檢查！');
