#!/usr/bin/env node
/**
 * HereOn 多國語言完整性驗證腳本（零外部依賴）：
 * 1. 檢查 web/src/i18n/locales/{zh-TW,en,ja,zh-CN}.ts 鍵值集合、空字串與 {var} 佔位符一致；
 * 2. 檢查 Android 四語 strings.xml 鍵值集合、空字串與 %1$s 佔位符一致；
 * 3. 檢查所有 <input type="file"> 均已隱藏（避免洩漏瀏覽器作業系統語言原生按鈕）。
 */

import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

let hasError = false;
function fail(msg) {
  console.error(`[FAIL] ${msg}`);
  hasError = true;
}

function loadLocaleObject(filePath, varName) {
  const src = fs.readFileSync(filePath, 'utf8');
  // 移除 TypeScript 專屬型別語法並改為可直接於沙箱執行的純物件指派
  const cleaned = src
    .replace(/^\s*import\s+type\s+.*?;\s*$/gm, '')
    .replace(/^\s*export\s+type\s+.*?;\s*$/gm, '')
    .replace(
      new RegExp(`export\\s+const\\s+${varName}(?:\\s*:\\s*[^=]+)?\\s*=`),
      `result =`,
    )
    .replace(/\s+as\s+const\s*;/g, ';');

  const sandbox = { result: null };
  vm.runInNewContext(cleaned, sandbox, { filename: filePath });
  if (!sandbox.result || typeof sandbox.result !== 'object') {
    throw new Error(`無法解析語系字典：${filePath}`);
  }
  return sandbox.result;
}

function extractCurlyPlaceholders(str) {
  const matches = str.match(/\{[a-zA-Z0-9_]+\}/g) || [];
  return [...new Set(matches)].sort();
}

function extractAndroidFormatSpecs(str) {
  const matches = str.match(/%\d+\$[sd]/g) || [];
  return [...new Set(matches)].sort();
}

function parseAndroidStringsXml(filePath) {
  const src = fs.readFileSync(filePath, 'utf8');
  const map = new Map();
  const re = /<string\s+name="([^"]+)">([\s\S]*?)<\/string>/g;
  let m;
  while ((m = re.exec(src)) !== null) {
    const [, key, value] = m;
    if (map.has(key)) {
      fail(`${path.relative(ROOT, filePath)} 出現重複鍵值：${key}`);
    }
    map.set(key, value);
  }
  return map;
}

function checkWebLocales() {
  const files = [
    ['zh-TW', 'web/src/i18n/locales/zh-TW.ts', 'zhTW'],
    ['en', 'web/src/i18n/locales/en.ts', 'en'],
    ['ja', 'web/src/i18n/locales/ja.ts', 'ja'],
    ['zh-CN', 'web/src/i18n/locales/zh-CN.ts', 'zhCN'],
  ];

  const dicts = new Map();
  for (const [locale, rel, varName] of files) {
    dicts.set(locale, loadLocaleObject(path.join(ROOT, rel), varName));
  }

  const baseKeys = Object.keys(dicts.get('zh-TW'));
  const baseKeySet = new Set(baseKeys);

  for (const [locale, dict] of dicts.entries()) {
    const keys = Object.keys(dict);
    const keySet = new Set(keys);
    for (const k of baseKeys) {
      if (!keySet.has(k)) {
        fail(`前端字典 ${locale} 缺少鍵值：${k}`);
      }
    }
    for (const k of keys) {
      if (!baseKeySet.has(k)) {
        fail(`前端字典 ${locale} 出現多餘鍵值：${k}`);
      }
      const val = dict[k];
      if (typeof val !== 'string' || val.trim().length === 0) {
        fail(`前端字典 ${locale}.${k} 為空字串或非字串`);
      }
    }
  }

  const baseDict = dicts.get('zh-TW');
  for (const key of baseKeys) {
    const expectedVars = extractCurlyPlaceholders(String(baseDict[key]));
    for (const [locale, dict] of dicts.entries()) {
      if (locale === 'zh-TW') continue;
      const actualVars = extractCurlyPlaceholders(String(dict[key] ?? ''));
      if (JSON.stringify(expectedVars) !== JSON.stringify(actualVars)) {
        fail(
          `前端字典佔位符不一致 [${key}]：zh-TW=${JSON.stringify(expectedVars)} vs ${locale}=${JSON.stringify(actualVars)}`,
        );
      }
    }
  }

  console.log(`[OK] 前端四語字典通過檢查（各 ${baseKeys.length} 個鍵值與佔位符完全一致）`);
}

