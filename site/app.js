/* Traverse — site: translations and the two-screen demo. */
(() => {
  "use strict";

  // ------------------------------------------------------------------ i18n
  const nodes = [...document.querySelectorAll("[data-i18n]")];
  let lang = siteLanguage.value;
  const t = k => window.siteI18n?.[lang]?.strings?.[k] ?? window.siteI18n?.en?.strings?.[k] ?? k;
  const applyLang = () => {
    document.documentElement.lang = lang;
    for (const n of nodes) n.innerHTML = t(n.dataset.i18n);
    demo.refreshText();
    if (window.__kb) window.__kb();
  };
  siteLanguage.onChange(() => { lang = siteLanguage.value; applyLang(); });

  // ------------------------------------------------------------------ shortcut translator
  (() => {
    const SC = [
      { w: ["Ctrl", "C"], m: ["Cmd", "C"] },
      { w: ["Ctrl", "V"], m: ["Cmd", "V"] },
      { w: ["Ctrl", "Z"], m: ["Cmd", "Z"] },
      { w: ["Alt", "Tab"], m: ["Cmd", "Tab"] },
      { w: ["Alt", "F4"], m: ["Cmd", "Q"] },
      { w: ["Win", "Shift", "S"], m: ["Cmd", "Shift", "4"] },
      { w: ["Ctrl", "A"], m: ["Cmd", "A"] },
      { w: ["Ctrl", "S"], m: ["Cmd", "S"] },
    ];
    const kb = document.getElementById("kb"), A = document.getElementById("kb-a"), B = document.getElementById("kb-b");
    const label = document.getElementById("kb-label"), chips = document.getElementById("kb-chips");
    const from = document.getElementById("kb-from"), to = document.getElementById("kb-to");
    let dir = "w2m", cur = 0, custom = null, auto = true;
    const shiftLabel = () => window.siteI18n?.[lang]?.shift ?? window.siteI18n?.en?.shift ?? "shift";
    const cap = k => {
      const shift = shiftLabel();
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
      const scLabels = window.siteI18n?.[lang]?.shortcuts ?? [];
      const enLabels = window.siteI18n?.en?.shortcuts ?? [];
      label.textContent = custom ? t("dyn.yours") : (scLabels[cur] ?? enLabels[cur]);
      chips.innerHTML = SC.map((x, i) => `<button type="button" class="${!custom && i === cur ? "on" : ""}" data-i="${i}">${scLabels[i] ?? enLabels[i]}</button>`).join("");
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
    const sec = document.getElementById("traverse-demo");
    const guide = [...document.querySelectorAll("[data-demo-guide] li")];
    let guideStep;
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
      const current = active === "mac" ? 2 : pressure > 0 ? 1 : 0;
      if (current !== guideStep) {
        guide.forEach((step, index) => {
          if (index === current) step.setAttribute("aria-current", "step");
          else step.removeAttribute("aria-current");
        });
        guideStep = current;
      }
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

  applyLang();
})();
