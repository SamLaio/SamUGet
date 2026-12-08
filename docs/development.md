# 開發與驗收

## 油猴與瀏覽器整合

Firefox 和 Chrome 共用同一支油猴腳本。若同時使用兩個瀏覽器，請在各自的油猴選單貼上同一組配對碼。

1. 開啟 SamUGet，從工具列的「設定」按「複製配對碼」。
2. 在油猴建立新腳本，貼上 [samuget.user.js](../scripts/samuget.user.js) 的內容並儲存。開啟網頁，在油猴選單選「設定 SamUGet 配對碼」，貼上配對碼。
3. 保持 SamUGet 開啟。從油猴選單選「傳送目前網址到 SamUGet」，即可把瀏覽器網址列中的網址帶入「新增下載」，並在 SamUGet 選擇儲存位置及是否立即下載。

配對碼隨任務資料保存，重新開啟程式可沿用。從 PowerShell 也可直接執行 `.\samuget.exe "https://example.com/file.zip"`。

## 建置與檢查

使用 Rust 和 Cargo 建置。

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

## Windows EXE 建置

從專案根目錄執行。將 `$productVersion` 設為產品版號。Cargo 在 `target/` 保留建置檔，Windows EXE 直接交付到 `release/<產品版號>/`。

Windows x64 交付建置使用 [aria2 1.37.0 官方發行](https://github.com/aria2/aria2/releases/tag/release-1.37.0)的 `aria2-1.37.0-win-64bit-build1.zip`。解壓後設定 `SAMUGET_ARIA2_EXE` 為其中的 `aria2c.exe` 絕對路徑。此版 EXE 的 SHA-256 為 `BE2099C214F63A3CB4954B09A0BECD6E2E34660B886D4C898D260FEBFE9D70C2`。

```powershell
$productVersion = '0.2.2'
if ((Get-FileHash -LiteralPath $env:SAMUGET_ARIA2_EXE).Hash -ne 'BE2099C214F63A3CB4954B09A0BECD6E2E34660B886D4C898D260FEBFE9D70C2') {
    throw '內建 aria2 的 SHA-256 不符'
}
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Windows EXE 建置失敗' }
$releaseDir = Join-Path 'release' $productVersion
New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
$releaseExe = Join-Path $releaseDir 'samuget.exe'
Copy-Item -LiteralPath 'target/release/samuget.exe' -Destination $releaseExe
Copy-Item -LiteralPath 'target/release/samuget-cli.exe' -Destination $releaseDir
& (Join-Path $releaseDir 'samuget-cli.exe') --version
if ($LASTEXITCODE) { throw '無法執行交付的命令列工具' }
```

雙擊 `samuget.exe` 驗證視窗啟動與圖示。內建的 aria2 會在執行 BT 等任務時解出到應用程式資料目錄下的暫存資料夾，子程序結束後清除。隨交付版本保留 aria2 授權與來源資訊，並在沒有獨立 `aria2c.exe` 的環境驗收 BT。開發建置若未設定 `SAMUGET_ARIA2_EXE`，會使用同目錄或 PATH 上的獨立 aria2。

## Windows 實際下載測試

從專案根目錄執行。先完成上方的建置與複製步驟，再以交付目錄的 EXE 對指定網址發出實際下載請求。

圖形介面驗收時，直接開啟交付的 EXE，從工具列新增測試網址並指定 `testfile/` 下的儲存位置。在中間清單選取任務並開始下載，確認下載完成後可在左側「已完成」中找到任務。下列命令可重跑同一網址的下載驗證。

```powershell
$testUrl = 'https://mis.ntpc.edu.tw/app/index.php?Action=downloadfile&file=WW54RPOKRKKKCD11VSTWB424MO30FGLO&type=1'
$testRun = Join-Path 'testfile' (Get-Date -Format 'yyyyMMdd-HHmmss-fff')
New-Item -ItemType Directory -Path $testRun | Out-Null
$testState = Join-Path $testRun 'state'
$testExe = Join-Path (Join-Path 'release' $productVersion) 'samuget-cli.exe'
& $testExe --data-dir $testState add-to $testUrl $testRun
if ($LASTEXITCODE) { throw '無法建立測試任務' }
& $testExe --data-dir $testState run 1
if ($LASTEXITCODE) { throw '測試下載失敗' }
& $testExe --data-dir $testState list
if ($LASTEXITCODE) { throw '無法查詢測試任務' }
$testOutput = (Get-ChildItem -LiteralPath $testRun -Filter '*.zip' -File | Select-Object -First 1).FullName
Get-FileHash -LiteralPath $testOutput -Algorithm SHA256
$testArchive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $testOutput).Path)
try { $testArchive.Entries | Select-Object FullName, Length }
finally { $testArchive.Dispose() }
```

確認清單顯示「已完成」，且 ZIP 內含 `testfile.zero`。用 ZIP 工具檢查即可，無須解壓縮。首次驗證的 ZIP 為 101,949 位元組，內含 104,857,600 位元組的測試檔。遠端檔案可能更新，雜湊留作每次執行紀錄。

## Windows BT 實際下載測試

在「新增下載」輸入 [Tiny Core 2.x 種子網址](https://archive.org/download/tinycore_2.x/tinycore_2.x_archive.torrent)，將資料夾設在 `testfile/` 的獨立子目錄，勾選「建立後立即下載」。命令列可在 `samuget-cli.exe add-to <種子網址> <儲存資料夾>` 加上 `--start` 執行相同流程。確認任務顯示「已完成」及下載目錄包含 `tinycore_2.x/microcore_2.0.iso`。首次完整驗證下載 86 個檔案，共 371,774,324 位元組。

## 第一階段驗收範圍

以 uGet 2.2.3 桌面版為基準，詳見 [上游調查](../research-uget.md)。

- [x] 命令列新增與列出持久化任務、執行單一 HTTP／HTTPS 任務及保護既有輸出檔。
- [x] 下載中可新增入列，並能同時啟動多筆任務、分別顯示進度。
- [x] 設定同時下載上限，超過上限時依入列順序自動調度。
- [x] 拖曳調整排隊中的任務順序，後續下載依調整後的順序啟動。
- [ ] 錯誤重試及程式重啟後續傳。
- [x] Windows 圖形視窗、基本任務清單、來源檔名辨識、記憶最近使用的儲存資料夾與完成狀態篩選。
- [ ] 系統匣、排序、個別與全域限速、分類及其預設值、完整歷史紀錄、批次網址與剪貼簿監看。
- [x] 接上 aria2，在受控環境驗證種子檔及磁力連結的 BitTorrent 資料下載。
- [ ] 多連線與多鏡像、FTP 登入與匿名模式及 Metalink 的端到端驗收。
- [ ] 排程、下載完成後的動作、安靜模式、鍵盤快捷鍵、瀏覽器接管與站點整合，包括 YouTube 和 MEGA 的現況驗證。
- [ ] 對照上游原始碼及實際操作，補齊遺漏能力、驗證 Windows 封裝及新安裝流程。
