//! The ruled lines behind the first launch.
//!
//! Every line of a drafting sheet carries a voice. Where a word sits, the line swells into its
//! letters. Untidy speech tangles the lines, and tidying it pulls them straight.
//!
//! A small picture (the "mask") says where words are, and a shader draws the lines from it. Without
//! a usable graphics card, or with animations switched off, the same mask becomes a still picture.

use ab_glyph::{Font, FontRef, ScaleFont};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};
use eframe::{egui_glow, glow};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const FONT: &[u8] = include_bytes!("../../assets/fonts/Sora-SemiBold.ttf");
/// The mask is never wider than this, so filling it stays cheap on a large screen.
const MASK_MAX_W: f32 = 1200.0;
const LINE_H: f32 = 1.16;
/// A picture slower than this, this many times in a row, moves to the still picture.
const SLOW_FRAME: f32 = 0.055;
const SLOW_FRAMES: u32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// Struck out when the sentence is tidied.
    Slip,
    Keep,
    /// Kept, and underlined at the end.
    Settled,
}

/// What the lines say. Fractions run from 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Scene {
    /// A few words beside the text, one per row.
    Say { rows: Vec<String>, calm: f32 },
    /// The sample sentence: `arrived` straightens it, `tidied` strikes the slips and sets it clean.
    Sentence { messy: Vec<(String, Part)>, clean: Vec<(String, Part)>, arrived: f32, tidied: f32 },
    /// The person's own words, above the note.
    Spoken { words: Vec<(String, Part)>, clean: String, tidied: f32 },
}

/// Everything else the lines need for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mood {
    /// 0 is the dark sheet, 1 is paper.
    pub paper: f32,
    /// How loud the voice is.
    pub voice: f32,
    /// Something went wrong: the lines go flat and gray.
    pub quiet: bool,
    /// The lines fade out left of `left` and below `bottom`, both as a share of the window.
    pub left: f32,
    pub bottom: f32,
    /// How much of its usual height the writing has. In a small window it makes room for the text.
    pub squeeze: f32,
}

pub(crate) fn narrow(size: egui::Vec2) -> bool {
    size.x <= 800.0
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn font() -> &'static FontRef<'static> {
    static FONT_REF: OnceLock<FontRef<'static>> = OnceLock::new();
    FONT_REF.get_or_init(|| FontRef::try_from_slice(FONT).expect("Sora ships with Draftr"))
}

/// Draftr's heading font covers Latin letters only.
pub(crate) fn can_draw(text: &str) -> bool {
    picture(text).is_some() || text.chars().all(|c| c.is_whitespace() || font().glyph_id(c).0 != 0)
}

/// Writing that Draftr's font can't draw, or that egui can't join up, ships as small pictures.
/// Each is 1.45 em tall with its baseline 1 em down. Drawn from Noto Sans (SIL Open Font License).
const PICTURES: [(&str, &[u8]); 12] = [
    ("こんにちは", include_bytes!("../../assets/first-launch/ja-hello.png")),
    ("火曜日の四時に会いましょう。", include_bytes!("../../assets/first-launch/ja-sentence.png")),
    ("你好", include_bytes!("../../assets/first-launch/zh-hello.png")),
    ("我们周二四点见。", include_bytes!("../../assets/first-launch/zh-sentence.png")),
    ("안녕하세요", include_bytes!("../../assets/first-launch/ko-hello.png")),
    ("화요일 네 시에 만나요.", include_bytes!("../../assets/first-launch/ko-sentence.png")),
    ("مرحبا", include_bytes!("../../assets/first-launch/ar-hello.png")),
    ("نلتقي يوم الثلاثاء الساعة الرابعة.", include_bytes!("../../assets/first-launch/ar-sentence.png")),
    ("Привет", include_bytes!("../../assets/first-launch/ru-hello.png")),
    ("Встретимся во вторник в четыре.", include_bytes!("../../assets/first-launch/ru-sentence.png")),
    ("नमस्ते", include_bytes!("../../assets/first-launch/hi-hello.png")),
    ("मंगलवार को चार बजे मिलते हैं।", include_bytes!("../../assets/first-launch/hi-sentence.png")),
];
const PICTURE_EM: f32 = 96.0;

/// The picture for `text`, if it needs one.
pub(crate) fn picture(text: &str) -> Option<&'static image::GrayImage> {
    static DECODED: OnceLock<HashMap<&'static str, image::GrayImage>> = OnceLock::new();
    DECODED
        .get_or_init(|| {
            let decode = |(text, png): &(&'static str, &[u8])| Some((*text, image::load_from_memory(png).ok()?.to_luma8()));
            PICTURES.iter().filter_map(decode).collect()
        })
        .get(text.trim())
}

/// Letters as ink, 0 to 255, on a baseline.
struct Stamp {
    w: usize,
    h: usize,
    left: i32,
    top: i32,
    ink: Vec<u8>,
}

/// `ab_glyph` sizes a font by its full height. This is the scale for `em` pixels per em.
fn scale(em: f32) -> ab_glyph::PxScale {
    let f = font();
    ab_glyph::PxScale::from(em * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0))
}

