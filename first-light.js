/* Draftr, "First light": one swarm of letters that becomes a sentence, a sunrise, a page, a conversation, a lock and a new day.
   Every letter is the same letter all the way down. Without WebGL 2 this file does nothing and the page shows its still pictures. */
(() => {
'use strict';
const root = document.documentElement, $ = q => document.querySelector(q), calm = matchMedia('(prefers-reduced-motion: reduce)');
const cv = $('#letters'), gl = cv && cv.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'high-performance' });
let off = false; /* true while the page shows its still pictures */
const giveUp = () => { off = true; root.classList.remove('boot', 'live'); root.style.cssText = ''; document.querySelectorAll('.formed,.cap,.copy,.sub,.act,.fine').forEach(e => e.style.opacity = ''); const b = $('#still'), m = $('.top'); if (b) b.hidden = true; m.dataset.tone = 'dark'; m.classList.remove('solid', 'gone'); };
if (!gl) return giveUp();

/* ---------- small helpers ---------- */
const clamp = (x, a = 0, b = 1) => Math.max(a, Math.min(b, x)), mix = (a, b, p) => a + (b - a) * p;
const ease = x => { x = clamp(x); return x * x * x * (x * (6 * x - 15) + 10); };
let seed = 7; const rnd = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
const hex = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255);
const blend = (a, b, p) => a.map((v, i) => mix(v, b[i], p));
const TEXT = 100; /* marks a letter that belongs to real words on the page */

/* What people say. The water, the pages and the lock are written with these. */
const SAID = 'remind me to call mom on sunday   the meeting moved to four   i had an idea on the train   tell her the answer is yes   thank you for waiting   we could build it in a week   what if it were simple   note to self buy the tickets   dear team good news   i changed my mind let us go   read it back to me   the light is better in the morning   ask me again tomorrow   start with the hard part   write that down   once upon a time   i will be there by noon   say it the way you mean it   it finally makes sense   add milk and coffee to the list   happy birthday my friend   here is what i think   the first draft is done   let us begin   ';
const CH = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,’?!-', CELL = 112, COLS = 9, FONT = CELL * .6;
const code = {}; [...CH].forEach((c, i) => code[c] = i);
const wide = [];

/* ---------- drawing ---------- */
const VS = `#version 300 es
in vec2 q;in vec4 A,B,Ac,Bc;in vec4 sd;in float g;
uniform vec2 view,mouse;uniform float t,p,push,offA,offB,showA,showB,parA,parB,K;
out vec2 uv;out vec4 col;
vec2 live(vec2 s,float m){
 if(m>50.)return s;
 if(m<0.){float a=sd.y*6.283+t*(.10+sd.z*.2)*(sd.w>.5?1.:-1.);return s+vec2(cos(a),sin(a*1.13+sd.x*6.))*-m;}
 return s+vec2(sin(t*.33+s.y*.03)*m*.9,sin(s.x*.011+t*1.05+s.y*.06)*m*.55);}
void main(){
 float e=clamp(p*1.6-sd.x*.6,0.,1.);e=e*e*e*(e*(6.*e-15.)+10.);
 vec2 a=live(A.xy,Ac.w)+vec2(0.,offA*(Ac.w>50.?1.:parA)),b=live(B.xy,Bc.w)+vec2(0.,offB*(Bc.w>50.?1.:parB)),d=b-a;
 float arc=sin(e*3.14159);
 vec2 s=mix(a,b,e)+vec2(-d.y,d.x)*arc*(sd.y-.5)*.5+vec2(cos(sd.w*40.+t*.4),sin(sd.z*40.+t*.5))*arc*(30.+90.*sd.z);
 vec2 away=s-mouse;float r=length(away)+.01;s+=away/r*push*46.*exp(-r*r/9000.)*(mix(Ac.w,Bc.w,e)>50.?0.:1.);
 float w=mix(Ac.w<0.?1.:0.,Bc.w<0.?1.:0.,e);
 float th=arc*(sd.z-.5)*5.+w*(sin(t*.3+sd.w*20.)*.7+(sd.y-.5)*1.4),z=mix(A.z,B.z,e)*K;
 vec2 c=q*z*${(CELL / FONT).toFixed(4)};c=vec2(c.x*cos(th)-c.y*sin(th),c.x*sin(th)+c.y*cos(th));
 float al=mix(A.w*(Ac.w>50.?showA:1.),B.w*(Bc.w>50.?showB:1.),e)*(1.-arc*.25);
 vec2 n=(s+c)/view*2.-1.;gl_Position=al<.012?vec4(3.,3.,0.,1.):vec4(n.x,-n.y,0.,1.);
 uv=(vec2(mod(g,${COLS}.),floor(g/${COLS}.))+q+.5)/vec2(${COLS}.,${Math.ceil(CH.length / COLS)}.);
 col=vec4(mix(Ac.rgb,Bc.rgb,e),al);}`;
