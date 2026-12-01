/* Traverse — site: translations, scroll reveals, and the two-screen demo. */
(() => {
  "use strict";

  // ------------------------------------------------------------------ i18n
  const FR = {
    "nav.demo": "Démo", "nav.features": "Fonctions", "nav.privacy": "Confidentialité", "nav.faq": "FAQ", "nav.download": "Télécharger",
    "hero.eyebrow": "Gratuit · Open source · Mac et Windows",
    "hero.t1": "Une souris.", "hero.t2": "Tous tes ordis.",
    "hero.lead": "Pousse le curseur contre le bord de l'écran : il passe sur l'ordinateur d'à côté, avec ton clavier, ton presse-papier et tes fichiers.",
    "hero.dl": "Télécharger", "hero.try": "Essaie-le ici", "hero.free": "sans compte",
    "demo.t1": "Pousse.", "demo.t2": "Ça passe.",
    "demo.hint": "Bouge ta souris sur l'écran du PC, puis pousse contre le bord qui fait face au Mac.",
    "demo.hint2": "Tu es sur le Mac. Pousse dans l'autre sens pour revenir sur le PC.",
    "demo.hintScroll": "Fais défiler : regarde le curseur passer d'un écran à l'autre.",
    "demo.where": "Le Mac est", "demo.left": "À gauche", "demo.right": "À droite", "demo.below": "En dessous",
    "demo.doc": "Rapport — Notes", "demo.m1": "Fichier", "demo.m2": "Édition", "demo.m3": "Présentation", "demo.photos": "Photos",
    "demo.on": "Souris et clavier sur",
    "dir.eyebrow": "Dans tous les sens", "dir.title": "Avec tous tes ordinateurs.",
    "dir.sub": "Windows ou Mac, dans n'importe quel sens. Installe Traverse sur chacun, c'est tout.",
    "dir.c1": "Windows ⇄ Mac", "dir.c1p": "Ctrl et Cmd inversés, raccourcis traduits.",
    "dir.c2": "Windows ⇄ Windows", "dir.c2p": "Ta tour et ton portable, un seul clavier.",
    "dir.c3": "Mac ⇄ Mac", "dir.c3p": "Un iMac et un MacBook, une seule souris.",
    "dir.you": "Toi", "dir.four": "Jusqu'à 4 ordinateurs, un de chaque côté de ton écran.",
    "feat.files": "Des fichiers d'un écran à l'autre", "feat.filesp": "Glisse un fichier contre le bord, ou envoie-le depuis l'icône de la barre des menus.",
    "feat.keysp": "Alt+Tab devient Cmd+Tab, Alt+F4 devient Cmd+Q. Toutes les dispositions de clavier marchent.",
    "feat.push": "Jamais par accident", "feat.pushp": "Il ne passe que si tu forces un instant contre le bord. Jamais pendant un jeu en plein écran.",
    "feat.lock": "Privé et chiffré", "feat.lockp": "Tout reste sur ton réseau. Pas de compte, pas de serveur, aucun suivi.",
    "feat.clipp": "Copie sur un ordinateur, colle sur l'autre. Texte, images, fichiers et dossiers.",
    "feat.eyebrow": "Tout suit", "feat.title": "Bien plus qu'une souris.",
    "feat.clip": "Presse-papier partagé", "feat.drag": "Glisse des fichiers", "feat.dragp": "Glisse un fichier contre le bord et lâche-le sur l'autre écran. Il arrive dans le dossier de ton choix.",
    "feat.send": "Envoie des fichiers", "feat.sendp": "Depuis l'icône de la barre des menus, ou clic droit › Envoyer vers › Traverse.",
    "feat.keys": "Raccourcis traduits", "feat.links": "Liens", "feat.linksp": "Glisse un lien de l'autre côté : il s'ouvre dans le navigateur de l'autre ordinateur.",
    "feat.pair": "Appairage en un clic", "feat.pairp": "Les ordinateurs se trouvent tout seuls. Clique sur Connecter, accepte sur l'autre.",
    "feat.panic": "Touche panique", "feat.panicp": "Ctrl+Alt+Échap : chaque ordinateur reprend sa souris.",
    "feat.awake": "Jamais en veille", "feat.awakep": "En option : l'ordinateur reste éveillé, écran allumé.",
    "feat.lang": "6 langues", "feat.langp": "Français, English, Español, Deutsch, Português, Italiano.",
    "feat.upd": "Des mises à jour qui demandent", "feat.updp": "Téléchargements vérifiés, installés quand tu le décides, jamais en plein pilotage.",
    "game.eyebrow": "Volontaire, par conception", "game.title": "Il ne saute jamais par accident.",
    "game.sub": "Le curseur ne change d'ordinateur que si tu forces un instant contre le bord. Une courte animation qui déforme l'écran montre la poussée qui monte.",
    "game.l1": "Aucun passage quand un jeu ou une vidéo est en plein écran.", "game.l2": "Aucun passage quand une appli cache ou bloque le curseur.", "game.l3": "Ta propre liste d'applis qui gardent toujours la souris.",
    "priv.eyebrow": "Privé", "priv.title": "Rien ne quitte ton réseau.",
    "priv.sub": "Pas de compte, pas de serveur, aucun suivi. Tout ce qui passe entre tes ordinateurs est chiffré avec une clé qu'eux seuls connaissent.",
    "priv.s1": "de latence sur ton réseau", "priv.s2": "compte ou serveur", "priv.s3": "chiffrement Poly1305, appairage X25519", "priv.s4": "de processeur au repos, quelques Mo",
    "cmp.eyebrow": "Comparer", "cmp.title": "Gratuit, et pensé autrement.",
    "cmp.r1": "Gratuit et open source", "cmp.r3": "Pas de serveur/client à configurer", "cmp.r4": "Appairage en un clic", "cmp.r5": "Passage volontaire (pousser)",
    "cmp.r6": "Attentif aux jeux et au plein écran", "cmp.r7": "Raccourcis traduits", "cmp.winonly": "Windows seulement", "cmp.code": "code", "cmp.partial": "partiel",
    "cmp.note": "Comparaison selon ce que nous savons de chaque projet. Corrections bienvenues.",
    "dl.title": "Installe Traverse.", "dl.sub": "Sur chaque ordinateur, sur le même Wi-Fi ou la même box. Un petit assistant fait le reste.",
    "dl.win": "Télécharger pour Windows", "dl.winp": "Lance-le : Traverse s'installe tout seul et démarre avec Windows.",
    "dl.mac": "Télécharger pour Mac", "dl.macp": "Ouvre-le et glisse Traverse dans Applications.", "dl.all": "Toutes les versions et leurs nouveautés",
    "faq.title": "Questions.",
    "faq.q1": "C'est vraiment gratuit ?", "faq.a1": "Oui. Gratuit et open source (GPL-3.0). Sans compte, sans cloud, sans suivi.",
    "faq.q2": "Ça marche par Internet ?", "faq.a2": "Non, seulement sur ton réseau local (même Wi-Fi ou même box). C'est ce qui le rend rapide et privé.",
    "faq.q3": "Et avec les jeux ?", "faq.a3": "Traverse ne change jamais d'ordinateur quand une appli est en plein écran ou quand un jeu cache la souris. Pour un jeu en fenêtre, ajoute-le dans Réglages › Passage › Applis exclues.",
    "faq.q4": "Tous mes ordinateurs doivent avoir la même version ?", "faq.a4": "Oui. Si l'un d'eux a une ancienne version, Traverse te dit lequel mettre à jour et les garde séparés en attendant.",
    "faq.q5": "Les ordinateurs ne se voient pas.", "faq.a5": "Vérifie qu'ils sont sur le même réseau et que le pare-feu autorise Traverse (Windows le demande au premier lancement). Tu peux aussi taper l'adresse IP de l'autre dans Réglages › Appareils.",
    "faq.q6": "Et Linux ?", "faq.a6": "Pas pour l'instant : on ne publie que ce qu'on peut tester sur de vraies machines.",
    "foot.changes": "Nouveautés", "foot.security": "Sécurité", "foot.issues": "Signaler un bug",
    "steps.title": "Prêt en une minute.",
    "steps.s1": "Installe", "steps.s1p": "Sur chaque ordinateur, sur le même Wi-Fi.",
    "steps.s2": "Connecte", "steps.s2p": "Clique sur Connecter, accepte sur l'autre. Aucun code à taper.",
    "steps.s3": "Pousse", "steps.s3p": "Pousse le curseur contre le bord. C'est tout.",
    "keys.title": "Tes raccourcis, traduits.", "keys.sub": "Garde les raccourcis que tu connais : Traverse les change en ceux de l'autre système.",
    "keys.try": "Astuce : clique ici, puis appuie sur un raccourci de ton clavier.",
    "dyn.rec": "Recommandé pour toi", "dyn.yours": "Ton raccourci",
    "dyn.dlMac": "Télécharger pour Mac", "dyn.dlWin": "Télécharger pour Windows",
  };
  const EN_DYN = {
    "demo.hint2": "You're on the Mac now. Push the other way to go back to the PC.",
    "demo.hintScroll": "Scroll: watch the cursor cross from one screen to the other.",
    "dyn.dlMac": "Download for Mac", "dyn.dlWin": "Download for Windows",
    "dyn.rec": "Recommended for you", "dyn.yours": "Your shortcut",
  };
  const nodes = [...document.querySelectorAll("[data-i18n]")];
  const EN = Object.assign(Object.fromEntries(nodes.map(n => [n.dataset.i18n, n.innerHTML])), EN_DYN);
  let lang = localStorage.getItem("lang") || ((navigator.language || "").toLowerCase().startsWith("fr") ? "fr" : "en");
  const t = k => (lang === "fr" ? FR[k] : EN[k]) ?? EN[k] ?? k;
  const applyLang = () => {
    document.documentElement.lang = lang;
    for (const n of nodes) n.innerHTML = t(n.dataset.i18n);
    document.getElementById("lang").textContent = lang === "fr" ? "EN" : "FR";
    applyOS();
    demo.refreshText();
    if (window.__kb) window.__kb();
  };
  document.getElementById("lang").addEventListener("click", () => {
    lang = lang === "fr" ? "en" : "fr";
    localStorage.setItem("lang", lang);
    applyLang();
  });

  // ------------------------------------------------------------------ download button for this system
  const ua = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent;
  const mobile = /iPhone|iPad|iPod|Android/i.test(navigator.userAgent) || (navigator.maxTouchPoints > 1 && /Mac/i.test(ua) && !/Macintosh.*Chrome/i.test(navigator.userAgent) && "ontouchend" in document);
  const os = mobile ? "" : /Mac/i.test(ua) ? "mac" : /Win/i.test(ua) ? "win" : "";
  function applyOS() {
    const b = document.getElementById("hero-dl");
    if (os === "mac") { b.href = "https://github.com/NeyRoxWZ/traverse/releases/latest/download/Traverse-macos.dmg"; b.querySelector("span").textContent = t("dyn.dlMac"); }
    if (os === "win") { b.href = "https://github.com/NeyRoxWZ/traverse/releases/latest/download/Traverse-windows-x64.exe"; b.querySelector("span").textContent = t("dyn.dlWin"); }
    if (os) document.getElementById(os === "mac" ? "dl-mac" : "dl-win").classList.add("mine");
    // The hero button gets this system's logo in front of its text.
    if (os && !b.querySelector(".os-logo")) b.insertAdjacentHTML("afterbegin", document.querySelector(os === "mac" ? "#dl-mac .os-logo" : "#dl-win .os-logo").outerHTML);
  }

  // Latest stable version.
  fetch("https://api.github.com/repos/NeyRoxWZ/traverse/releases/latest")
    .then(r => (r.ok ? r.json() : null))
    .then(j => { if (j && j.tag_name) document.getElementById("ver").textContent = j.tag_name; })
    .catch(() => {});

  // ------------------------------------------------------------------ reveals + nav colour
  const io = new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); } }), { rootMargin: "0px 0px -8% 0px" });
  document.querySelectorAll(".reveal").forEach(el => io.observe(el));
  const nav = document.getElementById("nav");
  const darkSecs = [...document.querySelectorAll(".stage")];
  const navLinks = [...document.querySelectorAll(".links a")];
  const secs = navLinks.map(a => document.querySelector(a.getAttribute("href")));
  const navTone = () => {
    const box = nav.firstElementChild.getBoundingClientRect(), y = box.top + box.height / 2;
    nav.classList.toggle("on-dark", darkSecs.some(s => { const r = s.getBoundingClientRect(); return r.top <= y && r.bottom > y; }));
    nav.classList.toggle("scrolled", scrollY > 30);
    const max = document.documentElement.scrollHeight - innerHeight;
    nav.style.setProperty("--p", max > 0 ? (scrollY / max).toFixed(4) : 0);
    let here = -1;
    secs.forEach((sec, i) => { if (sec && sec.getBoundingClientRect().top < innerHeight * 0.45) here = i; });
    navLinks.forEach((a, i) => a.classList.toggle("here", i === here));
  };

  // Mobile menu.
  const burger = document.getElementById("burger");
  const setMenu = open => { nav.classList.toggle("open", open); burger.setAttribute("aria-expanded", open); };
  burger.addEventListener("click", () => setMenu(!nav.classList.contains("open")));
  document.querySelectorAll("#sheet a").forEach(a => a.addEventListener("click", () => setMenu(false)));
  addEventListener("scroll", () => { if (nav.classList.contains("open")) setMenu(false); }, { passive: true });

  // Cascades: neighbours appear one after the other.
  for (const group of document.querySelectorAll(".grid, .dl-cards, .faq, .combos, .steps")) {
    [...group.children].forEach((el, i) => el.style.setProperty("--d", `${i * 0.08}s`));
  }
  // FAQ: answers open and close smoothly.
  const smooth = !matchMedia("(prefers-reduced-motion: reduce)").matches;
  for (const d of document.querySelectorAll(".faq details")) {
    const sum = d.querySelector("summary"), ans = d.querySelector(".ans");
    let anim = null;
    sum.addEventListener("click", e => {
      if (!smooth) return;
      e.preventDefault();
      const from = d.offsetHeight;
      if (anim) anim.cancel();
      const opening = !d.open || d.classList.contains("closing");
      d.classList.toggle("closing", !opening);
      if (opening) d.open = true;
      const to = opening ? sum.offsetHeight + ans.offsetHeight : sum.offsetHeight;
      d.style.overflow = "hidden";
      anim = d.animate({ height: [`${from}px`, `${to}px`] }, { duration: opening ? 520 : 420, easing: "cubic-bezier(.2,.8,.2,1)" });
      ans.animate(opening ? { opacity: [0, 1], transform: ["translateY(-8px)", "none"] } : { opacity: [1, 0], transform: ["none", "translateY(-6px)"] },
        { duration: opening ? 520 : 300, easing: "cubic-bezier(.2,.8,.2,1)", fill: "forwards" });
      anim.onfinish = () => {
        if (!opening) d.open = false;
        d.classList.remove("closing");
        d.style.overflow = "";
        anim = null;
      };
    });
  }

  // Icons draw themselves in.
  document.querySelectorAll(".icon > *").forEach(el => el.setAttribute("pathLength", "1"));

  // Light on the glass follows the pointer; the app icon tilts toward it.
  const fine = matchMedia("(hover: hover) and (pointer: fine)").matches;
  if (fine) {
    let ev = null;
    addEventListener("pointermove", e => {
      if (!ev) requestAnimationFrame(() => {
        const g = ev.target.closest && ev.target.closest(".glass");
        if (g) {
          const r = g.getBoundingClientRect();
          g.style.setProperty("--mx", `${ev.clientX - r.left}px`);
          g.style.setProperty("--my", `${ev.clientY - r.top}px`);
        }
        for (const t of document.querySelectorAll(".icon-tile")) {
          const r = t.getBoundingClientRect();
          const dx = (ev.clientX - (r.left + r.width / 2)) / innerWidth, dy = (ev.clientY - (r.top + r.height / 2)) / innerHeight;
          t.style.setProperty("--ry", `${(dx * 16).toFixed(2)}deg`);
          t.style.setProperty("--rx", `${(-dy * 16).toFixed(2)}deg`);
        }
        ev = null;
      });
      ev = e;
    }, { passive: true });
  }

  // ------------------------------------------------------------------ steps: the line fills as you scroll
  const stepsTrack = document.getElementById("steps-track");
  const fillSteps = () => {
    const r = stepsTrack.getBoundingClientRect();
    const k = Math.min(1, Math.max(0, (innerHeight * 0.8 - r.top) / (r.height + innerHeight * 0.3)));
    stepsTrack.style.setProperty("--fill", k.toFixed(3));
  };
  addEventListener("scroll", fillSteps, { passive: true });
  fillSteps();

  // ------------------------------------------------------------------ shortcut translator
  (() => {
    const SC = [
      { fr: "Copier", en: "Copy", w: ["Ctrl", "C"], m: ["Cmd", "C"] },
      { fr: "Coller", en: "Paste", w: ["Ctrl", "V"], m: ["Cmd", "V"] },
      { fr: "Annuler", en: "Undo", w: ["Ctrl", "Z"], m: ["Cmd", "Z"] },
      { fr: "Changer d'appli", en: "Switch apps", w: ["Alt", "Tab"], m: ["Cmd", "Tab"] },
      { fr: "Fermer l'appli", en: "Quit app", w: ["Alt", "F4"], m: ["Cmd", "Q"] },
      { fr: "Capture d'écran", en: "Screenshot", w: ["Win", "Shift", "S"], m: ["Cmd", "Shift", "4"] },
      { fr: "Tout sélectionner", en: "Select all", w: ["Ctrl", "A"], m: ["Cmd", "A"] },
      { fr: "Enregistrer", en: "Save", w: ["Ctrl", "S"], m: ["Cmd", "S"] },
    ];
    const kb = document.getElementById("kb"), A = document.getElementById("kb-a"), B = document.getElementById("kb-b");
    const label = document.getElementById("kb-label"), chips = document.getElementById("kb-chips");
    const from = document.getElementById("kb-from"), to = document.getElementById("kb-to");
    let dir = "w2m", cur = 0, custom = null, auto = true;
    const cap = k => {
      const shift = lang === "fr" ? "maj" : "shift";
      const map = { Cmd: ["⌘", "cmd"], Shift: ["⇧", shift], Ctrl: ["ctrl", ""], Alt: ["alt", ""], Win: ["win", ""], Tab: ["⇥", "tab"] };
      const [main, sub] = map[k] || [k, ""];
      return `<kbd class="${main.length > 2 ? "wide" : ""}">${main}${sub ? `<small>${sub}</small>` : ""}</kbd>`;
    };
    const row = (el, keys, delay) => {
      el.innerHTML = keys.map((k, i) => (i ? '<span class="plus">+</span>' : "") + cap(k)).join("");
      el.querySelectorAll("kbd").forEach((k, i) => k.style.setProperty("--k", `${delay + i * 0.07}s`));
    };
    function render() {
      const s = custom || SC[cur];
      const [a, b] = dir === "w2m" ? [s.w, s.m] : [s.m, s.w];
      from.textContent = dir === "w2m" ? "Windows" : "Mac";
      to.textContent = dir === "w2m" ? "Mac" : "Windows";
      row(A, a, 0);
      row(B, b, 0.28);
      label.textContent = custom ? t("dyn.yours") : s[lang];
      chips.innerHTML = SC.map((x, i) => `<button type="button" class="${!custom && i === cur ? "on" : ""}" data-i="${i}">${x[lang]}</button>`).join("");
      kb.querySelectorAll(".kb-dir button").forEach(b2 => b2.classList.toggle("on", b2.dataset.dir === dir));
    }
    window.__kb = render;
    chips.addEventListener("click", e => {
      const b = e.target.closest("button");
      if (!b) return;
      auto = false; custom = null; cur = +b.dataset.i; render();
    });
    kb.querySelectorAll(".kb-dir button").forEach(b => b.addEventListener("click", () => { auto = false; dir = b.dataset.dir; render(); }));
    // Press a real shortcut while the panel has focus.
    kb.addEventListener("pointerdown", () => kb.focus());
    kb.addEventListener("focus", () => kb.classList.add("listening"));
    kb.addEventListener("blur", () => kb.classList.remove("listening"));
    kb.addEventListener("keydown", e => {
      if (!(e.ctrlKey || e.metaKey || e.altKey)) return;
      const k = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.code === "F4" ? "F4" : e.code === "Tab" ? "Tab" : null;
      if (!k) return;
      e.preventDefault();
      auto = false;
      const mac = e.metaKey;
      dir = mac ? "m2w" : "w2m";
      const mods = mac ? ["Cmd"] : [e.ctrlKey ? "Ctrl" : "Alt"];
      if (e.shiftKey) mods.push("Shift");
      const pressed = [...mods, k];
      const i = SC.findIndex(s => (mac ? s.m : s.w).join() === pressed.join());
      if (i >= 0) { custom = null; cur = i; }
      else {
        const other = mac ? ["Ctrl", ...(e.shiftKey ? ["Shift"] : []), k] : [e.ctrlKey ? "Cmd" : "Alt", ...(e.shiftKey ? ["Shift"] : []), k];
        custom = mac ? { m: pressed, w: other } : { w: pressed, m: other };
      }
      render();
      A.querySelectorAll("kbd").forEach(x => x.classList.add("press"));
    });
    // Plays by itself while visible, until you touch it.
    let visible = false;
    new IntersectionObserver(es => { visible = es[0].isIntersecting; }, { threshold: 0.4 }).observe(kb);
    setInterval(() => {
      if (!auto || !visible || document.hidden) return;
      cur = (cur + 1) % SC.length;
      if (cur === 0) dir = dir === "w2m" ? "m2w" : "w2m";
      render();
    }, 2600);
    render();
  })();

  // ------------------------------------------------------------------ the demo
  const demo = (() => {
    const sec = document.getElementById("demo");
    const desk = document.getElementById("desk");
    const cur = document.getElementById("vcursor");
    const ripple = document.getElementById("ripple");
    const meter = document.getElementById("meter");
    const who = document.getElementById("who");
    const hint = document.getElementById("demo-hint");
    const target = document.getElementById("mac-target");
    const macWin = document.getElementById("mac-window");
    const D = { pc: document.getElementById("pc-display"), mac: document.getElementById("mac-display") };
    const NAME = { pc: "PC", mac: "Mac" };
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;

    let mode = "";            // "live" (mouse) or "scroll" (touch / small screens)
    let active = "pc";
    let pos = { x: 0, y: 0 };
    let pressure = 0, lastPush = 0, cooldown = 0, frac = 0.5, switched = false;

    const other = a => (a === "pc" ? "mac" : "pc");
    const rel = el => {
      const d = desk.getBoundingClientRect(), r = el.getBoundingClientRect();
      return { l: r.left - d.left, t: r.top - d.top, r: r.right - d.left, b: r.bottom - d.top, w: r.width, h: r.height };
    };
    // Which edge of `a` faces the other screen: axis and direction.
    const edgeOf = a => {
      const A = rel(D[a]), B = rel(D[other(a)]);
      const dx = (B.l + B.w / 2) - (A.l + A.w / 2), dy = (B.t + B.h / 2) - (A.t + A.h / 2);
      return Math.abs(dx) > Math.abs(dy) ? { axis: "x", s: Math.sign(dx) } : { axis: "y", s: Math.sign(dy) };
    };
    // Point on the facing edge of `a`, `f` along it, `inset` px inside.
    const edgePoint = (a, f, inset) => {
      const R = rel(D[a]), E = edgeOf(a);
      if (E.axis === "x") return { x: E.s > 0 ? R.r - inset : R.l + inset, y: R.t + f * R.h };
      return { x: R.l + f * R.w, y: E.s > 0 ? R.b - inset : R.t + inset };
    };
    const clampTo = (a, p) => {
      const R = rel(D[a]);
      return { x: Math.min(R.r - 2, Math.max(R.l + 1, p.x)), y: Math.min(R.b - 3, Math.max(R.t + 1, p.y)) };
    };
    const fracOf = (a, p) => {
      const R = rel(D[a]), E = edgeOf(a);
      return E.axis === "x" ? (p.y - R.t) / R.h : (p.x - R.l) / R.w;
    };

    function setActive(a) {
      active = a;
      D.pc.classList.toggle("active", a === "pc");
      D.mac.classList.toggle("active", a === "mac");
      if (who.textContent !== NAME[a]) {
        who.textContent = NAME[a];
        const chip = who.closest(".chip");
        chip.classList.remove("pop"); void chip.offsetWidth; chip.classList.add("pop");
      }
      refreshText();
    }
    function refreshText() {
      if (mode === "scroll") hint.textContent = t("demo.hintScroll");
      else hint.textContent = t(switched && active === "mac" ? "demo.hint2" : "demo.hint");
    }

    function paint() {
      cur.style.transform = `translate(${pos.x - 2}px, ${pos.y - 2}px)`;
      meter.style.width = `${Math.round(pressure * 100)}%`;
      const p = Math.min(1, pressure);
      for (const a of ["pc", "mac"]) {
        const R = rel(D[a]);
        const bulge = D[a].querySelector(".bulge"), arrive = D[a].querySelector(".arrive");
        if (a === active && p > 0.01) {
          const e = edgePoint(a, frac, 0);
          bulge.style.left = `${e.x - R.l}px`; bulge.style.top = `${e.y - R.t}px`;
          bulge.style.opacity = Math.min(1, p * 1.5);
          bulge.style.transform = `translate(-50%, -50%) scale(${0.35 + p * 0.85})`;
          const E = edgeOf(a), deg = (p * 5).toFixed(2);
          D[a].style.transform = reduce ? "" : E.axis === "x" ? `perspective(900px) rotateY(${-E.s * deg}deg)` : `perspective(900px) rotateX(${E.s * deg}deg)`;
        } else {
          bulge.style.opacity = 0;
          D[a].style.transform = "";
        }
        if (a !== active && p > 0.01) {
          const e = edgePoint(a, frac, 0);
          arrive.style.left = `${e.x - R.l}px`; arrive.style.top = `${e.y - R.t}px`;
          arrive.style.opacity = p * 0.85;
        } else arrive.style.opacity = 0;
      }
    }

    function cross(silent) {
      const to = other(active);
      setActive(to);
      pressure = 0;
      pos = edgePoint(to, frac, 7);
      if (!silent && !reduce) {
        ripple.style.left = `${pos.x}px`; ripple.style.top = `${pos.y}px`;
        ripple.classList.remove("go"); void ripple.offsetWidth; ripple.classList.add("go");
      }
    }

    // ---------- live mode: your mouse drives the virtual cursor
    function onMove(e) {
      if (mode !== "live") return;
      const d = desk.getBoundingClientRect();
      const real = { x: e.clientX - d.left, y: e.clientY - d.top };
      const R = rel(D[active]), E = edgeOf(active);
      pos = clampTo(active, real);
      const beyond = E.axis === "x" ? (E.s > 0 ? real.x > R.r : real.x < R.l) : (E.s > 0 ? real.y > R.b : real.y < R.t);
      const out = (E.axis === "x" ? e.movementX : e.movementY) * E.s;
      const now = performance.now();
      if (beyond && out > 0 && now > cooldown) {
        frac = Math.min(0.97, Math.max(0.03, fracOf(active, pos)));
        pressure += out / 170;
        lastPush = now;
        if (pressure >= 1) {
          switched = true;
          cross(false);
          cooldown = now + 350;
        }
      }
      hover();
    }
    function hover() {
      const d = desk.getBoundingClientRect();
      const el = document.elementFromPoint(d.left + pos.x, d.top + pos.y);
      for (const i of D.mac.querySelectorAll(".dock i")) i.classList.toggle("hover", i === el);
    }
    function onDown() {
      if (mode !== "live") return;
      const d = desk.getBoundingClientRect();
      const el = document.elementFromPoint(d.left + pos.x, d.top + pos.y);
      if (el && el.parentElement && el.parentElement.classList.contains("dock")) {
        el.classList.remove("bounce"); void el.offsetWidth; el.classList.add("bounce");
        if (el === target) macWin.classList.toggle("closed");
      }
    }
    let last = performance.now();
    function loop(now) {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (mode === "live") {
        if (now - lastPush > 140 && pressure > 0) pressure = Math.max(0, pressure - dt * 1.8);
        paint();
      }
      requestAnimationFrame(loop);
    }

    // ---------- scroll mode: the section pins and the story follows the scroll
    const ease = x => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);
    const lerp = (a, b, k) => ({ x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k });
    const seg = (p, a, b) => Math.min(1, Math.max(0, (p - a) / (b - a)));
    let wasMac = false;
    function story() {
      if (mode !== "scroll") return;
      const r = sec.getBoundingClientRect();
      const p = Math.min(1, Math.max(0, -r.top / (r.height - innerHeight)));
      frac = 0.5;
      const pcR = rel(D.pc);
      const start = { x: pcR.l + pcR.w * 0.32, y: pcR.t + pcR.h * 0.36 };
      cur.style.opacity = p < 0.02 ? 0 : 1;
      if (p < 0.6) {
        if (active !== "pc") setActive("pc");
        const edge = edgePoint("pc", frac, 2);
        pos = lerp(start, edge, ease(seg(p, 0.04, 0.34)));
        pressure = seg(p, 0.36, 0.6);
        if (pressure > 0) {
          const E = edgeOf("pc"), j = Math.sin(p * 400) * 1.5 * pressure;
          pos = E.axis === "x" ? { x: edge.x, y: edge.y + j } : { x: edge.x + j, y: edge.y };
        }
        wasMac = false;
      } else {
        if (active !== "mac") setActive("mac");
        pressure = 0;
        const entry = edgePoint("mac", frac, 7);
        const tr = rel(target), goal = { x: tr.l + tr.w * 0.55, y: tr.t + tr.h * 0.5 };
        pos = lerp(entry, goal, ease(seg(p, 0.64, 0.86)));
        if (!wasMac && navigator.vibrate && navigator.userActivation && navigator.userActivation.hasBeenActive) navigator.vibrate(12);
        if (!wasMac && !reduce) {
          ripple.style.left = `${entry.x}px`; ripple.style.top = `${entry.y}px`;
          ripple.classList.remove("go"); void ripple.offsetWidth; ripple.classList.add("go");
        }
        wasMac = true;
      }
      target.classList.toggle("hover", p > 0.84);
      macWin.classList.toggle("closed", p < 0.9);
      paint();
    }

    // ---------- layout + mode
    function setLayout(l) {
      desk.className = `desk layout-${l}`;
      document.querySelectorAll("#layout-seg button").forEach(b => b.classList.toggle("on", b.dataset.layout === l));
    }
    function chooseMode() {
      const live = matchMedia("(hover: hover) and (pointer: fine)").matches && innerWidth >= 860;
      const m = live ? "live" : "scroll";
      if (m === mode) { if (m === "scroll") setLayout(innerWidth < 760 || innerHeight > innerWidth ? "below" : "right"); return; }
      mode = m;
      sec.classList.toggle("scrolly", m === "scroll");
      macWin.classList.remove("closed");
      cur.style.opacity = 1;
      if (m === "scroll") {
        setLayout(innerWidth < 760 || innerHeight > innerWidth ? "below" : "right");
        story();
      } else {
        setLayout("right");
        setActive("pc");
        const R = rel(D.pc);
        pos = { x: R.l + R.w * 0.4, y: R.t + R.h * 0.45 };
        pressure = 0;
        paint();
      }
      refreshText();
    }

    document.querySelectorAll("#layout-seg button").forEach(b => b.addEventListener("click", () => {
      setLayout(b.dataset.layout);
      // Keep the cursor on the screen that has it.
      requestAnimationFrame(() => { const R = rel(D[active]); pos = { x: R.l + R.w * 0.45, y: R.t + R.h * 0.45 }; pressure = 0; paint(); });
    }));
    desk.addEventListener("pointermove", onMove);
    desk.addEventListener("pointerdown", onDown);
    addEventListener("scroll", story, { passive: true });
    let rz;
    addEventListener("resize", () => { clearTimeout(rz); rz = setTimeout(() => { chooseMode(); story(); }, 120); });

    setActive("pc");
    chooseMode();
    requestAnimationFrame(loop);
    return { refreshText };
  })();

  addEventListener("scroll", navTone, { passive: true });
  navTone();
  applyLang();
})();
