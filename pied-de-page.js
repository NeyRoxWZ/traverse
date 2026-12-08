const footerMark = document.querySelector(".family-footer-mark");
const pointerLight = matchMedia("(hover: hover) and (pointer: fine) and (prefers-reduced-motion: no-preference)");

footerMark?.addEventListener("pointermove", (event) => {
  if (event.pointerType === "touch" || !pointerLight.matches) return;
  const bounds = footerMark.getBoundingClientRect();
  footerMark.style.setProperty("--light-x", (event.clientX - bounds.left) + "px");
  footerMark.style.setProperty("--light-y", (event.clientY - bounds.top) + "px");
  footerMark.classList.add("has-light");
});
footerMark?.addEventListener("pointerleave", () => footerMark.classList.remove("has-light"));
pointerLight.addEventListener("change", () => footerMark?.classList.remove("has-light"));