const FS = `#version 300 es
precision mediump float;in vec2 uv;in vec4 col;uniform sampler2D atlas;out vec4 o;
void main(){float a=texture(atlas,uv,-.6).r*col.a;o=vec4(col.rgb*a,a);}`;
const SV = `#version 300 es
in vec2 q;out vec2 u;void main(){u=vec2(q.x+.5,.5-q.y);gl_Position=vec4(q*2.,0.,1.);}`;
const SF = `#version 300 es
precision highp float;in vec2 u;out vec4 o;
uniform vec3 top,mid,low,sea,deep;uniform vec4 sun;uniform float hz,span,wet,asp,t;
void main(){
 float y=clamp(u.y/span,0.,1.);
 vec3 c=mix(top,mid,smoothstep(0.,.66,y));c=mix(c,low,smoothstep(.6,1.,y)*smoothstep(.6,1.,y)*.4+smoothstep(.6,1.,y)*.6);
 vec2 d=vec2((u.x-sun.w)*asp,u.y-sun.y);float r=length(d);
 vec3 glow=vec3(1.,.80,.50);
 float halo=exp(-r*r/(sun.x*sun.x))*.62+exp(-r/(sun.x*2.2))*.42;
 float v=clamp((u.y-hz)/(1.-hz),0.,1.);
 vec3 w=mix(sea,deep,pow(v,.55));
 float path=exp(-pow(d.x/(.05+.22*v+sun.x*.34),2.))*(1.-v*.75);
 w+=glow*path*sun.z*.5*(.86+.14*sin(u.y*210.+sin(u.x*16.+t*.7)*2.+t*1.3));
 float under=smoothstep(hz-.0012,hz+.0012,u.y)*wet;
 c+=glow*halo*sun.z*(1.-under);
 c=mix(c,w,under);
 c+=(fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453)-.5)/160.;
 o=vec4(c,1.);}`;
function program(v, f) {
  const P = gl.createProgram();
  for (const [k, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const S = gl.createShader(k); gl.shaderSource(S, s); gl.compileShader(S); if (!gl.getShaderParameter(S, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(S)); gl.attachShader(P, S); }
  gl.bindAttribLocation(P, 0, 'q'); gl.linkProgram(P);
  if (!gl.getProgramParameter(P, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(P));
  const U = {}; for (let i = gl.getProgramParameter(P, gl.ACTIVE_UNIFORMS); i--;) { const n = gl.getActiveUniform(P, i).name; U[n] = gl.getUniformLocation(P, n); }
  return { P, U, at: n => gl.getAttribLocation(P, n) };
}
let L, S, quad, fixed, bufs = [], atlas;
function setup() {
  L = program(VS, FS); S = program(SV, SF);
  quad = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-.5, -.5, .5, -.5, -.5, .5, .5, .5]), gl.STATIC_DRAW);
  const c = document.createElement('canvas'), x = c.getContext('2d', { willReadFrequently: true });
  c.width = CELL * COLS; c.height = CELL * Math.ceil(CH.length / COLS);
  x.font = `500 ${FONT}px Sora,"Segoe UI",system-ui,sans-serif`; x.textAlign = 'center'; x.fillStyle = '#fff';
  const m = x.measureText('x'), up = m.fontBoundingBoxAscent, dn = m.fontBoundingBoxDescent;
  [...CH].forEach((h, i) => { wide[i] = x.measureText(h).width / FONT; x.fillText(h, (i % COLS + .5) * CELL, (Math.floor(i / COLS) + .5) * CELL + (up - dn) / 2); });
  atlas = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, atlas);
  const px = x.getImageData(0, 0, c.width, c.height).data, one = new Uint8Array(c.width * c.height); for (let i = 0; i < one.length; i++) one[i] = px[i * 4 + 3];
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, c.width, c.height, 0, gl.RED, gl.UNSIGNED_BYTE, one); gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
}

/* ---------- where every letter goes: [x, y, size, opacity, color, motion, letter] ---------- */
let W, H, PH, N, small;
const C = { sun0: hex('#fff8e2'), sun1: hex('#ff9a3a'), rose: hex('#ffb59b'), cream: hex('#fff4dd'), gold: hex('#ffcf7d'), hill: hex('#3b3f86'), hill2: hex('#5d5698'), sea: hex('#8fa6ea'), ink: hex('#1b3a7a'), ink2: hex('#2f5dab'), amber: hex('#c8791c'), ice: hex('#a9c4ff'), lock0: hex('#ffe3a6'), lock1: hex('#d58a3a') };

/* the letters of a real element on the page, exactly where the browser put them */
function words(el, color, pin) {
  const out = [], y0 = pin.getBoundingClientRect().y, z = parseFloat(getComputedStyle(el).fontSize), w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT), r = document.createRange();
  for (let n; n = w.nextNode();) {
    if (n.parentElement.closest('.lab')) continue;
    const del = n.parentElement.closest('del');
    for (let i = 0; i < n.length; i++) { const h = n.data[i]; if (!(h in code)) continue; r.setStart(n, i); r.setEnd(n, i + 1); const b = r.getBoundingClientRect(); if (b.width) { const s = [b.x + b.width / 2, b.y + b.height / 2 - y0, z, 1, del ? C.amber : color, TEXT, h]; s.del = !!del; out.push(s); } }
  }
  return out;
}
/* a row of small writing from x0 to x1 */
let said = 0;
function row(out, x0, x1, y, z, f, gap = 1.06) { for (let x = x0; x < x1;) { const h = SAID[said++ % SAID.length]; const w = (h === ' ' ? .34 : wide[code[h]]) * z * gap; if (h !== ' ') { const s = f(x + w / 2, y); if (s) out.push([x + w / 2, y, z, s[0], s[1], s[2] || 0, h]); } x += w; } }

