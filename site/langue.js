const siteLanguage = (() => {
  const control = document.querySelector("[data-site-language]");
  const key = control.dataset.siteLanguage + ".site-language";
  const choices = [...control.querySelectorAll("[data-language-choice]")];
  const callbacks = [];
  let saved;
  try { saved = localStorage.getItem(key); } catch { /* The site still works without storage. */ }
  const requested = new URLSearchParams(location.search).get("lang");
  let value = ["en", "fr"].includes(requested) ? requested : saved === "fr" ? "fr" : "en";

  function apply() {
    document.documentElement.lang = value;
    control.setAttribute("aria-label", value === "fr" ? "Langue du site" : "Website language");
    for (const choice of choices) choice.setAttribute("aria-pressed", String(choice.dataset.languageChoice === value));
  }

  apply();
  for (const choice of choices) {
    choice.addEventListener("click", () => {
      if (choice.dataset.languageChoice === value) return;
      value = choice.dataset.languageChoice;
      apply();
      if (requested === "en" || requested === "fr") {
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
    onChange(listener) { callbacks.push(listener); },
  };
})();
