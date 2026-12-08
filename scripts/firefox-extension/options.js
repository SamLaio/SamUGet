const form = document.querySelector("form");
const input = document.querySelector("#pairing-code");
const autoTakeover = document.querySelector("#auto-takeover");
const testConnection = document.querySelector("#test-connection");
const result = document.querySelector("#result");

browser.storage.local.get(["pairingCode", "autoTakeover"]).then(settings => {
    if (settings.pairingCode && !input.value) input.value = settings.pairingCode;
    autoTakeover.checked = settings.autoTakeover ?? true;
});

function readPairingCode() {
    const pairingCode = input.value.trim().toLowerCase();
    if (!/^[0-9a-f]{32}$/.test(pairingCode)) {
        result.textContent = "請貼上 SamUGet 的 32 位配對碼。";
        input.focus();
        return;
    }
    return pairingCode;
}

form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const pairingCode = readPairingCode();
    if (!pairingCode) return;
    await browser.storage.local.set({ pairingCode, autoTakeover: autoTakeover.checked });
    input.value = pairingCode;
    result.textContent = "已儲存設定。";
});

testConnection.addEventListener("click", async () => {
    const pairingCode = readPairingCode();
    if (!pairingCode) return;
    testConnection.disabled = true;
    result.textContent = "正在測試連線…";
    try {
        const response = await browser.runtime.sendMessage({ type: "test-pairing", pairingCode });
        result.textContent = response.text;
    } catch {
        result.textContent = "無法執行測試，請重新載入擴充功能。";
    } finally {
        testConnection.disabled = false;
    }
});