fn advance(text: &str, em: f32) -> f32 {
    if let Some(picture) = picture(text) {
        return picture.width() as f32 * em / PICTURE_EM;
    }
    let f = font().as_scaled(scale(em));
    let mut last = None;
    text.chars()
        .map(|c| {
            let id = f.glyph_id(c);
            let kern = last.map_or(0.0, |l| f.kern(l, id));
            last = Some(id);
            kern + f.h_advance(id)
        })
        .sum()
}

fn stamp(text: &str, em: f32) -> Stamp {
    if let Some(picture) = picture(text) {
        let k = em / PICTURE_EM;
        let (w, h) = ((picture.width() as f32 * k) as u32, (picture.height() as f32 * k) as u32);
        let small = image::imageops::thumbnail(picture, w.max(1), h.max(1));
        let (w, h) = (small.width() as usize, small.height() as usize);
        return Stamp { w, h, left: 0, top: -(em as i32), ink: small.into_raw() };
    }
    let f = font().as_scaled(scale(em));
    let (mut x, mut last, mut glyphs) = (0.0, None, Vec::new());
    for c in text.chars() {
        let id = f.glyph_id(c);
        x += last.map_or(0.0, |l| f.kern(l, id));
        if let Some(o) = f.outline_glyph(id.with_scale_and_position(scale(em), ab_glyph::point(x, 0.0))) {
            glyphs.push(o);
        }
        x += f.h_advance(id);
        last = Some(id);
    }
    let edge = |pick: fn(&ab_glyph::Rect) -> f32, best: fn(f32, f32) -> f32| {
        glyphs.iter().map(|g| pick(&g.px_bounds())).reduce(best).unwrap_or(0.0)
    };
    let (left, top) = (edge(|b| b.min.x, f32::min) as i32, edge(|b| b.min.y, f32::min) as i32);
    let w = (edge(|b| b.max.x, f32::max) as i32 - left).max(0) as usize;
    let h = (edge(|b| b.max.y, f32::max) as i32 - top).max(0) as usize;
    let mut ink = vec![0_u8; w * h];
    for g in &glyphs {
        let b = g.px_bounds();
        let (gx, gy) = ((b.min.x as i32 - left) as usize, (b.min.y as i32 - top) as usize);
        g.draw(|x, y, c| {
            if let Some(px) = ink.get_mut((gy + y as usize) * w + gx + x as usize) {
                *px = px.saturating_add((c * 255.0) as u8);
            }
        });
    }
    Stamp { w, h, left, top, ink }
}

/// Splits words over the number of rows that lets them be largest. Returns the rows and the size.
fn wrap(words: &[(String, Part)], max_w: f32, max_h: f32) -> (Vec<Vec<usize>>, f32) {
    let widths: Vec<f32> = words.iter().map(|(t, _)| advance(&format!("{t} "), 1.0)).collect();
    let mut best = (vec![(0..words.len()).collect::<Vec<_>>()], 0.0_f32);
    for rows in 1..=words.len().min(5) {
        // The narrowest limit that still fits in this many rows.
        let (mut low, mut high) = (widths.iter().copied().fold(0.0, f32::max), widths.iter().sum::<f32>());
        let split = |limit: f32| {
            let (mut out, mut used) = (vec![Vec::new()], 0.0);
            for (i, w) in widths.iter().enumerate() {
                if used + w > limit + 1e-3 && !out[out.len() - 1].is_empty() {
                    out.push(Vec::new());
                    used = 0.0;
                }
                let end = out.len() - 1;
                out[end].push(i);
                used += w;
            }
            out
        };
        for _ in 0..18 {
            let middle = (low + high) * 0.5;
            if split(middle).len() <= rows {
                high = middle;
            } else {
                low = middle;
            }
        }
        let layout = split(high);
        let widest = layout
            .iter()
            .map(|r| r.iter().map(|&i| widths[i]).sum::<f32>())
            .fold(0.1, f32::max);
        let em = (max_w / widest).min(max_h / (layout.len() as f32 * LINE_H));
        if em > best.1 {
            best = (layout, em);
        }
    }
    best
}

/// Red is letters, green is how tidy the lines are, blue marks the accent color.
pub(crate) struct Mask {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
    stamps: HashMap<(String, u32), Arc<Stamp>>,
}

impl Mask {
    fn new() -> Self {
        Mask { w: 0, h: 0, px: Vec::new(), stamps: HashMap::new() }
    }

    fn fill(&mut self, tidy: f32) {
        self.px.fill([0, tidy as u8, 0, 255]);
    }

    /// Green over a band of rows: tidy up to `f` of the way from `x0` to `x1`.
    fn tidy_band(&mut self, y0: f32, y1: f32, x0: f32, x1: f32, f: f32) {
        let (from, to) = (if f > 0.02 { 250.0 } else { 90.0 }, if f >= 1.0 { 250.0 } else { 20.0 });
        let row: Vec<u8> = (0..self.w)
            .map(|x| {
                let t = (x as f32 - x0) / (x1 - x0).max(1.0);
                let k = ((t - (f * 1.16 - 0.16)) / 0.16).clamp(0.0, 1.0);
                (from + (to - from) * k) as u8
            })
            .collect();
        let (a, b) = (y0.max(0.0) as usize, (y1.ceil().max(0.0) as usize).min(self.h));
        for y in a..b {
            for (px, g) in self.px[y * self.w..(y + 1) * self.w].iter_mut().zip(&row) {
                px[1] = *g;
            }
        }
    }

    fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        let (x0, x1) = (x.max(0.0) as usize, ((x + w).max(0.0) as usize).min(self.w));
        let (y0, y1) = (y.max(0.0) as usize, ((y + h).ceil().max(0.0) as usize).min(self.h));
        let v = (255.0 * alpha) as u8;
        for row in y0..y1 {
            for px in &mut self.px[row * self.w..(row + 1) * self.w][x0.min(x1)..x1] {
                px[0] = px[0].max(v);
                px[2] = px[2].max(v);
            }
        }
    }

    /// One word on its baseline. `strike` is how far the line through it has come.
    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, text: &str, x: f32, y: f32, em: f32, ink: f32, accent: bool, strike: f32, alpha: f32) {
        if em < 3.0 || alpha <= 0.01 {
            return;
        }
        // Half pixels are close enough to share a stamp while something slides.
        let key = (text.to_owned(), (em * 2.0) as u32);
        if self.stamps.len() > 80 {
            self.stamps.clear();
        }
        let s = self.stamps.entry(key).or_insert_with(|| Arc::new(stamp(text, em))).clone();
        let (ox, oy) = (x.round() as i32 + s.left, y.round() as i32 + s.top);
        for row in 0..s.h {
            let ty = oy + row as i32;
            if ty < 0 || ty as usize >= self.h {
                continue;
            }
            for col in 0..s.w {
                let (tx, v) = (ox + col as i32, s.ink[row * s.w + col]);
                if v == 0 || tx < 0 || tx as usize >= self.w {
                    continue;
                }
                let px = &mut self.px[ty as usize * self.w + tx as usize];
                let v = (f32::from(v) * ink * alpha) as u8;
                px[0] = px[0].saturating_add(v);
                if accent {
                    px[2] = px[2].saturating_add(v);
                }
            }
        }
        if strike > 0.0 {
            let w = advance(text, em);
            self.bar(x - em * 0.05, y - em * 0.34, (w + em * 0.1) * strike.min(1.0), em * 0.09, alpha);
        }
    }

    /// Draws `scene` for a window of `size` points.
    fn paint(&mut self, size: egui::Vec2, scene: &Scene, squeeze: f32) {
        let k = (MASK_MAX_W / size.x).min(1.0);
        let (w, h) = ((size.x * k) as usize, (size.y * k) as usize);
        if (w, h) != (self.w, self.h) {
            (self.w, self.h) = (w, h);
            self.px = vec![[0, 0, 0, 255]; w * h];
            self.stamps.clear();
        }
        let small = narrow(size);
        let (w, h) = (w as f32, h as f32 * squeeze);
        if squeeze < 0.5 {
            // Too little room to read anything, so only the lines stay.
            self.fill(120.0);
            return;
        }
        match scene {
            Scene::Say { rows, calm } => {
                self.fill(*calm);
                let (x0, room, middle, tall) = if small {
                    (18.0 * k, w - 36.0 * k, h * 0.15, h * 0.17)
                } else {
                    (w * 0.57, w * 0.39, h * 0.47, h * 0.52)
                };
                let tall = if rows.len() == 1 { tall * 0.75 } else { tall };
                let widest = rows.iter().map(|r| advance(r, 1.0)).fold(0.1, f32::max);
                let em = (tall / rows.len() as f32 / 1.12).min(room / widest);
                for (i, row) in rows.iter().enumerate() {
                    let x = x0 + (room - advance(row, em)) * 0.5;
                    let y = middle + (i as f32 - rows.len() as f32 * 0.5) * em * 1.1 + em * 0.86;
                    self.word(row, x, y, em, 1.0, false, 0.0, 1.0);
                }
            }
            Scene::Sentence { messy, clean, arrived, tidied } => {
                let (p, c) = (*arrived, *tidied);
                let margin = if small { 18.0 * k } else { (w * 0.04).max(56.0 * k) };
                let room = w - margin * 2.0;
                let (top, area) = if small { (h * 0.10, h * 0.34) } else { (h * 0.105, h * 0.45) };
                let (rows, em) = wrap(messy, room, area);
                let row_h = em * LINE_H;
                let y0 = top + (area - rows.len() as f32 * row_h) * 0.5;
                let done = |i: usize| (p * rows.len() as f32 - i as f32).clamp(0.0, 1.0);
                if c > 0.0 {
                    self.fill(250.0);
                } else {
                    self.fill(if p >= 1.0 { 250.0 } else { 30.0 });
                    for i in 0..rows.len() {
                        let from = if i == 0 { 0.0 } else { y0 + i as f32 * row_h };
                        self.tidy_band(from, y0 + (i + 1) as f32 * row_h, margin - 30.0 * k, w - margin, done(i));
                    }
                }
                let (gone, here) = (ease(c * 2.2), ease((c - 0.4) * 2.0));
                if gone < 1.0 {
                    for (i, row) in rows.iter().enumerate() {
                        let (mut x, front) = (margin, done(i) * room);
                        for &j in row {
                            let (text, part) = &messy[j];
                            let width = advance(&format!("{text} "), em);
                            let passed = ((front - (x - margin)) / width * 1.05).clamp(0.0, 1.0);
                            let slip = *part == Part::Slip;
                            let lift = if slip { gone * em * 0.25 } else { 0.0 };
                            let alpha = 1.0 - if slip { ease(c * 2.6 - 0.5) } else { gone };
                            self.word(
                                text,
                                x,
                                y0 + i as f32 * row_h + em * 0.93 - lift,
                                em,
                                if slip && passed > 0.5 { 0.59 } else { 1.0 },
                                *part == Part::Settled && passed > 0.9,
                                if slip { passed } else { 0.0 },
                                alpha,
                            );
                            x += width;
                        }
                    }
                }
                if here > 0.0 {
                    let (rows, em) = wrap(clean, room, h * if small { 0.26 } else { 0.3 });
                    let row_h = em * LINE_H;
                    let y0 = h * if small { 0.24 } else { 0.31 } - rows.len() as f32 * row_h * 0.5;
                    for (i, row) in rows.iter().enumerate() {
                        let mut x = margin;
                        let y = y0 + i as f32 * row_h + em * 0.93;
                        for &j in row {
                            let (text, part) = &clean[j];
                            self.word(text, x, y, em, 1.0, false, 0.0, here);
                            if *part == Part::Settled {
                                let run = ease((c - 0.72) * 3.6);
                                self.bar(x, y + em * 0.16, advance(text, em) * run, em * 0.075, 1.0);
                            }
                            x += advance(&format!("{text} "), em);
                        }
                    }
                }
            }
            Scene::Spoken { words, clean, tidied } => {
                self.fill(if words.is_empty() && clean.is_empty() { 70.0 } else { 250.0 });
                let margin = if small { 18.0 * k } else { w * 0.09 };
                let (room, middle) = (w - margin * 2.0, h * if small { 0.19 } else { 0.21 });
                let (strike, gone, here) =
                    (ease(tidied * 3.0), ease((tidied - 0.3) * 3.0), ease((tidied - 0.42) * 3.0));
                let mut set = |words: &[(String, Part)], strike: f32, alpha: f32| {
                    if words.is_empty() || alpha <= 0.0 {
                        return;
                    }
                    let (rows, em) = wrap(words, room, h * 0.24);
                    let em = em.min(h * 0.13);
                    for (i, row) in rows.iter().enumerate() {
                        let width: f32 = row.iter().map(|&j| advance(&format!("{} ", words[j].0), em)).sum();
                        let mut x = (w - width) * 0.5;
                        let y = middle + (i as f32 - rows.len() as f32 * 0.5) * em * LINE_H + em * 0.93;
                        for &j in row {
                            let (text, part) = &words[j];
                            let slip = *part == Part::Slip;
                            let ink = if slip && strike > 0.4 { 0.59 } else { 1.0 };
                            self.word(text, x, y, em, ink, false, if slip { strike } else { 0.0 }, alpha);
                            x += advance(&format!("{text} "), em);
                        }
                    }
                };
                set(words, strike, 1.0 - gone);
                let clean: Vec<(String, Part)> =
                    clean.split_whitespace().map(|t| (t.to_owned(), Part::Keep)).collect();
                set(&clean, 0.0, here);
            }
        }
    }
}

