'use strict';
const id = key => document.getElementById(key);
document.addEventListener('click', async event => {
  const button = event.target.closest('[data-copy]');
  if (!button) return;
  const el = id(button.dataset.copy);
  try {
    await navigator.clipboard.writeText(el.textContent);
    button.textContent = 'Copied';
  } catch {
    const selection = window.getSelection();
    selection.selectAllChildren(el);
    const copied = document.execCommand('copy');
    if (copied) selection.removeAllRanges();
    button.textContent = copied ? 'Copied' : 'Selected';
  }
  setTimeout(() => button.textContent = 'Copy', 1700);
});

function gallery(root) {
  const slides = [...root.querySelectorAll('.slide')];
  let current = 0;
  function show(index) {
    current = (index + slides.length) % slides.length;
    slides.forEach((slide, i) => slide.hidden = i !== current);
    id('position').textContent = [current + 1, slides.length].map(n => String(n).padStart(2, '0')).join(' / ');
  }
  show(0);
  for (const button of root.querySelectorAll('.controls button')) {
    button.onclick = () => {
      button.focus({preventScroll:true});
      show(current + (button.id === 'next' ? 1 : -1));
    };
  }
  root.addEventListener('keydown', event => {
    if (event.altKey || event.metaKey || event.ctrlKey) return;
    if (event.key === 'ArrowLeft') show(current - 1);
    if (event.key === 'ArrowRight') show(current + 1);
  });
  let origin;
  root.addEventListener('touchstart', e => {
    origin = e.touches.length === 1 ? e.touches[0] : null;
  }, {passive: true});
  root.addEventListener('touchend', e => {
    if (!origin) return;
    const end = e.changedTouches[0], dx = end.clientX - origin.clientX;
    if (Math.abs(dx) > Math.max(45, 1.5 * Math.abs(end.clientY - origin.clientY))) {
      show(current + (dx < 0 ? 1 : -1));
    }
    origin = null;
  });
}

function meters(root) {
  const choices = [...root.querySelectorAll('.meters button')];
  for (const button of choices) {
    button.onclick = () => {
      for (const choice of choices) {
        choice.setAttribute('aria-pressed', choice === button);
        id(choice.getAttribute('aria-controls')).hidden = choice !== button;
      }
    };
  }
  const clip = id('clip'), play = id('play'), label = id('status');
  const ready = play.innerHTML;
  play.onclick = async () => {
    if (!clip.paused) {
      clip.pause();
      clip.currentTime = 0;
      return;
    }
    try {
      await clip.play();
    } catch {
      label.textContent = 'Audio unavailable';
    }
  };
  clip.onplaying = () => {
    play.textContent = '■  Stop';
    label.textContent = 'Dry, then matched wet';
  };
  clip.onpause = () => play.innerHTML = ready;
}

if (id('why')) {
  gallery(id('why'));
  meters(id('meters'));
}
