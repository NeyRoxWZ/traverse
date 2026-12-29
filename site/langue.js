const siteLanguage = (() => {
  const control = document.querySelector("[data-site-language]");
  const key = control.dataset.siteLanguage + ".site-language";
  const callbacks = [];
  const fallbackLabels = { en: "Website language", fr: "Langue du site", "zh-Hans": "网站语言", "zh-Hant": "網站語言" };
  const languages = [
    { code: "en", short: "EN", name: "English" },
    { code: "fr", short: "FR", name: "Français" },
    { code: "zh-Hans", short: "简", name: "简体中文" },
    { code: "zh-Hant", short: "繁", name: "繁體中文" },
  ].map((language) => ({
    ...language,
    controlLabel: window.siteI18n?.[language.code]?.controlLabel ?? fallbackLabels[language.code],
  }));
  const byCode = new Map(languages.map((language) => [language.code, language]));
  const defaultCode = languages[0].code;

  control.textContent = "";
  const choices = languages.map((language) => {
    const button = document.createElement("button");
    button.type = "button";
    button.lang = language.code;
    button.dataset.languageChoice = language.code;
    button.setAttribute("aria-label", language.name);
    button.setAttribute("aria-pressed", "false");
    button.textContent = language.short;
    control.append(button);
    return button;
  });

  let saved;
  try { saved = localStorage.getItem(key); } catch { /* The site still works without storage. */ }
  const requested = new URLSearchParams(location.search).get("lang");
  let value = byCode.has(requested) ? requested : byCode.has(saved) ? saved : defaultCode;

  function apply() {
    document.documentElement.lang = value;
    const current = byCode.get(value) ?? byCode.get(defaultCode);
    const label = window.siteI18n?.[current.code]?.controlLabel ?? current.controlLabel;
    control.setAttribute("aria-label", label);
    for (const choice of choices) choice.setAttribute("aria-pressed", String(choice.dataset.languageChoice === value));
  }

  apply();
  for (const choice of choices) {
    choice.addEventListener("click", () => {
      const next = choice.dataset.languageChoice;
      if (next === value) return;
      value = next;
      apply();
      if (requested && byCode.has(requested)) {
        const url = new URL(location.href);
        url.searchParams.set("lang", value);
        history.replaceState(null, "", url);
      }
      try { localStorage.setItem(key, value); } catch { /* Preference lasts for this page. */ }
      callbacks.forEach((listener) => listener());
    });
  }

  return {
    get value() { return value; },
    languages,
    onChange(listener) { callbacks.push(listener); },
  };
})();