const VERTEX: &str = "IN vec2 a;void main(){gl_Position=vec4(a,0.0,1.0);}";

/// `K` holds where the lines fade out, `V` the voice, `W` the paper and `D` the trouble.
const FRAGMENT: &str = r"
uniform vec2 R;uniform vec2 O;uniform float Z,T,SP,V,W,F,D;uniform vec4 K;uniform sampler2D X;
float h(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.0-2.0*f);return mix(mix(h(i),h(i+vec2(1.0,0.0)),f.x),mix(h(i+vec2(0.0,1.0)),h(i+1.0),f.x),f.y)*2.0-1.0;}
void main(){
 vec2 g=gl_FragCoord.xy-O,p=vec2(g.x,R.y-g.y)/Z,S=R/Z;
 float best=0.0,txt=0.0,acc=0.0,depth=0.0,i0=floor(p.y/SP);
 float cx=smoothstep(K.x-K.z,K.x+K.z,p.x)*(1.0-smoothstep(K.y,K.y+K.w,p.y));
 if(cx>0.002)for(int k=-9;k<=9;k++){
  float i=i0+float(k),y0=(i+0.5)*SP;
  float o=TEX(X,vec2(p.x,y0)/S).g,m=clamp((1.0-o)*(1.0-F)+V,0.0,1.4);
  float a=n(vec2(p.x*0.0055+T*0.42,i*0.17)),b=n(vec2(p.x*0.017-T*0.75,i*0.31+9.0)),c=n(vec2(p.x*0.05+T*1.9,i*0.8+30.0));
  float y=y0+SP*m*(a*5.2+b*2.6+c*(0.5+V*1.6));
  vec3 t=TEX(X,vec2(p.x+m*b*9.0,y0)/S).rgb;
  float d=abs(p.y-y),w=mix(0.5,SP*(0.36+0.24*o),smoothstep(0.25,0.75,t.r)),aa=0.75/Z+0.18;
  float cv=1.0-smoothstep(w-aa,w+aa,d);
  float s=cv*mix(0.34+0.26*abs(a)+0.2*m,1.0,smoothstep(0.2,0.7,t.r));
  if(s>best){best=s;txt=smoothstep(0.2,0.7,t.r);acc=t.b;depth=0.5+0.5*a;}
 }
 vec3 navy=vec3(0.051,0.09,0.153),pap=vec3(0.957,0.945,0.894);
 navy+=vec3(0.012,0.022,0.04)*(1.0-length((p/S-0.5)*vec2(1.1,1.3)));
 vec3 ln=mix(vec3(0.19,0.36,0.6),vec3(0.42,0.64,0.92),depth),ink=mix(vec3(0.96,0.94,0.886),vec3(0.933,0.69,0.267),step(0.5,acc));
 ln=mix(ln,vec3(0.3,0.36,0.45),D);ink=mix(ink,vec3(0.55,0.6,0.68),D);
 vec3 dk=mix(navy,mix(ln,ink,txt),best*cx*(1.0-D*0.35));
 vec3 lp=mix(vec3(0.66,0.72,0.78),vec3(0.35,0.53,0.74),depth),ip=mix(vec3(0.07,0.137,0.227),vec3(0.72,0.42,0.05),step(0.5,acc));
 vec3 lt=mix(pap,mix(lp,ip,txt),best*cx*mix(0.75,1.0,txt));
 float e=abs(p.y/S.y-0.32)+0.015*n(vec2(p.x*0.01,3.0)),wp=1.0-smoothstep(W*1.05-0.05,W*1.05,e);
 if(W<=0.0)wp=0.0;
 vec3 col=mix(dk,lt,wp);
 float q=(e-W*1.05+0.02)*60.0,edge=exp(-q*q)*step(0.001,W)*step(W,0.98);
 col+=vec3(0.93,0.69,0.27)*edge*mix(0.7,0.12,wp);
 OUT=vec4(col,1.0);
}";