function sunrise(day, under, clear) {
  const o = [], hz = PH * (day ? .72 : .655), cx = W / 2, R = day ? Math.min(W * .15, H * .118) : Math.max(54, Math.min(W * .3, H * .2, hz - under - 26)), cy = day ? hz - R * 1.18 : hz, u = clamp(W / 1440, .62, 1.25), z = 11.5 * u;
  /* the sun is a page of writing, cut to a circle */
  for (let y = cy - R; y < (day ? cy + R : hz - 3); y += z * 1.02) { const h = Math.sqrt(Math.max(0, R * R - (y - cy) ** 2)); row(o, cx - h, cx + h, y, z, (x, yy) => { const d = Math.hypot(x - cx, yy - cy) / R; return [1, blend(C.sun0, C.sun1, d ** 2.2), .7]; }, 1); }
  /* light leaving it */
  for (let k = 0; k < 9; k++) { const r = R * (1.16 + k * .15 + k * k * .012), n = Math.floor(r * (day ? 6.283 : 3.1416) / (z * (1.25 + k * .22))); for (let i = 0; i < n; i++) { const a = day ? 6.283 * i / n : Math.PI * (i + .5) / n, x = cx - Math.cos(a) * r, y = cy - Math.sin(a) * r; if (y < hz - 6 && (day || y > under + 4)) o.push([x, y, z * (.95 - k * .035), (.82 - k * .088) * (.75 + .25 * Math.sin(i * 2.4 + k)), blend(C.sun1, C.rose, k / 8), 2.4, null]); } }
  /* far hills, either side */
  const rise = (x, far) => { const side = x < cx ? -1 : 1, e = Math.abs(x - cx) / (W / 2); return H * (small ? .8 : 1) * Math.max(0, (far ? .2 : .19) * Math.max(0, e - (far ? .3 : .52)) ** (far ? 1 : .8) + Math.sin(x * .012 / u + side * 1.3 + far * 2.2) * .014 * clamp((e - .4) * 4) + (far ? .035 * Math.exp(-(((e - .72) / .13) ** 2)) : 0)); };
  for (let y = hz - H * .2; y < hz - 2; y += z * .94) row(o, -10, W + 10, y, z * .94, (x, yy) => { const h = hz - yy; return h < rise(x, 0) ? [.95, C.hill, .3] : h < rise(x, 1) ? [.62, C.hill2, .3] : null; }, 1);
  /* water: rows that open toward you */
  let y = hz + 7 * u, k = 0;
  while (y < H + 24) { const v = (y - hz) / (H - hz), s = z * (.66 + v * 1.75), kk = k++; row(o, -20 - (kk * 53 % 90), W + 20, y, s, x => { const d = Math.abs(x - cx) / W, path = Math.exp(-((d / (.045 + .17 * v)) ** 2)), swell = .5 + .5 * Math.sin(x * .02 / u + kk * 1.7 + Math.sin(x * .006 + kk) * 2); const a = path * (.62 + .38 * swell) + (.10 + .24 * swell) * (1 - v * .25); if (clear && Math.abs(x - cx) < clear.w && y > clear.y0 && y < clear.y1) return null; return a > .09 ? [Math.min(1, a), blend(C.sea, C.gold, clamp(path * 1.5)), 2 + v * 7] : null; }, 1.04); y += s * 1.18; }
  /* birds are v's */
  [[.775, .31, 22], [.80, .285, 18], [.822, .312, 15], [.19, .33, 14], [.208, .312, 12]].forEach(b => o.push([W * (small ? (b[0] - .5) * 1.25 + .5 : b[0]), hz * (day ? b[1] + .3 : small ? b[1] + .45 : b[1] + .28), b[2] * u, .9, C.cream, 8, 'v']));
  o.hz = hz / H; return o;
}
function sheetOf(r, shift, text) {
  const o = [], z = small ? 8.5 : 10.5, line = z * 1.72;
  const page = (dx, dy, a, whole) => {
    const x0 = r.x + dx, y0 = r.y + dy, x1 = x0 + r.width, y1 = y0 + r.height;
    
    if (whole) { let k = 0; for (let y = text; y < y1 - z * 3; y += line) { k++; if (k % 6 === 0) continue; row(o, x0 + r.pad, x1 - r.pad - (k % 6 === 5 ? r.width * .42 : (k * 37 % 30)), y, z, () => [1, C.ink2, .8]); } }
  };
  page(0, 0, .95, true); const s = small ? 9 : 20; (small ? [1, 2] : [1, 2, 3]).forEach(k => { const x = r.x + r.width + k * s, y = r.y - k * s; row(o, r.x + k * s, x, y, z, () => [.75 - k * .17, C.ink2, 1.2]); for (let v = y + z; v < y + r.height; v += z * 1.12) o.push([x, v, z, .75 - k * .17, C.ink2, 1.2, null]); });
  return o;
}
function bubble(o, r, color, side, dim, calmBox) {
  const z = small ? 9 : 11, q = Math.min(34, r.height * .46), inside = (x, y, m) => { const dx = Math.max(r.x + q - x, 0, x - (r.x + r.width - q)), dy = Math.max(r.y + q - y, 0, y - (r.y + r.height - q)); return q - Math.hypot(dx, dy) - m; };
  for (let y = r.y + z * .5; y < r.y + r.height; y += z * 1.03) row(o, r.x, r.x + r.width, y, z, (x, yy) => { const d = inside(x, yy, 0); if (d < 0) return null; const rim = Math.min(d, x - r.x, r.x + r.width - x, yy - r.y, r.y + r.height - yy); return rim < z * 2.1 ? [dim, color, 1.4] : calmBox ? null : [dim * .3, color, 1.4]; }, 1);
  const tx = side < 0 ? r.x + 34 : r.x + r.width - 34; for (let k = 0; k < 3; k++) row(o, side < 0 ? tx - 6 : tx - 24 + k * 10, side < 0 ? tx + 24 - k * 10 : tx + 6, r.y + r.height + z * (k + .4), z, () => [dim, color, 1.4], 1);
}
function lockOf(r) {
  const o = [], w = Math.min(r.width * .62, r.height * .56), h = w * .82, cx = r.x + r.width / 2, y0 = r.y + r.height * .5 - h * .16, z = clamp(w / 38, 8, 12.5), ro = w * .37, ri = w * .235, leg = h * .2, kx = cx, ky = y0 + h * .42;
  for (let y = y0 - leg - ro; y < y0 - 2; y += z * .98) row(o, cx - ro, cx + ro, y, z, (x, yy) => { const top = y0 - leg, d = yy < top ? Math.hypot(x - cx, yy - top) : Math.abs(x - cx); if (d > ro || d < ri) return null; const n = (d - ri) / (ro - ri), lit = clamp(1 - Math.abs(n - .35) * 1.7) * .8 + (x < cx ? .2 : 0); return [.96, blend(C.lock1, C.sun0, lit), .8]; }, 1);
  for (let y = y0; y < y0 + h; y += z * .98) row(o, cx - w / 2, cx + w / 2, y, z, (x, yy) => { const q = w * .09, dx = Math.max(Math.abs(x - cx) - w / 2 + q, 0), dy = Math.max(Math.abs(yy - y0 - h / 2) - h / 2 + q, 0); if (Math.hypot(dx, dy) > q) return null; const kd = Math.hypot(x - kx, yy - ky); if (kd < w * .085 || (yy > ky && yy < ky + h * .3 && Math.abs(x - kx) < w * .035 + (yy - ky) * .09)) return null; return [.97, blend(C.lock0, C.lock1, clamp((x - cx) / w * .7 + (yy - y0) / h * .75)), .8]; }, 1);
  for (let y = y0 + h + z * 1.6, k = 0; y < y0 + h * 1.55; y += z * 1.15, k++) row(o, cx - w / 2, cx + w / 2, y, z, () => [.34 * (1 - k * z * 1.15 / (h * .55)), C.lock1, 3], 1);
  return o;
}