function checkAndroidStrings() {
  const locales = [
    ['en (values)', 'mobile/android/app/src/main/res/values/strings.xml'],
    ['zh-TW', 'mobile/android/app/src/main/res/values-zh-rTW/strings.xml'],
    ['zh-CN', 'mobile/android/app/src/main/res/values-zh-rCN/strings.xml'],
    ['ja', 'mobile/android/app/src/main/res/values-ja/strings.xml'],
  ];

  const parsed = new Map();
  for (const [name, rel] of locales) {
    parsed.set(name, parseAndroidStringsXml(path.join(ROOT, rel)));
  }

  const baseMap = parsed.get('en (values)');
  const baseKeys = [...baseMap.keys()];

  for (const [name, map] of parsed.entries()) {
    for (const k of baseKeys) {
      if (!map.has(k)) {
        fail(`Android strings.xml (${name}) 缺少鍵值：${k}`);
      }
    }
    for (const [k, v] of map.entries()) {
      if (!baseMap.has(k)) {
        fail(`Android strings.xml (${name}) 出現多餘鍵值：${k}`);
      }
      if (v.trim().length === 0) {
        fail(`Android strings.xml (${name}).${k} 為空字串`);
      }
      const expectedSpecs = extractAndroidFormatSpecs(baseMap.get(k) ?? '');
      const actualSpecs = extractAndroidFormatSpecs(v);
      if (JSON.stringify(expectedSpecs) !== JSON.stringify(actualSpecs)) {
        fail(
          `Android strings.xml 格式佔位符不一致 [${k}]：base=${JSON.stringify(expectedSpecs)} vs ${name}=${JSON.stringify(actualSpecs)}`,
        );
      }
    }
  }

  console.log(`[OK] Android 四語 strings.xml 通過檢查（各 ${baseKeys.length} 個鍵值完全一致）`);
}

function extractJsxInputTags(content) {
  const tags = [];
  let idx = 0;
  while ((idx = content.indexOf('<input', idx)) !== -1) {
    const nextCh = content[idx + 6];
    if (nextCh && !/[\s/>]/.test(nextCh)) {
      idx += 6;
      continue;
    }
    let i = idx + 6;
    let braceDepth = 0;
    let quote = null;
    while (i < content.length) {
      const ch = content[i];
      if (quote) {
        if (ch === '\\') {
          i += 2;
          continue;
        }
        if (ch === quote) quote = null;
      } else {
        if (ch === '"' || ch === "'" || ch === '`') {
          quote = ch;
        } else if (ch === '{') {
          braceDepth += 1;
        } else if (ch === '}') {
          braceDepth = Math.max(0, braceDepth - 1);
        } else if (ch === '>' && braceDepth === 0) {
          tags.push(content.slice(idx, i + 1));
          i += 1;
          break;
        }
      }
      i += 1;
    }
    idx = i;
  }
  return tags;
}

function checkHiddenFileInputs() {
  const targets = [path.join(ROOT, 'web/src/App.tsx')];
  const pendingDirs = [path.join(ROOT, 'web/src/components')];
  while (pendingDirs.length > 0) {
    const dir = pendingDirs.pop();
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const fullPath = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        pendingDirs.push(fullPath);
      } else if (entry.isFile() && entry.name.endsWith('.tsx')) {
        targets.push(fullPath);
      }
    }
  }

  let totalFileInputs = 0;
  for (const filePath of targets) {
    const content = fs.readFileSync(filePath, 'utf8');
    const inputTags = extractJsxInputTags(content);
    for (const tag of inputTags) {
      if (/type\s*=\s*["']file["']/.test(tag)) {
        totalFileInputs += 1;
        if (!/className\s*=\s*["'][^"']*\bhidden\b[^"']*["']/.test(tag)) {
          fail(
            `${path.relative(ROOT, filePath)} 發現未隱藏的原生 <input type="file">，請改用多國語自訂按鈕：${tag}`,
          );
        }
      }
    }
  }

  console.log(`[OK] 已驗證所有檔案選取元件（共 ${totalFileInputs} 處均已隱藏原生按鈕）`);
}

function checkNoNativeConfirmDialogs() {
  const srcRoot = path.join(ROOT, 'web/src');
  const pendingDirs = [srcRoot];
  let checkedFiles = 0;

  while (pendingDirs.length > 0) {
    const dir = pendingDirs.pop();
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const fullPath = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        pendingDirs.push(fullPath);
      } else if (entry.isFile() && /\.(ts|tsx)$/.test(entry.name)) {
        checkedFiles += 1;
        const lines = fs.readFileSync(fullPath, 'utf8').split(/\r?\n/);
        lines.forEach((line, idx) => {
          const trimmed = line.trim();
          if (trimmed.startsWith('//') || trimmed.startsWith('/*') || trimmed.startsWith('*')) {
            return;
          }
          if (/(?:window\.)?(?:confirm|alert)\s*\(/.test(trimmed)) {
            fail(
              `${path.relative(ROOT, fullPath)}:${idx + 1} 發現禁用原生彈窗 confirm()/alert()，請改用 useConfirm() 或 Toast：${trimmed}`,
            );
          }
        });
      }
    }
  }

  console.log(`[OK] 已驗證前端原始碼無原生 confirm()/alert()（共檢查 ${checkedFiles} 支檔案）`);
}

try {
  checkWebLocales();
  checkAndroidStrings();
  checkHiddenFileInputs();
  checkNoNativeConfirmDialogs();
} catch (err) {
  fail(err instanceof Error ? err.message : String(err));
}

if (hasError) {
  process.exit(1);
}
console.log('[PASS] 所有 i18n 與前端檔案按鈕完整性檢查皆通過！');
