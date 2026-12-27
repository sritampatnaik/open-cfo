// Keep all URLs and labels in the download section. On phones, unknown
// platforms and without JavaScript the main button opens that section.
const ua = navigator.userAgent;
const mobile = /Android|iPhone|iPad|iPod|Mobile|CrOS/.test(ua);
const platform = /Windows/.test(ua) ? "windows" : /Macintosh/.test(ua) ? "mac" :
  /Linux/.test(ua) ? "linux" : null;
if (platform && !mobile) {
  const button = document.getElementById(platform).cloneNode(true);
  button.id = "hero-download";
  document.getElementById("hero-download").replaceWith(button);
}

const dialog = document.querySelector("dialog");
const clip = dialog.querySelector("video");
if (dialog.showModal) {
  document.getElementById("demo").addEventListener("click", event => {
    event.preventDefault();
    dialog.showModal();
    clip.currentTime = 0;
    clip.play().catch(() => { /* Native controls remain available. */ });
  });
  dialog.addEventListener("close", () => clip.pause());
  dialog.addEventListener("click", event => {
    if (event.target === dialog) dialog.close();
  });
}

const controls = document.querySelector(".switch");
const buttons = controls.querySelectorAll("button");
const screens = document.querySelectorAll(".screens img");
const caption = document.querySelector("#tour p");
const overviewCaption = caption.textContent;
const fullSize = document.querySelector("#tour .full-size");
buttons.forEach((button, selected) => {
  button.addEventListener("click", () => {
    buttons.forEach((option, index) => {
      option.setAttribute("aria-pressed", String(index === selected));
      screens[index].hidden = index !== selected;
    });
    caption.textContent = button.dataset.caption || overviewCaption;
    fullSize.href = screens[selected].src;
  });
});
controls.hidden = false;