/* ---------- give every letter its place in every scene ---------- */
let who, F = [], text = {}, geo = {};
const rel = (el, pin) => { const a = el.getBoundingClientRect(), b = pin.getBoundingClientRect(); return { x: a.x, y: a.y - b.y, width: a.width, height: a.height }; };
const pinOf = n => $(`[data-scene=${n}] .pin`);
function pack(slots, prev, hold) {
  /* letters that spell real words come first and must match; small writing matches where it can */
  const out = new Float32Array(N * 8), free = Array.from(CH, () => []), used = new Uint8Array(N), at = new Int32Array(N).fill(-1);
  for (let i = N; i--;) free[who[i]].push(i);
  const put = (i, s) => { used[i] = 1; const k = i * 8; out[k] = s[0]; out[k + 1] = s[1]; out[k + 2] = s[2]; out[k + 3] = s[3]; out.set(s[4], k + 4); out[k + 7] = s[5]; };
  const take = c => { const f = free[c]; while (f && f.length) { const i = f.pop(); if (!used[i]) return i; } return -1; };
  const real = slots.filter(s => s[5] === TEXT), rest = slots.filter(s => s[5] !== TEXT), later = [];
  real.forEach((s, n) => { let i = hold && hold[n] >= 0 && !used[hold[n]] ? hold[n] : take(code[s[6]]); if (i < 0) return; put(i, s); s.id = i; });
  const room = N - real.length, keep = Math.min(1, room / rest.length); let acc = 0;
  for (const s of rest) { acc += keep; if (acc < 1) continue; acc--; const i = s[6] ? take(code[s[6]]) : -1; if (i < 0) later.push(s); else put(i, s); }
  let j = 0; const spare = []; for (let i = 0; i < N; i++) if (!used[i]) spare.push(i);
  for (let i = spare.length; --i > 0;) { const k = Math.floor(rnd() * (i + 1)); [spare[i], spare[k]] = [spare[k], spare[i]]; }
  for (const s of later) { if (j >= spare.length) break; put(spare[j++], s); }
  for (; j < spare.length; j++) { const i = spare[j], k = i * 8; if (prev) { out.set(prev.subarray(k, k + 8), k); out[k + 3] = 0; if (out[k + 7] === TEXT) out[k + 7] = 1; } else put(i, [rnd() * W, rnd() * H, 10, 0, C.cream, 1]); }
  return out;
}
function build() {
  seed = 7; said = 0; W = innerWidth; H = cv.clientHeight; PH = pinOf('dawn').clientHeight; small = W < 861;
  N = small ? 5200 : W * H > 2.2e6 ? 12500 : 9800;
  const pins = { dawn: pinOf('dawn'), page: pinOf('page'), talk: pinOf('talk'), day: pinOf('day') };
  text = { spoken: words($('.spoken'), C.cream, pins.dawn), h1: words($('h1'), C.cream, pins.dawn), say: words($('.say'), C.ink, pins.page), got: words($('.got'), hex('#101d42'), pins.page), talk: [...words($('.q .formed'), C.cream, pins.talk), ...words($('.a .formed'), hex('#fff0cf'), pins.talk)], reveal: words($('.reveal'), hex('#ffffff'), pins.day) };
  /* enough of each letter to spell everything, then everyday English for the rest */
  const need = new Array(CH.length).fill(0); Object.values(text).forEach(t => { const c = {}; t.forEach(s => c[s[6]] = (c[s[6]] || 0) + 1); for (const h in c) need[code[h]] = Math.max(need[code[h]], c[h]); });
  who = new Uint8Array(N); let i = 0; need.forEach((n, c) => { while (n--) who[i++] = c; }); need[code.v] || (who[i++] = code.v); const plain = SAID.replace(/ /g, ''); for (let k = 0; i < N; k++) who[i++] = k % 41 ? code[plain[k % plain.length]] : code.v;
  for (let a = N; --a > 0;) { const b = Math.floor(rnd() * (a + 1)); [who[a], who[b]] = [who[b], who[a]]; }

  /* 0 the swarm */
  const wild = []; for (let n = 0; n < N; n++) { const near = rnd() ** 5, a = rnd() * 6.283, r = rnd() ** .62; wild.push([W / 2 + Math.cos(a) * r * W * .62, H * .5 + Math.sin(a) * r * H * .62, (small ? 9 : 11) + near * (small ? 26 : 44), (.14 + .56 * rnd() * (1 - near * .45)), rnd() < .3 ? C.gold : rnd() < .5 ? C.ice : C.cream, -(26 + rnd() * 130), null]); }
  { const quiet = ['.sub', '.act', '.fine'].map(q => rel($(q), pins.dawn)); wild.forEach(w => { if (quiet.some(k => w[0] > k.x - 60 && w[0] < k.x + k.width + 60 && w[1] > k.y - 60 && w[1] < k.y + k.height + 60)) w[3] *= .3; }); }
  F[0] = pack(wild);
  /* 1 the sentence: the same swarm, dimmed, with the letters it needs pulled out */
  F[1] = F[0].slice(); for (let n = 0; n < N; n++) F[1][n * 8 + 3] *= .42;
  { const f = Array.from(CH, () => []); for (let n = 0; n < N; n++) f[who[n]].push(n); text.spoken.forEach(s => { const n = f[code[s[6]]].pop(); if (n === undefined) return; F[1].set([s[0], s[1], s[2], 1, ...s[4], TEXT], n * 8); }); }
  /* 2 the thing it says */
  const act = rel($('.act'), pins.dawn), sub = rel($('.sub'), pins.dawn), fine = rel($('.fine'), pins.dawn), dawn = sunrise(false, sub.y + sub.height, { y0: act.y - 6, y1: fine.y + fine.height + 14, w: Math.max(...[...document.querySelectorAll('.act>*,.fine')].map(e => Math.max(W / 2 - e.getBoundingClientRect().x, e.getBoundingClientRect().right - W / 2))) + 26 }); geo.hz = dawn.hz; F[2] = pack([...text.h1, ...dawn], F[1]);
  /* 3 and 4 the page: what you said, then what you meant */
  const sh = $('.sheet'), r = rel(sh, pins.page), bottom = Math.max(...text.say.map(s => s[1]), ...text.got.map(s => s[1])); r.pad = parseFloat(getComputedStyle(sh).paddingLeft); const lines = sheetOf(r, 0, bottom + (small ? 30 : 58));
  F[3] = pack([...text.say, ...lines], F[2]);
  { /* the letters that stay are the same letters */
    const keep = text.say.filter(s => !s.del), hold = []; let k = 0; text.got.forEach((s, n) => { hold[n] = -1; for (let j = k; j < Math.min(k + 3, keep.length); j++) if (keep[j][6] === s[6]) { hold[n] = keep[j].id; k = j + 1; break; } });
    F[4] = F[3].slice(); const taken = new Set(hold.filter(x => x >= 0)), f = Array.from(CH, () => []); for (let n = 0; n < N; n++) if (!taken.has(n)) f[who[n]].push(n);
    text.say.forEach(s => { if (s.id === undefined || taken.has(s.id)) return; F[4].set([s[0] + (rnd() - .3) * W * .22, s[1] - H * (.22 + rnd() * .5), s[2] * .8, 0, ...C.amber, 6], s.id * 8); });
    text.got.forEach((s, n) => { const id = hold[n] >= 0 ? hold[n] : f[code[s[6]]].pop(); if (id !== undefined) F[4].set([s[0], s[1], s[2], 1, ...s[4], TEXT], id * 8); });
  }
  /* 5 the conversation */
  const tk = [], box = rel($('.talk'), pins.talk); bubble(tk, rel($('.q'), pins.talk), C.cream, -1, .92, true); bubble(tk, rel($('.a'), pins.talk), C.gold, 1, .95, true);
  (small ? [[.02, .8, .36], [.5, .84, .44]] : [[.3, -.2, .3], [.72, -.13, .26], [-.02, -.02, .22], [.02, .93, .3], [.42, 1.02, .24], [.76, .95, .28]]).forEach(([x, y, w], n) => bubble(tk, { x: box.x + x * box.width, y: box.y + y * box.height, width: w * box.width, height: w * box.width * .4 }, n % 3 ? C.rose : C.ice, n % 2 ? 1 : -1, .3, false));
  F[5] = pack([...text.talk, ...tk], F[4]);
  /* 6 the lock */
  F[6] = pack(lockOf(rel($('.lock'), pinOf('lock'))), F[5]);
  /* 7 the new day */
  const day = sunrise(true); geo.day = day.hz; F[7] = pack([...text.reveal, ...day], F[6]);

  /* 8 the headline as the page first shows it, before its letters come loose */
  F[8] = F[0].slice(); for (let n = 0; n < N; n++) F[8][n * 8 + 3] = 0;
  text.h1.forEach(s => { if (s.id !== undefined) F[8].set([s[0], s[1], s[2], 1, ...s[4], TEXT], s.id * 8); });

  const seeds = new Float32Array(N * 5); for (let n = 0; n < N; n++) { seeds[n * 5] = rnd(); seeds[n * 5 + 1] = rnd(); seeds[n * 5 + 2] = rnd(); seeds[n * 5 + 3] = rnd(); seeds[n * 5 + 4] = who[n]; }
  if (!fixed) fixed = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, fixed); gl.bufferData(gl.ARRAY_BUFFER, seeds, gl.STATIC_DRAW);
  F.forEach((f, n) => { bufs[n] = bufs[n] || gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, bufs[n]); gl.bufferData(gl.ARRAY_BUFFER, f, gl.STATIC_DRAW); });
}

