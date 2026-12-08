# SamUGet

## 簡介

SamUGet 是以 Rust 開發的 Windows 下載管理器，操作介面參考 uGet。支援 HTTP／HTTPS、FTP／SFTP、BitTorrent、磁力連結與 Metalink。可以同時下載多個任務、拖曳調整排隊順序，並透過桌面浮動圖示新增下載、查看進度。

SamUGet 採 [GPLv3 授權](LICENSE)。

## 安裝

Windows x64 版內建 aria2，可直接執行。

- **圖形介面版**　下載 [samuget.exe](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/samuget.exe)，雙擊開啟。
- **命令列版**　下載 [samuget-cli.exe](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/samuget-cli.exe)，在 PowerShell 執行。
- **完整套件**　下載 [Windows x64 ZIP](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/SamUGet-0.2.3-windows-x64.zip)，解壓縮後執行 `samuget.exe`。ZIP 另附命令列工具、Firefox 和 Chrome 共用的油猴腳本與授權文件。

- **Firefox 擴充功能**　下載 Mozilla 簽署的 [SamUGet-Firefox-0.2.14.xpi](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/SamUGet-Firefox-0.2.14.xpi)，依下方 [Firefox 擴充功能安裝與使用](#firefox-擴充功能安裝與使用) 完成安裝與配對。這一版透過 GitHub 發行，尚未上架 Firefox 附加元件商店。

各版本請見 [GitHub Releases](https://github.com/SamLaio/SamUGet/releases)。

## 使用

### 視窗版

![SamUGet 主視窗，左側是任務分類，上方是工具列，中間是下載清單](docs/screenshots/task-list.png)

1. 點選工具列的「新增下載」，貼上網址或磁力連結，也可用「選擇檔案」加入本機種子檔或 Metalink。
2. 指定儲存資料夾。勾選「建立後立即下載」後按「加入佇列」，或稍後從清單選取任務並按「開始下載」。
3. 在「設定」的「固定下載路徑」可逐行新增常用資料夾。新增下載時，點「路徑」即可從最近五筆或固定路徑選取。
4. 在「設定」調整同時下載數量。超過上限的任務會排隊，拖曳排隊任務可調整啟動順序。

![新增下載對話框，可輸入網址、選擇檔案與儲存資料夾，並勾選立即下載](docs/screenshots/add-download.png)

將瀏覽器連結或種子檔拖到浮動圖示，或單擊圖示，可以新增任務。雙擊浮動圖示會顯示主視窗。滑鼠移到圖示上可查看各未完成任務的進度。下載完成後，可用清單上方的「開啟檔案位置」在檔案總管找到檔案。

![浮動圖示及滑鼠移入後的進度清單，皆顯示 guide.zip 已下載 45%](docs/screenshots/floating-progress.png)

在「設定」勾選「最小化到通知欄」後，最小化會將主視窗收進 Windows 工作列的通知區域，雙擊 SamUGet 通知欄圖示可還原主視窗。右鍵選單與浮動圖示相同，可新增任務、開始下載、暫停下載、顯示視窗或結束程式。

### 油猴安裝與使用

Firefox 和 Chrome 共用同一支腳本。配對和傳送網址都從 Tampermonkey（油猴）選單操作。

1. **安裝油猴**　依瀏覽器選擇 [Firefox 附加元件](https://addons.mozilla.org/firefox/addon/tampermonkey/) 或 [Chrome 安裝頁](https://www.tampermonkey.net/index.php?browser=chrome)。
2. **安裝腳本**　從油猴選單開啟「新增腳本」，把 [SamUGet 油猴腳本](scripts/samuget.user.js) 的完整內容貼入編輯器並儲存，然後重新整理網頁。完整 ZIP 內也有 `scripts/samuget.user.js`。
3. **配對**　開啟 SamUGet，在「設定」點選「複製配對碼」。回到瀏覽器，從油猴選單點選「設定 SamUGet 配對碼」並貼上。若同時使用 Firefox 和 Chrome，請在兩個瀏覽器各貼一次同一組碼。
4. **傳送下載**　保持 SamUGet 開啟。在瀏覽器的油猴選單選「傳送目前網址到 SamUGet」。網址會帶入 SamUGet 的「新增下載」，確認儲存位置後即可建立任務。

Chrome 138 以上請在 `chrome://extensions` 開啟 Tampermonkey 的「詳細資料」，啟用「允許使用者指令碼」。 [Tampermonkey 說明](https://www.tampermonkey.net/faq.php?locale=en&q=Q209)

### Firefox 擴充功能安裝與使用

SamUGet 0.2.3 的 Firefox 擴充功能可接手瀏覽器下載，也可從右鍵選單傳送連結。正式安裝檔請見 [GitHub v0.2.3 發行頁](https://github.com/SamLaio/SamUGet/releases/tag/v0.2.3)。

1. 下載 [SamUGet-Firefox-0.2.14.xpi](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/SamUGet-Firefox-0.2.14.xpi)。在 Firefox 開啟 `about:addons`，從齒輪選單選「從檔案安裝附加元件」，選取該檔案。
2. 在 SamUGet「設定」複製配對碼，開啟 Firefox 工具列的 SamUGet 擴充功能，貼上配對碼並按「測試連線」，確認成功後儲存。
3. 保持 SamUGet 開啟，照常在 Firefox 點擊下載連結，擴充功能會自動將支援的下載交給 SamUGet。SamUGet 接收後，Firefox 會取消仍在進行的原下載。也可以對連結按右鍵，選擇「傳送到 SamUGet」。
4. 需要由 Firefox 原生下載的網址，可逐行加入 SamUGet「設定 → 下載略過清單」。預設清單為空白。

[Firefox 擴充功能使用說明](docs/firefox-download-handoff.md)

### 命令列版

解壓縮完整套件，在包含 `samuget-cli.exe` 的資料夾開啟 PowerShell。將範例網址換成要下載的網址，並指定儲存資料夾。命令列版與視窗版共用任務清單。

```powershell
.\samuget-cli.exe add-to "https://example.com/file.zip" ".\downloads"
.\samuget-cli.exe list
.\samuget-cli.exe run 1
```

`add-to` 建立任務，`list` 顯示任務編號與狀態。`run 1` 會開始任務 1，請將 `1` 換成清單中要下載的任務編號。新增時可在 `add-to` 的命令末尾加上 `--start`，直接開始下載。執行 `.\samuget-cli.exe --help` 可查看其他命令。

![命令列使用本機測試網址新增任務、查詢狀態並開始下載，最後顯示已完成](docs/screenshots/command-line.png)

## 參考專案

- **uGet** 提供桌面介面與下載工作流程的設計參考。 [uGet 專案頁](https://sourceforge.net/projects/urlget/)
- **aria2** 提供 BitTorrent、磁力連結、Metalink 和 FTP／SFTP 的下載引擎。 [aria2 專案頁](https://github.com/aria2/aria2)