/// What the graphics card holds. Made in the first paint and freed when the first launch ends.
struct Card {
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    texture: glow::Texture,
    size: (usize, usize),
}

impl Card {
    /// `None` when this graphics card can't, or is really the processor pretending to be one.
    fn new(gl: &glow::Context) -> Option<Card> {
        use glow::HasContext as _;
        let version = egui_glow::ShaderVersion::get(gl);
        let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) }.to_ascii_lowercase();
        let pretend = ["llvmpipe", "softpipe", "swiftshader", "basic render", "gdi generic"];
        let forced = cfg!(debug_assertions) && std::env::var_os("DRAFTR_FORCE_LINES").is_some();
        if !forced && pretend.iter().any(|name| renderer.contains(name)) {
            return None;
        }
        // Very old drivers can't keep a vertex array, and asking them for one stops the app.
        let arrays = ["GL_ARB_vertex_array_object", "GL_OES_vertex_array_object", "GL_APPLE_vertex_array_object"];
        if gl.version().major < 3 && !arrays.iter().any(|name| gl.supported_extensions().contains(*name)) {
            return None;
        }
        let modern = version.is_new_shader_interface();
        let head = |fragment: bool| {
            let precision = if fragment && version.is_embedded() { "precision highp float;\n" } else { "" };
            let names = match (modern, fragment) {
                (true, true) => "out vec4 OUT;\n#define TEX texture\n",
                (false, true) => "#define OUT gl_FragColor\n#define TEX texture2D\n",
                (true, false) => "#define IN in\n",
                (false, false) => "#define IN attribute\n",
            };
            format!("{}\n{precision}{names}", version.version_declaration())
        };
        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = Vec::new();
            let mut ok = true;
            for (kind, source) in [
                (glow::VERTEX_SHADER, head(false) + VERTEX),
                (glow::FRAGMENT_SHADER, head(true) + FRAGMENT),
            ] {
                let Ok(shader) = gl.create_shader(kind) else {
                    ok = false;
                    break;
                };
                gl.shader_source(shader, &source);
                gl.compile_shader(shader);
                ok &= gl.get_shader_compile_status(shader);
                gl.attach_shader(program, shader);
                shaders.push(shader);
            }
            if ok {
                gl.bind_attrib_location(program, 0, "a");
                gl.link_program(program);
                ok = gl.get_program_link_status(program);
            }
            for shader in shaders {
                gl.detach_shader(program, shader);
                gl.delete_shader(shader);
            }
            let parts = if ok {
                gl.create_vertex_array().ok().zip(gl.create_buffer().ok()).zip(gl.create_texture().ok())
            } else {
                None
            };
            let Some(((vao, vbo), texture)) = parts else {
                gl.delete_program(program);
                return None;
            };
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let corners: Vec<u8> = [-1.0_f32, -1.0, 3.0, -1.0, -1.0, 3.0].iter().flat_map(|v| v.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &corners, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (key, value) in [
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
            }
            Some(Card { program, vao, vbo, texture, size: (0, 0) })
        }
    }

    fn free(self, gl: &glow::Context) {
        use glow::HasContext as _;
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
            gl.delete_texture(self.texture);
        }
    }

    fn draw(&mut self, gl: &glow::Context, mask: &Mask, look: &Drawn, fresh: bool, view: &egui::PaintCallbackInfo) {
        use glow::HasContext as _;
        let area = view.viewport_in_pixels();
        unsafe {
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            if fresh || self.size != (mask.w, mask.h) {
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                let bytes = mask.px.as_flattened();
                let (w, h) = (mask.w as i32, mask.h as i32);
                if self.size == (mask.w, mask.h) {
                    let data = glow::PixelUnpackData::Slice(Some(bytes));
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, data);
                } else {
                    let data = glow::PixelUnpackData::Slice(Some(bytes));
                    let format = glow::RGBA as i32;
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, format, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, data);
                    self.size = (mask.w, mask.h);
                }
            }
            let at = |name: &str| gl.get_uniform_location(self.program, name);
            let set = |name: &str, v: f32| gl.uniform_1_f32(at(name).as_ref(), v);
            gl.uniform_2_f32(at("R").as_ref(), area.width_px as f32, area.height_px as f32);
            gl.uniform_2_f32(at("O").as_ref(), area.left_px as f32, area.from_bottom_px as f32);
            gl.uniform_4_f32(at("K").as_ref(), look.fade[0], look.fade[1], look.fade[2], look.fade[3]);
            gl.uniform_1_i32(at("X").as_ref(), 0);
            for (name, v) in [
                ("Z", view.pixels_per_point),
                ("T", look.time),
                ("SP", look.pitch),
                ("V", look.voice),
                ("W", look.paper),
                ("F", look.quiet * 0.85),
                ("D", look.quiet),
            ] {
                set(name, v);
            }
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.enable(glow::BLEND);
        }
    }
}