/* ---------- the sky for each scene: top, middle, horizon, water, deep water, [glow size, height, strength], water on ---------- */
const NIGHT = ['#070d24', '#0c1537', '#13204f', '#0a1330', '#070d24'];
const SKY = [
  [...NIGHT, [.2, .8, 0, .5], 0], [...NIGHT, [.2, .78, .06, .5], 0],
  ['#101b52', '#473a7e', '#ffa677', '#373a78', '#0a1435', [.125, .64, .84, .5], 1],
  ['#86b5e8', '#c9e0f5', '#fff1d8', '#fff1d8', '#ffe3b8', [.5, 1.0, .1, .7], 0], ['#7fb2ea', '#cfe5f8', '#fff4df', '#fff1d8', '#ffe3b8', [.55, 1.0, .16, .7], 0],
  ['#1a2058', '#4c3572', '#a0506c', '#a0506c', '#6c3c6c', [.4, 1.08, .15, .3], 0],
  ['#060b20', '#0b1436', '#152456', '#152456', '#0b1436', [.26, .52, .13, .74], 0],
  ['#133880', '#3f74bd', '#ffd9a0', '#4b76c0', '#143678', [.12, .55, .66, .5], 1],
].map(s => [...s.slice(0, 5).map(hex), s[5], s[6]]);

