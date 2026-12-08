# Firefox 下載接手

SamUGet 的 Firefox 擴充功能可監聽 Firefox 建立的下載。配對後預設接手所有網站的 HTTP／HTTPS 下載。擴充功能沿用 SamUGet 的配對碼。

## 正式安裝與設定

1. 從 [SamUGet v0.2.3 的 GitHub 發行頁](https://github.com/SamLaio/SamUGet/releases/tag/v0.2.3) 下載 `SamUGet-Firefox-0.2.14.xpi`。在 Firefox 開啟 `about:addons`，從齒輪選單選「從檔案安裝附加元件」並選取 XPI。Mozilla 簽署版會在 Firefox 重新啟動後保留。
2. 開啟 SamUGet，從「設定」複製配對碼。點選 Firefox 工具列的擴充功能圖示，在設定頁貼上配對碼，按「測試連線」確認後再按「儲存」。
3. 保留「自動接手所有網站的 HTTP／HTTPS 下載」勾選。取消勾選並儲存後，仍可用右鍵手動傳送。

在 SamUGet 的「設定」展開「下載略過清單」，可逐行加入完整主機名稱，或加入不含查詢參數的 HTTP／HTTPS 網址來限制路徑。主機名稱只比對該主機。網址規則也涵蓋該路徑下的子路徑。命中時 Firefox 照常下載，SamUGet 不會新增任務。全新安裝的清單為空白。若要清除先前儲存的測試規則，在清單刪除該行，再按「儲存略過清單」。

Firefox 會在 SamUGet 接收網址後取消仍在進行的原下載。接著在 SamUGet 的「新增下載」確認資料夾，再建立任務。若 SamUGet 未開、配對失敗或未接收，Firefox 會繼續原本的下載。很快完成的檔案可能已由 Firefox 存下。從 SamUGet 取消已接收的對話框後，可回到 Firefox 重新發起下載。

對 `d1.wcdn.date/download` 上同時有 `key`、`name`、`expiry`、`sign` 的 GET 請求，擴充功能在 Firefox 送出請求前先把網址交給 SamUGet。若 Firefox 原請求有帶 `Referer`、`Cookie`、`User-Agent`、`Accept`、`Accept-Language`、`Upgrade-Insecure-Requests` 或 `Sec-Fetch-*`，也會一併交接。SamUGet 重新導向時只保留 User-Agent、Accept 及 Accept-Language。Cookie、Referer 及導覽上下文限於原請求。HTTP 錯誤會顯示是原始網址或轉址後的主機回應。Cookie 留在程式記憶體，重新啟動後須重新交接。SamUGet 接收後，Firefox 不會向該下載網址發出請求。若 SamUGet 未接收，Firefox 會沿用原請求。請搭配支援這些標頭的 SamUGet 0.2.2 建置。

其他帶有簽名欄位的網址仍會送到 SamUGet，Firefox 的原下載也會繼續。其他交接路徑只傳送網址。需要 Cookie 或 POST 內容的下載，SamUGet 可能無法重試。私人瀏覽、其他擴充功能發起的下載和 `blob:` 下載維持由 Firefox 處理。

## 本機驗收

[Firefox 暫用 ZIP](https://github.com/SamLaio/SamUGet/releases/download/v0.2.3/SamUGet-Firefox-0.2.14.zip) 適合測試。在 Firefox 開啟 `about:debugging#/runtime/this-firefox`，點選「載入暫用附加元件」，選擇 `SamUGet-Firefox-0.2.14.zip`，或選擇原始碼中的 [manifest.json](../scripts/firefox-extension/manifest.json)。重新啟動後需重新載入。 [Mozilla 暫用安裝說明](https://extensionworkshop.com/documentation/develop/temporary-installation-in-firefox/)
