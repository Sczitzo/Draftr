/* Draftr, reading pages: loose letters settle once into one picture, then hold still.
   Without this script, or with reduced motion, the picture is simply there. */
(() => {
'use strict';
const box = document.querySelector('.shape'), sky = document.querySelector('.sky');
if (!box || !sky) return;
const SAID = 'remind me to call mom on sunday   the meeting moved to four   i had an idea on the train   tell her the answer is yes   thank you for waiting   we could build it in a week   what if it were simple   note to self buy the tickets   dear team good news   i changed my mind let us go   read it back to me   the light is better in the morning   ask me again tomorrow   start with the hard part   write that down   once upon a time   i will be there by noon   say it the way you mean it   it finally makes sense   ';
const INK = '#101d42', BLUE = '#2a58a6', AMBER = '#b4640f', GOLD = '#ffcf7d', CREAM = '#fff4dd', FAMILY = 'Sora,"Segoe UI",system-ui,sans-serif';
const calm = matchMedia('(prefers-reduced-motion: reduce)');

/* Each picture is painted once on a 400 by 400 (or 480 by 340) hidden canvas; letters are then set in rows wherever there is paint. */
const poly = (c, p) => { c.beginPath(); p.forEach(([x, y], i) => i ? c.lineTo(x, y) : c.moveTo(x, y)); c.closePath(); c.fill(); };
const bubble = (c, x, y, w, h, side) => { c.beginPath(); c.roundRect(x, y, w, h, Math.min(34, h / 2)); c.fill(); const t = side < 0 ? x + 34 : x + w - 34; poly(c, [[t - 14, y + h - 4], [t + 16, y + h - 4], [side < 0 ? t - 20 : t + 22, y + h + 26]]); };
/* the raven from Cam's own avatar */
const raven = c => {
  c.save(); c.translate(200, 200); c.scale(1.2, 1.2); c.translate(-196, -210); c.fillStyle = INK; poly(c, [[67, 217], [97, 185], [145, 168], [158, 145], [246, 116], [313, 184], [287, 184], [312, 224], [290, 222], [315, 238], [208, 301], [135, 301], [178, 231], [115, 216], [152, 206]]);
  c.globalCompositeOperation = 'destination-out'; c.lineWidth = 9; c.lineJoin = 'round'; c.beginPath(); c.moveTo(152, 204); c.lineTo(212, 204); c.lineTo(234, 180); c.lineTo(255, 179); c.moveTo(212, 204); c.lineTo(234, 227); c.lineTo(257, 227); c.stroke(); for (const [x, y] of [[152, 204], [255, 179], [257, 227]]) { c.beginPath(); c.arc(x, y, 12, 0, 7); c.fill(); }
  c.globalCompositeOperation = 'source-over'; c.fillStyle = '#ffc04a'; poly(c, [[164, 168], [221, 146], [194, 176]]); c.restore();
};
const SHAPES = {
  question: { w: 400, h: 400, draw(c) { const g = c.createLinearGradient(0, 30, 0, 390); g.addColorStop(0, CREAM); g.addColorStop(.6, GOLD); g.addColorStop(1, '#ffa06a'); c.fillStyle = g; c.font = `700 470px ${FAMILY}`; c.textAlign = 'center'; c.fillText('?', 200, 372); } },
  watch: { w: 400, h: 400, draw(c) {
    c.fillStyle = c.strokeStyle = '#ffffff'; c.lineWidth = 34; c.beginPath(); c.arc(200, 228, 142, 0, 7); c.stroke();
    c.fillRect(181, 34, 38, 42); c.fillRect(156, 14, 88, 26); c.save(); c.translate(200, 228); c.rotate(.72); c.fillRect(-15, -190, 30, 34); c.restore();
    c.strokeStyle = GOLD; c.lineWidth = 22; c.beginPath(); c.moveTo(200, 228); c.lineTo(262, 150); c.stroke(); c.fillStyle = GOLD; c.beginPath(); c.arc(200, 228, 25, 0, 7); c.fill();
    c.fillStyle = 'rgba(255,255,255,.62)'; for (let i = 0; i < 12; i += 3) { c.save(); c.translate(200, 228); c.rotate(i * Math.PI / 6); c.fillRect(-9, -112, 18, 26); c.restore(); } } },
  raven: { w: 400, h: 400, draw(c) { c.fillStyle = '#d9702a'; c.beginPath(); c.arc(200, 200, 182, 0, 7); c.fill(); raven(c); },
    under(c) { const g = c.createRadialGradient(200, 200, 10, 200, 200, 190); g.addColorStop(0, '#fff0c2'); g.addColorStop(.62, '#ffcf80'); g.addColorStop(1, '#ffa45c'); c.fillStyle = g; c.beginPath(); c.arc(200, 200, 190, 0, 7); c.fill();
      const b = document.createElement('canvas'); b.width = b.height = 800; const d = b.getContext('2d'); d.scale(2, 2); raven(d); c.globalAlpha = .74; c.drawImage(b, 0, 0, 400, 400); c.globalAlpha = 1; },
    birds: [[-.02, .1, 20], [.05, .03, 16], [.93, .07, 15]] },
  wave: { w: 480, h: 340, draw(c, row) {
    [34, 74, 128, 210, 160, 268, 120, 232, 96, 60].forEach((h, i) => { c.fillStyle = i % 3 === 1 ? AMBER : BLUE; c.beginPath(); c.roundRect(4 + i * 25, 170 - h / 2, 17, h, 8); c.fill(); });
    c.fillStyle = INK; const mid = Math.round(170 / row), step = Math.max(2, Math.round(34 / row)); [206, 172, 206, 142, 196, 206, 118].forEach((w, i) => c.fillRect(272, (mid + (i - 3) * step) * row, w, row * .9)); } },
  talk: { w: 480, h: 340, draw(c) { c.fillStyle = BLUE; bubble(c, 6, 14, 300, 92, -1); c.fillStyle = AMBER; bubble(c, 150, 132, 322, 92, 1); c.fillStyle = BLUE; bubble(c, 34, 252, 226, 62, -1); } },
};
const shape = SHAPES[box.dataset.shape]; if (!shape) return;
let seed = 11; const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647;
const ease = x => { x = Math.max(0, Math.min(1, x)); return x * x * x * (x * (6 * x - 15) + 10); };
const cv = document.createElement('canvas'), ctx = cv.getContext('2d'); if (!ctx || !ctx.roundRect) { box.innerHTML = box.textContent; return; } /* an older browser gets the still picture */
cv.className = 'letters'; cv.setAttribute('aria-hidden', 'true');
let set = [], W, H, size, solid, spot;

function place() {
  seed = 11; const s = sky.getBoundingClientRect(), b = box.getBoundingClientRect(), k = Math.min(b.width / shape.w, b.height / shape.h), ox = b.x - s.x + (b.width - shape.w * k) / 2, oy = b.y - s.y + (b.height - shape.h * k) / 2;
  W = s.width; H = s.height; const d = Math.min(2, devicePixelRatio || 1); cv.width = Math.round(W * d); cv.height = Math.round(H * d); ctx.setTransform(d, 0, 0, d, 0, 0);
  const m = document.createElement('canvas'); m.width = shape.w; m.height = shape.h; const c = m.getContext('2d', { willReadFrequently: true });
  size = Math.max(7.5, Math.min(11, shape.w * k / 38)); shape.draw(c, size * .98 / k);
  solid = document.createElement('canvas'); solid.width = shape.w * 2; solid.height = shape.h * 2; const u = solid.getContext('2d'); if (shape.under) { u.scale(2, 2); shape.under(u); } else { u.globalAlpha = .16; u.drawImage(m, 0, 0, shape.w * 2, shape.h * 2); } spot = [ox, oy, shape.w * k, shape.h * k];
  const px = c.getImageData(0, 0, shape.w, shape.h).data, at = (x, y) => { const i = (Math.round((y - oy) / k) * shape.w + Math.round((x - ox) / k)) * 4; return x < ox || y < oy || x >= ox + shape.w * k || y >= oy + shape.h * k ? 0 : px[i + 3] > 90 ? i : 0; };
  ctx.font = `600 ${size}px ${FAMILY}`; const wide = {}; let n = 0; set = [];
  for (let y = oy + size * .5; y < oy + shape.h * k; y += size * .98) for (let x = ox; x < ox + shape.w * k;) {
    const h = SAID[n++ % SAID.length], w = h === ' ' ? size * .3 : (wide[h] = wide[h] || ctx.measureText(h).width) * 1.04, i = h === ' ' ? 0 : at(x + w / 2, y);
    if (i) set.push({ h, x: x + w / 2, y, z: 1, a: px[i + 3] / 255, c: `rgb(${px[i] >> 3 << 3},${px[i + 1] >> 3 << 3},${px[i + 2] >> 3 << 3})` }); x += w;
  }
  (shape.birds || []).forEach(([x, y, z]) => set.push({ h: 'v', x: ox + x * shape.w * k, y: oy + y * shape.h * k, z: z * k / size, a: .9, c: CREAM }));
  for (const l of set) { const a = rnd() * 6.283, r = .35 + rnd() * .65; l.fx = l.x + Math.cos(a) * r * W * .32; l.fy = l.y + Math.sin(a) * r * H * .5; l.t = (rnd() - .5) * 5; l.d = rnd() * .45; l.big = 1 + rnd() ** 4 * 2.6; }
  set.sort((p, q) => p.c < q.c ? -1 : 1);
}
function draw(p) { /* p runs from 0, loose, to 1, settled */
  const d = cv.width / W; ctx.setTransform(d, 0, 0, d, 0, 0); ctx.clearRect(0, 0, W, H); ctx.globalAlpha = ease((p - .35) / .65); ctx.drawImage(solid, ...spot); ctx.textAlign = 'center'; ctx.textBaseline = 'middle'; ctx.font = `600 ${size}px ${FAMILY}`; let last = '';
  for (const l of set) {
    const e = ease((p - l.d) / .55); if (l.c !== last) ctx.fillStyle = last = l.c; ctx.globalAlpha = l.a * (.12 + .88 * e);
    if (e === 1 && l.z === 1) { ctx.setTransform(d, 0, 0, d, 0, 0); ctx.fillText(l.h, l.x, l.y); continue; }
    const z = l.z * (l.big + (1 - l.big) * e) * d, r = l.t * (1 - e), cos = Math.cos(r) * z, sin = Math.sin(r) * z; ctx.setTransform(cos, sin, -sin, cos, (l.fx + (l.x - l.fx) * e) * d, (l.fy + (l.y - l.fy) * e) * d); ctx.fillText(l.h, 0, 0);
  }
  ctx.globalAlpha = 1;
}
const font = document.fonts ? document.fonts.load(`700 40px Sora`).catch(() => 0) : 0;
Promise.race([font, new Promise(r => setTimeout(r, 1200))]).then(() => {
  sky.prepend(cv); place(); let from = 0, done = calm.matches || scrollY > H * .6;
  const step = now => { from = from || now; const p = (now - from) / 1900; draw(p); if (p < 1) requestAnimationFrame(step); else done = true; };
  if (done) draw(1); else requestAnimationFrame(step);
  new ResizeObserver(() => { const s = sky.getBoundingClientRect(); if (Math.abs(s.width - W) < 1 && Math.abs(s.height - H) < 1) return; place(); if (done) draw(1); }).observe(sky);
});
})();
