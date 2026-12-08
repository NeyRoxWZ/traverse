for (const button of document.querySelectorAll("[data-copy-command]")) {
  const panel = button.closest(".suite-brew");
  const code = panel.querySelector("code");
  const status = panel.querySelector("[role=status]");
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code.textContent.trim());
      status.textContent = siteLanguage.value === "fr" ? "Commande copiée." : "Command copied.";
    } catch {
      const selection = window.getSelection();
      if (selection) {
        const range = document.createRange();
        range.selectNodeContents(code);
        selection.removeAllRanges();
        selection.addRange(range);
      }
      status.textContent = siteLanguage.value === "fr" ? "Copiez le texte sélectionné." : "Copy the selected text.";
    }
  });
  siteLanguage.onChange(() => { status.textContent = ""; });
}
