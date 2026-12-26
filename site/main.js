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

const clip = document.querySelector("#preview video");
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const play = () => clip.play().catch(() => { clip.controls = true; });
document.getElementById("demo").addEventListener("click", () => {
  clip.controls = true;
  clip.currentTime = 0;
  play();
});

if ("IntersectionObserver" in window && !motion.matches) {
  const preview = document.getElementById("preview");
  preview.style.setProperty("--lift", "18px");
  window.addEventListener("scroll", () => {
    preview.style.setProperty("--lift", `${Math.max(0, 18 - scrollY / 6)}px`);
  }, { passive: true });

  const reveal = new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      reveal.unobserve(target);
      if (target === clip) {
        if (!motion.matches && clip.paused && clip.currentTime === 0) play();
      } else {
        target.classList.add("is-in");
      }
    }
  }, { threshold: 0.25 });
  reveal.observe(clip);
  document.querySelectorAll(".row-copy, .row-media, .facts > div, .checks li, .dev-in, .steps li").forEach(el => {
    el.classList.add("rv");
    reveal.observe(el);
  });
  motion.addEventListener("change", () => { if (motion.matches) clip.pause(); });
}

const track = document.querySelector(".marquee-track");
track.append(...Array.from(track.children, item => item.cloneNode(true)));