/* ---------- time and scroll ---------- */
const scenes = ['dawn', 'page', 'talk', 'lock', 'day'].map(n => ({ n, el: $(`[data-scene=${n}]`), pin: pinOf(n), copy: document.querySelectorAll(`[data-scene=${n}] :is(.copy,.sub,.act,.fine)`) })), paper = $('.paper'), foot = $('footer');
const HOME = [0, 0, 0, 1, 1, 2, 3, 4, 0], PAR = [1, 1, .4, 1, 1, 1, 1, .4, 1];
let keys = [], y = 0, s = 0, t = 0, last = 0, born = window.DRAFTR_FULL || 0, intro = true, still = calm.matches, mx = -999, my = -999, pushT = 0, push = 0, running = false, level = 0, slow = 0, seen = 0, lastKey = '';
const show = {}; const shown = (k, el, v) => { v = Math.round(clamp(v) * 50) / 50; if (show[k] !== v) { show[k] = v; el.style.opacity = v; } return 1 - v; };
function measure() {
  for (const q of scenes) { q.top = q.el.offsetTop + (q.el.offsetParent === document.body ? 0 : 0); q.h = q.el.offsetHeight; q.ph = q.pin.offsetHeight; }
  const [a, b, c, d, e] = scenes, v = PH; keys = [[0, 2], [a.top + v * .22, 2], [b.top - v * .1, 3], [b.top + v * .45, 3], [b.top + v * 1.35, 4], [b.top + b.h - v * .9, 4], [c.top - v * .1, 5], [c.top + c.h - v * .9, 5], [d.top - v * .1, 6], [d.top + d.h - v, 6], [e.top - v * .5, 6], [e.top + v * .12, 7], [1e9, 7]];
  geo.paperTop = paper.offsetTop; geo.paperEnd = paper.offsetTop + paper.offsetHeight; geo.foot = foot.offsetTop;
}
const goal = () => { for (let i = 1; i < keys.length; i++) if (y <= keys[i][0]) { const [a, u] = keys[i - 1], [b, v] = keys[i]; return u === v ? u : mix(u, v, clamp((y - a) / (b - a))); } return 7; };
const offset = f => { const q = scenes[HOME[f]]; return y < q.top ? q.top - y : y > q.top + q.h - q.ph ? q.top + q.h - q.ph - y : 0; };

