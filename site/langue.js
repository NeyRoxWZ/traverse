const siteLanguage = (() => {
  const selector = document.querySelector("[data-site-language]");
  const key = selector.dataset.siteLanguage + ".site-language";
  let saved;
  try { saved = localStorage.getItem(key); } catch { /* The site still works without storage. */ }
  const requested = new URLSearchParams(location.search).get("lang");
  selector.value = ["en", "fr"].includes(requested) ? requested : saved === "fr" ? "fr" : "en";

  function apply() {
    document.documentElement.lang = selector.value;
    selector.setAttribute("aria-label", selector.value === "fr" ? "Langue du site" : "Website language");
  }

  apply();
  selector.addEventListener("change", () => {
    apply();
    if (requested === "en" || requested === "fr") {
      const url = new URL(location.href);
      url.searchParams.set("lang", selector.value);
      history.replaceState(null, "", url);
    }
    try { localStorage.setItem(key, selector.value); } catch { /* Preference lasts for this page. */ }
  });

  return {
    get value() { return selector.value; },
    onChange(listener) { selector.addEventListener("change", listener); },
  };
})();