/// The values one frame is drawn with. They glide toward the mood.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    time: f32,
    pitch: f32,
    paper: f32,
    voice: f32,
    quiet: f32,
    /// Fade start from the left and the bottom, then how soft each edge is. In points.
    fade: [f32; 4],
}

fn noise(x: f32, y: f32) -> f32 {
    let hash = |x: f32, y: f32| {
        let (mut a, mut b) = ((x * 123.34).rem_euclid(1.0), (y * 456.21).rem_euclid(1.0));
        let d = a * (a + 45.32) + b * (b + 45.32);
        a += d;
        b += d;
        (a * b).rem_euclid(1.0)
    };
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (ease(x - ix), ease(y - iy));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let top = mix(hash(ix, iy), hash(ix + 1.0, iy), fx);
    mix(top, mix(hash(ix, iy + 1.0), hash(ix + 1.0, iy + 1.0), fx), fy) * 2.0 - 1.0
}

/// The same lines as one still picture, worked out on the processor.
fn still_picture(mask: &Mask, look: &Drawn, size: egui::Vec2) -> ColorImage {
    let (w, h) = (mask.w, mask.h);
    let k = w as f32 / size.x.max(1.0);
    let pitch = look.pitch * k;
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let step = |a: f32, b: f32, x: f32| ease((x - a) / (b - a).max(1e-4));
    let paper = look.paper > 0.5;
    let (sheet, thin, bold, accent) = if paper {
        ([244.0, 241.0, 228.0], [129.0, 159.0, 194.0], [18.0, 35.0, 58.0], [184.0, 107.0, 13.0])
    } else if look.quiet > 0.5 {
        ([13.0, 23.0, 39.0], [77.0, 92.0, 115.0], [140.0, 153.0, 173.0], [140.0, 153.0, 173.0])
    } else {
        ([13.0, 23.0, 39.0], [78.0, 128.0, 194.0], [245.0, 240.0, 226.0], [238.0, 176.0, 68.0])
    };
    let mut best = vec![0.0_f32; w * h];
    let mut out = vec![sheet; w * h];
    for rule in 0..(h as f32 / pitch).ceil() as usize + 1 {
        let y0 = (rule as f32 + 0.5) * pitch;
        let row = (y0 as usize).min(h.saturating_sub(1));
        for x in 0..w {
            let px = mask.px[row * w + x];
            let (tidy, at) = (f32::from(px[1]) / 255.0, x as f32 / k);
            let m = ((1.0 - tidy) * (1.0 - look.quiet * 0.85)).clamp(0.0, 1.4);
            let i = rule as f32;
            let sway = if m > 0.05 {
                noise(at * 0.0055 + 1.3, i * 0.17) * 5.2 + noise(at * 0.017 - 2.2, i * 0.31 + 9.0) * 2.6
            } else {
                0.0
            };
            let letters = step(0.2, 0.7, f32::from(px[0]) / 255.0);
            let y = y0 + pitch * m * sway;
            let half = 0.5 * k + (pitch * (0.36 + 0.24 * tidy) - 0.5 * k) * letters;
            let fade = step(look.fade[0] - look.fade[2], look.fade[0] + look.fade[2], at)
                * (1.0 - step(look.fade[1], look.fade[1] + look.fade[3], y / k));
            let strength = fade * (0.46 + 0.2 * m + (1.0 - 0.46 - 0.2 * m) * letters);
            let ink = mix(thin, if px[2] > 127 { accent } else { bold }, letters);
            let (a, b) = ((y - half - 1.0).floor().max(0.0) as usize, (y + half + 1.0).ceil().max(0.0) as usize);
            for ty in a..b.min(h) {
                let cover = (half + 0.5 - (ty as f32 + 0.5 - y).abs()).clamp(0.0, 1.0) * strength;
                let at = ty * w + x;
                if cover > best[at] {
                    best[at] = cover;
                    out[at] = mix(sheet, ink, cover);
                }
            }
        }
    }
    ColorImage {
        size: [w, h],
        pixels: out.iter().map(|c| Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)).collect(),
    }
}

