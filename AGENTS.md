# SamUGet 專案慣例

## 專案與開發順序

SamUGet 是以 Windows 為優先的 Rust 下載管理器。依序完成下列階段。

1. 對照 uGet 2.2.3 桌面版逐項實作與驗收。上游功能與來源查閱 `research-uget.md`。
2. 加入可置頂的浮動圖示，讓使用者從瀏覽器拖放連結建立任務。
3. 在浮動圖示提供目前的下載進度。

Windows 桌面介面參照 uGet 2.2.3 的配置與操作流程。上方工具列提供任務操作，左側呈現分類與狀態，中央顯示任務清單，下方呈現下載狀態。

雙擊 `samuget.exe` 應直接開啟圖形介面，避免另開命令視窗。命令列入口 `samuget-cli.exe` 和圖形介面共用任務資料與下載邏輯。

目前產品版號為 `0.2.1`，Cargo 的版本來源為 `Cargo.toml`。專案採 GPLv3，授權識別碼為 `GPL-3.0-only`，全文見 `LICENSE`。

## 文件語言

自行撰寫的說明、文件、介面文字與使用者回覆一律使用正體中文（臺灣用語），包括 README、慣例檔、技能、發行說明、操作說明及進度訊息。程式識別字、API、檔名、外部產品名稱和第三方授權可保留原文。使用者當次明確指示優先。

## 文件分工

- README 的二級標題固定依序為「簡介」、「安裝」、「使用」、「參考專案」。「使用」應分別說明視窗版與命令列版，並提供可執行的命令範例。開發、建置、測試與簽章文件使用 `docs/development.md`。
- 在根目錄維護 `CHANGELOG.md`。版本紀錄與發行說明使用「版本、日期、新增／修改／刪除內容」格式，只記錄已完成的具體變更。測試紀錄、內部作業與待辦事項另存。
- 發行說明從該版 CHANGELOG 整理，並保留 CHANGELOG 隨原始碼追蹤。

## Git 操作授權

可讀取狀態、修改檔案、建置、測試與產生本機產物。只有使用者當次明確授權，才執行相應的 stage、commit、分支、push、tag、遠端 release 或資產上傳。各操作的授權獨立，先前回合的授權不自動延用。

## Commit 前檢查

核對需求範圍、程式差異與相關文件。執行 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`，並驗證受影響的操作。檢查 staged 差異，排除秘密、快取、下載檔和建置產物。

## Push 前檢查

完成 Commit 前檢查，核對目標遠端、分支、待推送的 commits 與版本。推送授權只涵蓋明確指定的範圍。

- 每次推送前都要檢查預定推送版本的根目錄 `README.md`，確認保有「簡介」、「安裝」、「使用」、「參考專案」四節。逐項核對公開功能、目前發行版本、安裝檔、使用步驟、命令範例、操作截圖及連結；發現缺漏或內容過時時，先補齊再推送。
- 「安裝」要列出 Firefox 擴充功能的版本、可用下載位置與 Firefox 附加元件商店上架狀態。「使用」要有獨立的 Firefox 擴充功能段落，說明安裝、配對、自動接手、手動傳送與下載略過清單。以 GitHub Release 與 Firefox 附加元件商店的實際狀態核對，並分別說明油猴腳本。
- 推送後核對 GitHub 目標分支上的 README 已顯示更新內容，且公開下載連結指向正確的附件。

## EXE 產出前版本檢查

核對 `Cargo.toml`、`Cargo.lock`、程式顯示版本與發行資料。若只有文件或打包內容改動，維持版號、核對 EXE 雜湊一致，保留既有程式碼 tag。程式或執行行為改動時評估升版，使用者明確指定的版本優先。

## Windows 下載驗證

變更下載行為或驗收 Windows EXE 時，依 [開發文件](docs/development.md#windows-實際下載測試)用 SamUGet 下載指定的新北市教育局測試檔。每次使用專案根目錄 `testfile/` 下的獨立子目錄保存下載檔與任務資料，確認任務完成且 ZIP 可讀。下載檔與任務資料排除於 Git。保留本機 HTTP 整合測試，讓自動驗證可以離線執行。

## Release 前檢查

確認建置來源對應預定版本，完成測試與 Windows 執行檢查，核對 EXE、授權、對應原始碼、發行說明和附件內容。本機打包與遠端發布分開處理。

## Release 輸出慣例

交付檔與 `release-notes.md` 放在 `release/<產品版號>/`。依 [開發文件](docs/development.md#windows-exe-建置)建置，將 Cargo 產物複製到該目錄，從交付路徑驗收並提供檔案連結。建置目錄及本機打包產物排除於 Git。

每個 GitHub Release 都須分別附上以下可單獨下載的檔案。

- 圖形介面版 `samuget.exe`。
- 命令列版 `samuget-cli.exe`。
- Windows x64 完整套件 `SamUGet-<產品版號>-windows-x64.zip`，包含兩個 EXE、共用油猴腳本、授權及執行所需檔案。
- Firefox 擴充功能暫用套件 `SamUGet-Firefox-<擴充功能版號>.zip`。
- 使用者已確認該版 Firefox ZIP 且 Mozilla 已完成簽署時，附上對應的正式安裝檔 `SamUGet-Firefox-<擴充功能版號>.xpi`。若當時仍待確認或簽署，待兩項完成後補上同一 GitHub Release。

發布前核對兩個獨立 EXE 各自與 Windows ZIP 內對應檔案的 SHA-256 一致。Firefox ZIP 與 XPI 各自獨立上傳。Firefox 擴充功能版號以其 `manifest.json` 為準。

Windows x64 交付版將 aria2 嵌入 SamUGet 執行檔，驗收時在同目錄沒有獨立 `aria2c.exe` 的情況下測試 BT。保留 aria2 的授權與來源資訊。

## 簽章設定慣例

Firefox 擴充功能每次改版先產出未簽署的暫用 ZIP，交由使用者驗收。只有使用者針對該版 ZIP 明確確認後，才向 Mozilla 送簽並產出正式安裝用的 XPI。

Windows Authenticode 簽章需求待確認。若日後啟用，開發文件只記錄憑證來源與讀取方式，私鑰及密碼留在本機秘密儲存。