function draw() {
  const loose = intro ? ease((born - .25) / 1.15) : 1, start = loose < 1, i = Math.min(6, Math.floor(s)), p = s - i, from = start ? 8 : i, to = start ? 0 : i + 1, k = start ? loose : still ? (p > .5 ? 1 : 0) : p, e = start ? 0 : ease(k), sky = SKY[i].map((v, n) => n === 6 ? mix(v, SKY[i + 1][n], e) : blend(v, SKY[i + 1][n], e));
  /* the words: letters while they travel, crisp page text once they land */
  const near = f => clamp(1 - (Math.abs(s - f) - .02) / .07), T = {
    1: shown('spoken', $('.spoken'), intro ? near(1) : 0), 2: shown('h1', $('h1'), start ? 1 - loose * 40 : near(2)), 3: shown('say', $('.say'), near(3)), 4: shown('got', $('.got'), near(4)),
    5: shown('q', $('.q .formed'), near(5)), 7: shown('reveal', $('.reveal'), near(7)) }; $('.a .formed').style.opacity = $('.cap').style.opacity = show.q; const body = clamp(1 - Math.abs(s - clamp(s, 3, 4)) * 6); if (show.body !== body || show.b5 !== show.q) { show.body = body; show.b5 = show.q; root.style.setProperty('--sheet', body); root.style.setProperty('--talk', show.q); }
  T[8] = T[2];
  /* a scene's own text comes and goes with its sky */
  for (const q of scenes) { const far = Math.max(q.top - y, y - (q.top + q.h - q.ph), 0); q.copy.forEach((e, n) => shown(q.n + n, e, 1.25 - far / (q.ph * .42))); }
  const d = Math.min(level ? 1 : 2, devicePixelRatio || 1), cw = Math.round(W * d), ch = Math.round(H * d); if (cv.width !== cw || cv.height !== ch) { cv.width = cw; cv.height = ch; } gl.viewport(0, 0, cw, ch);
  /* sky */
  const sea = i >= 6 ? 7 : 2, lift = sea === 2 ? offset(2) * PAR[2] / H : offset(7) * PAR[7] / H, hz = (sea === 2 ? geo.hz : geo.day) + lift;
  gl.useProgram(S.P); gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0); gl.vertexAttribDivisor(0, 0);
  ['top', 'mid', 'low', 'sea', 'deep'].forEach((n, j) => gl.uniform3fv(S.U[n], sky[j])); gl.uniform4f(S.U.sun, sky[5][0], sky[5][1] + (sky[6] > .02 ? lift : 0), sky[5][2], small ? .5 : sky[5][3]); gl.uniform1f(S.U.hz, hz); gl.uniform1f(S.U.span, Math.max(.05, mix(1, hz, sky[6]))); gl.uniform1f(S.U.wet, sky[6]); gl.uniform1f(S.U.asp, W / H); gl.uniform1f(S.U.t, t);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  /* letters */
  gl.useProgram(L.P); const U = L.U, on = (n, size, stride, off) => { const a = L.at(n); if (a < 0) return; gl.enableVertexAttribArray(a); gl.vertexAttribPointer(a, size, gl.FLOAT, false, stride, off); gl.vertexAttribDivisor(a, 1); };
  gl.bindBuffer(gl.ARRAY_BUFFER, bufs[from]); on('A', 4, 32, 0); on('Ac', 4, 32, 16); gl.bindBuffer(gl.ARRAY_BUFFER, bufs[to]); on('B', 4, 32, 0); on('Bc', 4, 32, 16); gl.bindBuffer(gl.ARRAY_BUFFER, fixed); on('sd', 4, 20, 0); on('g', 1, 20, 16);
  gl.uniform2f(U.view, W, H); gl.uniform2f(U.mouse, mx, my); gl.uniform1f(U.push, push); gl.uniform1f(U.t, t); gl.uniform1f(U.p, k); gl.uniform1f(U.offA, offset(from)); gl.uniform1f(U.offB, offset(to)); gl.uniform1f(U.parA, PAR[from]); gl.uniform1f(U.parB, PAR[to]); gl.uniform1f(U.showA, T[from] ?? 1); gl.uniform1f(U.showB, T[to] ?? 1); gl.uniform1f(U.K, 1);
  gl.bindTexture(gl.TEXTURE_2D, atlas); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, level > 1 ? Math.floor(N * .6) : N);
}
const top = $('.top'), pause = $('#still');
const label = () => { pause.classList.toggle('on', still); pause.setAttribute('aria-label', still ? 'Play the moving letters' : 'Pause the moving letters'); };
function bar() { /* the menu takes the color of what is under it */
  let tone = 'dark', solid = false; const under = y + 40;
  if (under > geo.paperTop && under < geo.paperEnd) { const b = document.elementsFromPoint(W / 2, 40).map(e => e.closest('[data-tone]:not(.top)')).find(Boolean); tone = b ? b.dataset.tone : 'light'; solid = tone === 'light'; if (tone === 'dark') { const q = b.getBoundingClientRect(); if (!b.matches('.belief') || (40 - q.top) / q.height > .5) { solid = true; tone = 'light'; } } } else if (under < geo.paperTop) tone = s > 2.6 && s < 4.55 ? 'light' : 'dark';
  const key = tone + solid; if (key !== lastKey) { lastKey = key; top.dataset.tone = tone; top.classList.toggle('solid', solid); }
  pause.hidden = calm.matches || !visible(); top.classList.toggle('gone', y + H > geo.foot + 30);
}
const visible = () => y < geo.paperTop + 2 || (y + H > geo.paperEnd && y < geo.foot);
function frame(now) {
  running = false; const dt = Math.min(.2, (now - last) / 1000 || .016); const gap = now - last; last = now;
  if (off) return; if (!visible() || document.hidden) return bar();
  y = scrollY; if (!still) t += dt;
  const want = goal();
  if (intro && y > PH * .5) { intro = false; s = Math.max(s, 1.2); }
  if (still) s = Math.round(want);
  else if (intro) { /* the headline comes loose, swarm, sentence, sunrise */
    born += dt * (y > PH * .1 ? 5 : 1); s = born < 3 ? ease((born - 1.1) / 1.9) : born < 4.1 ? 1 : 1 + ease((born - 4.1) / 2.6); if (born > 6.8) { intro = false; s = 2; }
  } else { if (Math.abs(want - s) > 1.6) s = want - Math.sign(want - s) * .9; s += (want - s) * (1 - Math.exp(-dt * 7)); if (Math.abs(want - s) < .0008) s = want; }
  pushT *= .97; push += (pushT - push) * .12;
  draw(); bar();
  if (!still) { /* keep it smooth on slow computers: fewer pixels, then fewer letters, then a still picture */
    if (!window.DRAFTR_FULL && born > 1 && gap < 2500) { seen++; slow += gap; if (seen === 45 || slow > 1800) { if (slow / seen > 30) { level++; if (level > 2) { still = true; label(); } } seen = slow = 0; } }
    go();
  }
}
const go = () => { if (!off && !running) { running = true; requestAnimationFrame(frame); } };

