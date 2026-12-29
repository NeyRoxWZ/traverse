function copyStatusText(key) {
  const messages = window.siteI18n?.[siteLanguage.value]?.copy ?? window.siteI18n?.en?.copy ?? {};
  return messages[key] ?? window.siteI18n?.en?.copy?.[key] ?? key;
}

for (const button of document.querySelectorAll("[data-copy-command]")) {
  const panel = button.closest(".suite-brew");
  const code = panel.querySelector("code");
  const status = panel.querySelector("[role=status]");
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code.textContent.trim());
      status.textContent = copyStatusText("copied");
    } catch {
      const selection = window.getSelection();
      if (selection) {
        const range = document.createRange();
        range.selectNodeContents(code);
        selection.removeAllRanges();
        selection.addRange(range);
      }
      status.textContent = copyStatusText("selected");
    }
  });
  siteLanguage.onChange(() => { status.textContent = ""; });
}
