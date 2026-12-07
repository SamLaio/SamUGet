# SamUGet 專案慣例

## 專案與開發順序

SamUGet 是以 Windows 為優先的 Rust 下載管理器。依序完成下列階段。

1. 對照 uGet 2.2.3 桌面版逐項實作與驗收。上游功能與來源查閱 `research-uget.md`。
2. 加入可置頂的浮動圖示，讓使用者從瀏覽器拖放連結建立任務。
3. 在浮動圖示提供目前的下載進度。

Windows 桌面介面參照 uGet 2.2.3 的配置與操作流程。上方工具列提供任務操作，左側呈現分類與狀態，中央顯示任務清單，下方呈現下載狀態。

雙擊 `samuget.exe` 應直接開啟圖形介面，避免另開命令視窗。命令列入口 `samuget-cli.exe` 和圖形介面共用任務資料與下載邏輯。

目前產品版號為 `0.2`，Cargo 的版本來源為 `Cargo.toml` 中的 `0.2.0`。專案採 GPLv3，授權識別碼為 `GPL-3.0-only`，全文見 `LICENSE`。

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

## EXE 產出前版本檢查

核對 `Cargo.toml`、`Cargo.lock`、程式顯示版本與發行資料。若只有文件或打包內容改動，維持版號、核對 EXE 雜湊一致，保留既有程式碼 tag。程式或執行行為改動時評估升版，使用者明確指定的版本優先。

## Windows 下載驗證

變更下載行為或驗收 Windows EXE 時，依 [開發文件](docs/development.md#windows-實際下載測試)用 SamUGet 下載指定的新北市教育局測試檔。每次使用專案根目錄 `testfile/` 下的獨立子目錄保存下載檔與任務資料，確認任務完成且 ZIP 可讀。下載檔與任務資料排除於 Git。保留本機 HTTP 整合測試，讓自動驗證可以離線執行。

## Release 前檢查

確認建置來源對應預定版本，完成測試與 Windows 執行檢查，核對 EXE、授權、對應原始碼、發行說明和附件內容。本機打包與遠端發布分開處理。

## Release 輸出慣例

Windows EXE 的交付路徑固定為 `release/<產品版號>/samuget.exe`。依 [開發文件](docs/development.md#windows-exe-建置)建置並將 Cargo 產物複製到該路徑。從交付路徑執行驗收並提供檔案連結。ZIP 與 `release-notes.md` 也放在同一版本目錄。ZIP 應含已驗證的 EXE、授權及執行需要的檔案，並核對包內 EXE 與交付版本的 SHA-256。建置目錄及本機打包產物排除於 Git。

每個 GitHub Release 都應同時附上可單獨下載的圖形介面版 `samuget.exe` 和完整套件 `SamUGet-<產品版號>-windows-x64.zip`。發布前確認獨立 EXE 與 ZIP 內的 `samuget.exe` 的 SHA-256 一致。

Windows x64 交付版將 aria2 嵌入 SamUGet 執行檔，驗收時在同目錄沒有獨立 `aria2c.exe` 的情況下測試 BT。保留 aria2 的授權與來源資訊。

## 簽章設定慣例

Windows Authenticode 簽章需求待確認。若日後啟用，開發文件只記錄憑證來源與讀取方式，私鑰及密碼留在本機秘密儲存。