/* ---------- start ---------- */
/* every scene has to fit its screen whole. A low or heavily zoomed window gets the plain page with still pictures instead */
function fits() {
  const box = e => e.getBoundingClientRect(), fine = 2;
  return innerHeight >= 540 && box($('.sub')).bottom < box($('.act')).top && scenes.every(q => { const p = box(q.pin); return [...q.pin.querySelectorAll('.copy,.sheet>p,.talk>p,.reveal,.fine')].every(e => { const b = box(e); return b.bottom <= (e.parentElement.matches('.sheet') ? box(e.parentElement).bottom : p.bottom) + fine && (b.top > p.top + 50 || e.matches('.reveal')); }); });
}
function place() { if (dead) return; root.classList.add('live'); root.classList.remove('boot'); if (!fits()) return giveUp(); off = false; lastKey = ''; for (const k in show) delete show[k]; build(); measure(); }
let dead = false, spot = null; /* where the reader is, so that turning a phone keeps the scene */
const mark = () => { const q = scenes.find(q => y >= q.top && y < q.top + q.h); spot = q && [q.el, (y - q.top) / q.h]; };
async function start() {
  try {
    let late = true; const fonts = Promise.all(['500 40px Sora', '600 18px Sora', '400 18px Figtree', '600 18px Figtree'].map(f => document.fonts.load(f))).then(() => late = false, () => 0);
    await Promise.race([fonts, new Promise(r => setTimeout(r, 1500))]);
    setup(); place(); const aim = () => { const e = location.hash.length > 1 && document.getElementById(location.hash.slice(1)); if (e) e.scrollIntoView(); }; aim();
    y = scrollY; if (still || y > PH * .3 || location.hash) { intro = false; s = goal(); if (still) s = Math.round(s); }
    if (!off) { draw(); go(); }
    if (late) fonts.then(() => { const there = Math.abs(scrollY - y) < 4 && performance.now() < 8000; setup(); place(); if (there) aim(); go(); }); /* slow connection: place everything again once the real type is in */
  } catch (e) { console.error(e); dead = true; return giveUp(); }
  let w = innerWidth, h = innerHeight; const touch = matchMedia('(pointer: coarse)').matches;
  addEventListener('scroll', () => { y = scrollY; if (off) return; if (innerWidth === w) mark(); go(); if (!visible()) bar(); }, { passive: true });
  let later; const again = () => { clearTimeout(later); later = setTimeout(() => { if (innerWidth === w && Math.abs(innerHeight - h) < (touch ? 130 : 1)) return measure(); const turned = innerWidth !== w && spot; w = innerWidth; h = innerHeight; place(); if (turned) scrollTo({ top: turned[0].offsetTop + turned[1] * turned[0].offsetHeight, behavior: 'instant' }); y = scrollY; go(); }, 160); };
  addEventListener('resize', again); new ResizeObserver(() => { measure(); go(); }).observe(paper);
  if (matchMedia('(hover: hover)').matches) addEventListener('pointermove', e => { mx = e.clientX; my = e.clientY; pushT = 1; }, { passive: true });
  document.addEventListener('visibilitychange', () => { last = performance.now(); go(); });
  pause.addEventListener('click', () => { still = !still; if (!still) { level = Math.min(level, 1); seen = slow = 0; } intro = false; label(); last = performance.now(); go(); });
  calm.addEventListener('change', () => { still = calm.matches; intro = false; go(); });
  cv.addEventListener('webglcontextlost', e => { e.preventDefault(); dead = true; giveUp(); });
}

/* ---------- the download button knows your computer (a Mac visitor still has to see which Macs it runs on) ---------- */
const ua = navigator.userAgent, phone = /Android|iPhone|iPad|Mobile/.test(ua) || (/Mac/.test(ua) && navigator.maxTouchPoints > 1), os = phone ? '' : /Windows/.test(ua) ? 'win' : /Mac/.test(ua) ? 'mac' : '';
if (os) { const file = $(`[data-os=${os}] .go`).href, name = os === 'win' ? 'Windows' : 'Mac'; const b = $('.lead .go'); if (os === 'win') b.href = file; b.textContent = `Download for ${name}`; if (os === 'win') b.addEventListener('click', () => setTimeout(() => $('#windows-download-status').scrollIntoView(), 900)); if (os === 'mac') $('.os').prepend($('[data-os=mac]')); }
start();
})();
