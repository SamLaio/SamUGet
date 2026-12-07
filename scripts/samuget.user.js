// ==UserScript==
// @name         傳送下載到 SamUGet
// @namespace    https://github.com/SamLaio/SamUGet
// @version      0.2.1
// @match        http://*/*
// @match        https://*/*
// @grant        GM_registerMenuCommand
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_xmlhttpRequest
// @connect      127.0.0.1
// @noframes
// ==/UserScript==

GM_registerMenuCommand("設定 SamUGet 配對碼", () => {
    const code = window.prompt("請在 SamUGet 的「設定」中複製配對碼，再貼到這裡。");
    if (code === null) return;
    if (!/^[0-9a-f]{32}$/i.test(code.trim())) {
        window.alert("配對碼必須是 32 位十六進位字元。");
        return;
    }
    GM_setValue("pairingCode", code.trim().toLowerCase());
});

GM_registerMenuCommand("傳送目前網址到 SamUGet", () => {
    const code = GM_getValue("pairingCode", "");
    if (!code) {
        window.alert("請先從油猴選單設定 SamUGet 配對碼。");
        return;
    }
    const unavailable = () => window.alert("無法連線。請確認 SamUGet 已開啟。");
    GM_xmlhttpRequest({
        method: "POST",
        url: "http://127.0.0.1:37241/download",
        headers: { Authorization: code, "Content-Type": "text/plain;charset=UTF-8" },
        data: window.location.href,
        anonymous: true,
        redirect: "error",
        timeout: 5000,
        onload: ({ status }) => {
            if (status === 202) return;
            if (status === 403) {
                window.alert("配對碼不符，請重新複製並設定。");
            } else if (status === 429) {
                window.alert("SamUGet 有多筆待處理網址，請先處理已開啟的新增下載視窗。");
            } else {
                window.alert("SamUGet 無法接收這個下載網址。");
            }
        },
        onerror: unavailable,
        ontimeout: unavailable,
    });
});
