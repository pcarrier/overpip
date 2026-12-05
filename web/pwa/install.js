// Capture the prompt before the WebAssembly app mounts its footer.
(() => {
  let prompt;
  const clear = () => {
    prompt = undefined;
    document.documentElement.classList.remove("installable");
  };

  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    prompt = event;
    document.documentElement.classList.add("installable");
  });
  window.addEventListener("appinstalled", clear);
  document.addEventListener("click", (event) => {
    if (!event.target.closest?.("#install")) return;
    event.preventDefault();
    if (prompt) {
      const request = prompt;
      clear(); // A deferred prompt can only be used once, even after dismissal.
      request.prompt().catch(console.error);
    }
  });

  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.register("/sw.js").catch(console.error);
  }
})();
