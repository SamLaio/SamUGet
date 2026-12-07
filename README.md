# SamUGet

## 簡介

SamUGet 是以 Rust 開發的 Windows 下載管理器，操作介面參考 uGet。支援 HTTP／HTTPS、FTP／SFTP、BitTorrent、磁力連結與 Metalink。可以同時下載多個任務、拖曳調整排隊順序，並透過桌面浮動圖示新增下載、查看進度。

SamUGet 採 [GPLv3 授權](LICENSE)。

## 安裝

Windows x64 版內建 aria2，可直接執行。

- **圖形介面版**　下載 [samuget.exe](https://github.com/SamLaio/SamUGet/releases/download/v0.1/samuget.exe)，雙擊開啟。
- **完整套件**　下載 [Windows x64 ZIP](https://github.com/SamLaio/SamUGet/releases/download/v0.1/SamUGet-0.1-windows-x64.zip)，解壓縮後執行 `samuget.exe`。ZIP 另附命令列工具 `samuget-cli.exe` 與授權文件。

其他版本請見 [GitHub Releases](https://github.com/SamLaio/SamUGet/releases)。

## 使用

### 視窗版

![SamUGet 主視窗，左側是任務分類，上方是工具列，中間是下載清單](docs/screenshots/task-list.png)

1. 點選工具列的「新增下載」，貼上網址或磁力連結，也可用「選擇檔案」加入本機種子檔或 Metalink。
2. 指定儲存資料夾。勾選「建立後立即下載」後按「加入佇列」，或稍後從清單選取任務並按「開始下載」。
3. 在「設定」調整同時下載數量。超過上限的任務會排隊，拖曳排隊任務可調整啟動順序。

![新增下載對話框，可輸入網址、選擇檔案與儲存資料夾，並勾選立即下載](docs/screenshots/add-download.png)

也可將瀏覽器連結或種子檔拖到浮動圖示來新增任務。滑鼠移到圖示上可查看各未完成任務的進度。下載完成後，選取任務並點選「開啟檔案位置」，即可在檔案總管找到檔案。

![浮動圖示及滑鼠移入後的進度清單，皆顯示 guide.zip 已下載 45%](docs/screenshots/floating-progress.png)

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
