## 變更摘要
請說明此 PR 解決的問題、實作的功能或重構重點。

## 關聯 Issue
Closes #

## 變更類型
- [ ] Bug 修復（`fix`）
- [ ] 新功能（`feat`）
- [ ] 程式碼重構或可維護性提升（`refactor`）
- [ ] 多國語言翻譯或文案調整（`i18n`）
- [ ] 文件或 CI 流程更新（`docs` / `ci`）

## 提交前檢查清單
- [ ] Rust 格式已統一：`cargo fmt --all -- --check` 通過
- [ ] Rust 靜態檢查無警告：`cargo clippy --workspace --all-targets -- -D warnings` 通過
- [ ] Rust 測試全數通過：`cargo test --workspace` 通過
- [ ] 前端型別、測試與建置通過：`cd web && npx tsc --noEmit && npm run test && npm run build`
- [ ] 四國語言與 UI 護欄通過：`node scripts/check-i18n.mjs` 通過
- [ ] 所有程式碼註解與新增文件符合專案規範，未殘留敏感金鑰或測試資料