#[derive(Default)]
struct Shared {
    card: Option<Card>,
    /// Set once this PC has shown that it can't draw the moving lines.
    cannot: bool,
}

pub(crate) struct Lines {
    mask: Arc<Mutex<Mask>>,
    shared: Arc<Mutex<Shared>>,
    shown: Option<Drawn>,
    painted: Option<(Scene, egui::Vec2, f32)>,
    still: Option<(TextureHandle, Drawn)>,
    time: f32,
    shake: f32,
    slow: u32,
    too_slow: bool,
}

impl Lines {
    pub(crate) fn new() -> Self {
        Lines {
            mask: Arc::new(Mutex::new(Mask::new())),
            shared: Arc::default(),
            shown: None,
            painted: None,
            still: None,
            time: 3.0,
            shake: 0.0,
            slow: 0,
            too_slow: false,
        }
    }

    /// Ruffles the lines for a moment, as when a new word arrives.
    pub(crate) fn ruffle(&mut self) {
        self.shake = 1.0;
    }

    /// True when the lines hold still: animations are off, or this PC can't keep up.
    pub(crate) fn is_still(&self, animate: bool) -> bool {
        !animate || self.too_slow || self.shared.lock().is_ok_and(|s| s.cannot)
    }

    /// Draws the lines over `rect`. `animate` is the system's animation setting.
    pub(crate) fn show(&mut self, ui: &egui::Ui, rect: Rect, scene: &Scene, mood: Mood, animate: bool) {
        let ctx = ui.ctx();
        let size = rect.size();
        if size.x < 8.0 || size.y < 8.0 {
            return;
        }
        let real_dt = ctx.input(|i| i.unstable_dt);
        let dt = real_dt.min(0.05);
        let still = self.is_still(animate);
        let (soft_x, soft_y) = if mood.left > 0.0 { (size.x * 0.045, size.y * 0.07) } else { (1.0, size.y * 0.13) };
        let aim = Drawn {
            time: self.time,
            pitch: if narrow(size) { 4.2 } else { (size.y / 135.0).max(5.2) },
            paper: mood.paper,
            voice: mood.voice.clamp(0.0, 1.0) * 0.64,
            quiet: f32::from(u8::from(mood.quiet)),
            fade: [
                if mood.left > 0.0 { size.x * mood.left } else { -200.0 },
                size.y * mood.bottom,
                soft_x,
                soft_y,
            ],
        };
        let drawn = match self.shown {
            Some(was) if !still => {
                self.time += dt;
                self.shake = (self.shake - dt * 1.5).max(0.0);
                let near = |a: f32, b: f32, speed: f32| a + (b - a) * (1.0 - (-dt * speed).exp());
                let voice = aim.voice.max(self.shake * self.shake * 0.9);
                let paper = near(was.paper, aim.paper, 7.0);
                Drawn {
                    time: self.time,
                    pitch: aim.pitch,
                    // While the page turns, `mood` already moves in small steps.
                    paper: if (paper - aim.paper).abs() < 0.01 || aim.paper.fract() != 0.0 { aim.paper } else { paper },
                    voice: near(was.voice, voice, if voice > was.voice { 14.0 } else { 7.0 }),
                    quiet: near(was.quiet, aim.quiet, 6.0),
                    fade: [0, 1, 2, 3].map(|i| near(was.fade[i], aim.fade[i], 5.0)),
                }
            }
            _ => aim,
        };
        self.shown = Some(drawn);

        let fresh = self.painted.as_ref().is_none_or(|(s, z, k)| s != scene || *z != size || *k != mood.squeeze);
        if fresh {
            if let Ok(mut mask) = self.mask.lock() {
                mask.paint(size, scene, mood.squeeze);
            }
            self.painted = Some((scene.clone(), size, mood.squeeze));
        }
        if still {
            let drawn = Drawn { time: 0.0, voice: 0.0, ..drawn };
            if fresh || self.still.as_ref().is_none_or(|(_, was)| *was != drawn) {
                if let Ok(mask) = self.mask.lock() {
                    let picture = still_picture(&mask, &drawn, size);
                    match &mut self.still {
                        Some((texture, was)) => {
                            texture.set(picture, TextureOptions::LINEAR);
                            *was = drawn;
                        }
                        None => {
                            let texture = ctx.load_texture("draftr_first_lines", picture, TextureOptions::LINEAR);
                            self.still = Some((texture, drawn));
                        }
                    }
                }
            }
            if let Some((texture, _)) = &self.still {
                let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(texture.id(), rect, whole, Color32::WHITE);
            }
            return;
        }
        // The first frames build the app's own pictures, so only a long run of slow ones counts.
        self.slow = if real_dt > SLOW_FRAME && real_dt < 1.0 { self.slow + 1 } else { 0 };
        let forced = cfg!(debug_assertions) && std::env::var_os("DRAFTR_FORCE_LINES").is_some();
        self.too_slow |= self.slow >= SLOW_FRAMES && !forced;
        let (mask, shared) = (self.mask.clone(), self.shared.clone());
        let repaint = ctx.clone();
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |view, painter| {
                let (Ok(mask), Ok(mut shared)) = (mask.lock(), shared.lock()) else { return };
                if shared.card.is_none() && !shared.cannot {
                    shared.card = Card::new(painter.gl());
                    shared.cannot = shared.card.is_none();
                    if shared.cannot {
                        repaint.request_repaint();
                    }
                }
                if let Some(card) = &mut shared.card {
                    card.draw(painter.gl(), &mask, &drawn, fresh, &view);
                }
            })),
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(15));
    }

    /// Gives the graphics card its memory back. Call it once the first launch is over.
    pub(crate) fn free(self, gl: Option<&glow::Context>) {
        if let (Some(gl), Ok(mut shared)) = (gl, self.shared.lock()) {
            if let Some(card) = shared.card.take() {
                card.free(gl);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence(arrived: f32, tidied: f32) -> Scene {
        let words = |list: &[(&str, Part)]| list.iter().map(|(t, p)| ((*t).to_owned(), *p)).collect::<Vec<_>>();
        Scene::Sentence {
            messy: words(&[("um,", Part::Slip), ("let's", Part::Keep), ("talk", Part::Keep)]),
            clean: words(&[("Let's talk", Part::Settled)]),
            arrived,
            tidied,
        }
    }

    #[test]
    fn the_mask_says_where_words_are_and_how_tidy_the_lines_lie() {
        let mut mask = Mask::new();
        let size = egui::vec2(960.0, 720.0);
        let ink = |mask: &Mask| mask.px.iter().filter(|p| p[0] > 128).count();
        let accent = |mask: &Mask| mask.px.iter().filter(|p| p[2] > 128).count();
        mask.paint(size, &sentence(0.0, 0.0), 1.0);
        assert!(ink(&mask) > 5_000 && accent(&mask) == 0);
        assert!(mask.px.iter().all(|p| p[1] < 128), "nothing is tidy before anything has arrived");
        mask.paint(size, &sentence(1.0, 0.0), 1.0);
        assert!(accent(&mask) > 200, "slips are struck out once they have arrived");
        assert!(mask.px.iter().all(|p| p[1] > 128));
        mask.paint(size, &sentence(1.0, 1.0), 1.0);
        assert!(ink(&mask) > 5_000, "the clean sentence is there");
        mask.paint(size, &sentence(1.0, 1.0), 0.3);
        assert_eq!(ink(&mask), 0, "a window without room shows no words");
    }

    #[test]
    fn words_stay_inside_any_window() {
        let mut mask = Mask::new();
        for size in [egui::vec2(480.0, 560.0), egui::vec2(480.0, 760.0), egui::vec2(960.0, 720.0), egui::vec2(3840.0, 2160.0)] {
            for scene in [sentence(1.0, 0.0), sentence(1.0, 1.0), Scene::Say { rows: vec!["Guten Tag".into()], calm: 250.0 }] {
                mask.paint(size, &scene, 1.0);
                let edge = (0..mask.h).any(|y| mask.px[y * mask.w][0] > 128 || mask.px[y * mask.w + mask.w - 1][0] > 128);
                assert!(!edge, "{scene:?} touches the edge at {size:?}");
            }
        }
    }

    #[test]
    fn the_still_picture_shows_the_same_words_on_navy_and_on_paper() {
        let mut mask = Mask::new();
        let size = egui::vec2(960.0, 720.0);
        mask.paint(size, &sentence(1.0, 0.0), 1.0);
        let look = |paper| Drawn { time: 0.0, pitch: 5.3, paper, voice: 0.0, quiet: 0.0, fade: [-200.0, 600.0, 1.0, 60.0] };
        let bright = |c: &Color32| c.r() > 200 && c.g() > 200;
        let night = still_picture(&mask, &look(0.0), size);
        let day = still_picture(&mask, &look(1.0), size);
        assert_eq!(night.size, [mask.w, mask.h]);
        let words = night.pixels.iter().filter(|c| bright(c)).count();
        assert!(words > 5_000 && words < night.pixels.len() / 4);
        assert!(day.pixels.iter().filter(|c| bright(c)).count() > day.pixels.len() / 2);
        // Below the fade there is only the sheet.
        assert_eq!(night.pixels[night.pixels.len() - 1], Color32::from_rgb(13, 23, 39));
    }

    #[test]
    fn every_picture_opens_and_other_scripts_are_not_drawn_as_boxes() {
        assert!(PICTURES.iter().all(|(text, _)| picture(text).is_some_and(|p| p.height() == 139)));
        assert!(can_draw("Cześć, à seize heures. dörtte ı ş ğ"));
        assert!(!can_draw("日本語") && !can_draw("Здравствуйте"));
    }
}
