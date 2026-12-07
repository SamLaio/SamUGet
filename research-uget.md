# uGet 2 桌面版調查

查閱日期為 2026-12-07。SamUGet 工作目錄原先僅見 Graft 工作階段快取，未見 Git 目錄、應用程式原始碼或既有文件目錄，因此將本筆記放在工作目錄根層。

## 架構與功能

- uGet 是桌面下載管理器，提供下載佇列、暫停與續傳、剪貼簿監看、批次下載、分類、分段下載及限速。分類可各自設定下載預設值，供分類中的任務繼承。 [SourceForge 專案頁](https://sourceforge.net/projects/urlget/) · [Fedora 套件資料](https://packages.fedoraproject.org/pkgs/uget/uget/)
- uGet 2 桌面版以 C 和 GTK 3 實作，使用 Autoconf／Automake。建置配置要求 GTK 3.4 以上、pthread 和 libcurl。上游的 Windows 發行說明記載使用 MSYS2 和 MinGW 建置。 [上游建置配置](https://sourceforge.net/p/urlget/uget2/ci/master/tree/configure.ac) · [上游發行說明](https://sourceforge.net/projects/urlget/files/uget%20%28stable%29/2.2.3/)
- 原始碼分為 GTK 介面（`ui-gtk/`）、應用程式與任務邏輯（`uget/`，包含 `UgetApp` 和 `UgetTask`）及共用函式庫（`uglib/`）。傳輸相關模組以 `UgetPlugin` 為介面，原始碼包含 curl、aria2、媒體及 MEGA 外掛。libcurl 是建置相依套件，aria2 則是可選的替代後端。 [上游原始碼樹](https://sourceforge.net/p/urlget/uget2/ci/master/tree/) · [下載核心目錄](https://sourceforge.net/p/urlget/uget2/ci/master/tree/uget/) · [Arch Linux 套件相依資料](https://archlinux.org/packages/extra/x86_64/uget/)

## 授權

- 桌面版上游附有 GNU LGPL 2.1 授權全文，Fedora 套件標示為 `LGPL-2.1-or-later`。若採用特定檔案、媒體資產或第三方元件，應以實際納入的版本與檔案授權聲明為準。 [上游 COPYING](https://sourceforge.net/p/urlget/uget2/ci/master/tree/COPYING) · [Fedora 套件授權資料](https://packages.fedoraproject.org/pkgs/uget/uget/)

## 發行與維護

- SourceForge 的桌面穩定版清單最新為 2.2.3。發行說明標示 2020-01-01，原始碼壓縮檔的時間戳是 2019-12-31 UTC。Windows 另有 2021-05-05 上傳的 32 位元 GTK 3 套件 `uget-2.2.3-2-win32+gtk3.7z`，頁首的預設下載仍指向 2.2.1。 [穩定版清單](https://sourceforge.net/projects/urlget/files/uget%20%28stable%29/) · [2.2.3 檔案清單與發行說明](https://sourceforge.net/projects/urlget/files/uget%20%28stable%29/2.2.3/)
- uGet 的 GitHub README 明示專案目前未積極開發。SourceForge 的桌面原始碼 `master` 指向 2024-01-15 的 `7867bf`，其變更是採用下載目錄作為預設位置。SourceForge 專案總覽另顯示 2024-10-21 為站點更新日期。Fedora 繼續提供基於 2.2.3 的套件修訂。 [uGet GitHub README](https://github.com/ugetdm/uget#readme) · [SourceForge 桌面原始碼樹](https://sourceforge.net/p/urlget/uget2/ci/master/tree/) · [SourceForge 專案總覽](https://sourceforge.net/projects/urlget/) · [Fedora 套件版本](https://packages.fedoraproject.org/pkgs/uget/uget/)
