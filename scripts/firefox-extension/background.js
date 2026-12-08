const MENU_ID = "send-to-samuget";
const ENDPOINT = "http://127.0.0.1:37241/download";
const EARLY_DOWNLOAD_ORIGIN = "https://d1.wcdn.date";
const SIGNATURE_PARAMETERS = new Set([
    "sign", "signature", "sig", "x-amz-signature", "x-goog-signature",
]);
const FORWARDED_HEADERS = new Set([
    "referer", "cookie", "user-agent", "accept", "accept-language",
    "upgrade-insecure-requests", "sec-fetch-dest", "sec-fetch-mode",
    "sec-fetch-site", "sec-fetch-user",
]);

browser.runtime.onInstalled.addListener(() => {
    browser.menus.create({
        id: MENU_ID,
        title: "傳送到 SamUGet",
        contexts: ["page", "link"],
        documentUrlPatterns: ["http://*/*", "https://*/*"],
    });
});

browser.action.onClicked.addListener(() => browser.runtime.openOptionsPage());

async function showResult(tabId, message, failed = false) {
    const tab = tabId === undefined ? {} : { tabId };
    await browser.action.setTitle({ ...tab, title: message });
    await browser.action.setBadgeText({ ...tab, text: failed ? "!" : "" });
}

async function sendDownloadAddress(source, pairingCode, timeout = 5000, originalHeaders = []) {
    try {
        const headers = new Headers({
            Authorization: pairingCode,
            "Content-Type": "text/plain;charset=UTF-8",
        });
        for (const {name, value} of originalHeaders) {
            const lower = name.toLowerCase();
            if (!value || !FORWARDED_HEADERS.has(lower)) continue;
            const key = "X-Samuget-" + lower;
            if (lower === "cookie" && headers.has(key)) {
                headers.set(key, headers.get(key) + "; " + value);
            } else {
                headers.set(key, value);
            }
        }
        const { status } = await fetch(ENDPOINT, {
            method: "POST",
            headers,
            body: source,
            credentials: "omit",
            redirect: "error",
            signal: AbortSignal.timeout(timeout),
        });
        return status;
    } catch {
        return 0;
    }
}

function connectionError(status) {
    if (status === 0) return "無法連到 SamUGet。請確認桌面程式已開啟。";
    if (status === 403) return "配對碼不符，請重新複製並儲存。";
    if (status === 409) return "符合 SamUGet 略過清單，由 Firefox 下載。";
    if (status === 429) return "請先處理 SamUGet 的新增下載視窗。";
    return "SamUGet 無法接收這個網址。";
}

browser.runtime.onMessage.addListener((message, sender) => {
    if (message?.type !== "test-pairing" || sender.url !== browser.runtime.getURL("options.html")) return;
    // The bridge checks authentication before rejecting an invalid address.
    return sendDownloadAddress("pairing-test", message.pairingCode).then(status => ({
        text: status === 400 ? "已連到 SamUGet，配對碼正確。" : connectionError(status),
    }));
});

function earlyDownload(address) {
    return address?.origin === EARLY_DOWNLOAD_ORIGIN
        && address.pathname === "/download"
        && !address.username && !address.password
        && ["key", "name", "expiry", "sign"].every(key => address.searchParams.get(key));
}

browser.webRequest.onBeforeSendHeaders.addListener(async (request) => {
    if (request.incognito || request.tabId < 0 || request.method !== "GET"
        || !earlyDownload(URL.parse(request.url))) return {};

    const { pairingCode, autoTakeover = true } = await browser.storage.local.get([
        "pairingCode", "autoTakeover",
    ]);
    if (!pairingCode || !autoTakeover) return {};

    const status = await sendDownloadAddress(request.url, pairingCode, 2000, request.requestHeaders);
    const accepted = status === 202;
    void showResult(undefined, accepted ? "已在 Firefox 發送前交給 SamUGet" : connectionError(status), !accepted && status !== 409)
        .catch(() => {});
    return accepted ? { cancel: true } : {};
}, { urls: [EARLY_DOWNLOAD_ORIGIN + "/download*"] }, ["blocking", "requestHeaders"]);

browser.downloads.onCreated.addListener(async (item) => {
    if (item.incognito || item.byExtensionId || item.paused || item.state !== "in_progress") return;
    const { pairingCode, autoTakeover = true } = await browser.storage.local.get([
        "pairingCode", "autoTakeover",
    ]);
    if (!pairingCode || !autoTakeover) return;

    const source = URL.parse(item.url);
    if (!source || !["http:", "https:"].includes(source.protocol)
        || source.username || source.password) return;
    const addresses = [source, URL.parse(item.finalUrl ?? "")];
    // A matching download here was already allowed through. Do not try a second handoff.
    if (addresses.some(earlyDownload)) return;
    const keepBrowserDownload = addresses.some(address =>
        address && [...address.searchParams].some(([key, value]) =>
            value && SIGNATURE_PARAMETERS.has(key.toLowerCase())));
    const [current] = await browser.downloads.search({ id: item.id });
    if (current?.state !== "in_progress" || current.paused) return;
    const status = await sendDownloadAddress(item.url, pairingCode);
    if (status !== 202) {
        await showResult(undefined, connectionError(status), status !== 409);
        return;
    }
    // A signed address may fail when requested a second time.
    if (keepBrowserDownload) {
        await showResult(undefined, "已傳送到 SamUGet，Firefox 仍繼續下載");
        return;
    }

    // Let Firefox continue until the desktop has received the URL.
    try {
        const [pending] = await browser.downloads.search({ id: item.id });
        if (pending?.state === "in_progress" && !pending.paused) {
            await browser.downloads.cancel(item.id);
        }
        await showResult(undefined, "已傳送到 SamUGet");
    } catch {
        await showResult(undefined, "已傳送到 SamUGet，請確認 Firefox 的下載狀態", true);
    }
});

browser.menus.onClicked.addListener(sendToSamUGet);

async function sendToSamUGet(info, tab) {
    if (info.menuItemId !== MENU_ID) return;

    const { pairingCode } = await browser.storage.local.get("pairingCode");
    if (!pairingCode) {
        await browser.runtime.openOptionsPage();
        return;
    }

    const source = info.linkUrl ?? info.pageUrl;
    if (!source || !/^(https?|s?ftp|magnet):/i.test(source)) {
        await showResult(tab?.id, "SamUGet 不支援這個網址", true);
        return;
    }

    const status = await sendDownloadAddress(source, pairingCode);
    if (status === 202) {
        await showResult(tab?.id, "已傳送到 SamUGet");
    } else {
        await showResult(tab?.id, connectionError(status), status !== 409);
    }
}
