document.addEventListener("click", async (event) => {
  const button = event.target.closest("[data-copy]");
  if (!button) return;

  const text = button.getAttribute("data-copy");
  const label = button.querySelector("[data-copy-label]");
  if (!text || !label) return;

  const original = label.textContent;

  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
    } else {
      const input = document.createElement("textarea");
      input.value = text;
      input.setAttribute("readonly", "");
      input.style.position = "fixed";
      input.style.opacity = "0";
      document.body.appendChild(input);
      input.select();
      const copied = document.execCommand("copy");
      input.remove();
      if (!copied) throw new Error("Clipboard is unavailable");
    }

    label.textContent = "Copied";
    button.setAttribute("aria-label", "Command copied");
  } catch {
    label.textContent = "Copy failed";
    button.setAttribute("aria-label", "Could not copy command");
  }

  window.setTimeout(() => {
    label.textContent = original;
    button.removeAttribute("aria-label");
  }, 1800);
});
