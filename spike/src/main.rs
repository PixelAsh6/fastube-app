//! FasTUBE renderer spike. Measures the three hardest UI pieces of the desktop app
//! on glow and wgpu: the 2 -> 3 column reflow (queue opens), the karaoke syllable
//! wipe, and the drifting blurred-art background.
//!
//! Run: fastube-spike [--renderer glow|wgpu] [--mode fullscreen|browse]
//!      [--fps N] [--bg-fps N] [--width W] [--height H]
//! Keys: Space play/pause, Q queue, F OS fullscreen, Esc leave fullscreen,
//!       M switch mode, Left/Right seek 5 s.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use egui::{
    Color32, ColorImage, CornerRadius, FontId, Pos2, Rect, Stroke, TextureHandle, TextureOptions,
    Vec2,
};

const DURATION: f32 = 64.0;
const QUEUE_W: f32 = 340.0;
const LINE_GAP: f32 = 0.45;
const ACCENT: Color32 = Color32::from_rgb(232, 98, 76);

struct Args {
    renderer: &'static str,
    mode: Mode,
    fps: f32,
    bg_fps: f32,
    width: f32,
    height: f32,
    paused: bool,
    no_feather: bool,
    novsync: bool,
    thin_fonts: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Fullscreen,
    Browse,
}

impl Args {
    fn parse() -> Self {
        let mut a = Args {
            renderer: "glow",
            mode: Mode::Fullscreen,
            fps: 144.0,
            bg_fps: 30.0,
            width: 1600.0,
            height: 900.0,
            paused: false,
            no_feather: false,
            novsync: false,
            thin_fonts: false,
        };
        let mut it = std::env::args().skip(1);
        while let Some(k) = it.next() {
            let v = it.next().unwrap_or_default();
            match k.as_str() {
                "--renderer" if v == "wgpu" => a.renderer = "wgpu",
                "--renderer" => a.renderer = "glow",
                "--mode" if v == "browse" => a.mode = Mode::Browse,
                "--mode" => a.mode = Mode::Fullscreen,
                "--fps" => a.fps = v.parse().unwrap_or(144.0),
                "--bg-fps" => a.bg_fps = v.parse().unwrap_or(30.0),
                "--width" => a.width = v.parse().unwrap_or(1600.0),
                "--height" => a.height = v.parse().unwrap_or(900.0),
                "--paused" => a.paused = true,
                "--no-feather" => a.no_feather = true,
                "--novsync" => a.novsync = true,
                "--thin-fonts" => a.thin_fonts = true,
                _ => {}
            }
        }
        a
    }
}

struct Syl {
    text: String,
    start: f32,
    dur: f32,
}

struct LyricLine {
    syls: Vec<Syl>,
    /// Syllable count per word, so layout can put gaps between words.
    words: Vec<usize>,
    roman: Option<String>,
    start: f32,
    end: f32,
    duet: bool,
}

fn split_syllables(word: &str) -> Vec<String> {
    let vowels = ['a', 'e', 'i', 'o', 'u'];
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut vowel_seen = false;
    for c in word.chars() {
        cur.push(c);
        if vowels.contains(&c.to_ascii_lowercase()) {
            vowel_seen = true;
        } else if vowel_seen && cur.chars().count() >= 2 {
            out.push(std::mem::take(&mut cur));
            vowel_seen = false;
        } else if cur.chars().count() >= 4 {
            out.push(std::mem::take(&mut cur));
            vowel_seen = false;
        }
    }
    if !cur.is_empty() {
        if cur.chars().count() <= 2 {
            if let Some(last) = out.last_mut() {
                last.push_str(&cur);
            } else {
                out.push(cur);
            }
        } else {
            out.push(cur);
        }
    }
    out
}

fn build_lyrics() -> Vec<LyricLine> {
    const TEXT: &[&str] = &[
        "Every night I count the streetlights passing by",
        "And every one of them is named after your eyes",
        "The radio is playing something half asleep",
        "A slow parade of songs I never chose to keep",
        "You said the city sounds like rain on old records",
        "I said the silence sounds like everything between us",
        "So hold the note a little longer than the road allows",
        "Because the morning always breaks what dusk has vowed",
        "Turn the volume up until the walls forget their names",
        "We are a chorus in a language without tenses",
        "And if the tape runs out before the story ends",
        "I will hum the rest until my voice amends it",
        "Every streetlight is a measure in this song",
        "Every silence is a chord that holds too long",
        "So keep the engine low and let the melody decide",
        "How far tonight is willing to be our last ride",
    ];
    let mut lines = Vec::new();
    let mut t = 1.2;
    for (i, text) in TEXT.iter().enumerate() {
        let words: Vec<Vec<String>> = text.split(' ').map(split_syllables).collect();
        let total: usize = words
            .iter()
            .flatten()
            .map(|s| s.len())
            .sum::<usize>()
            .max(1);
        let mut syls = Vec::new();
        let mut st = t;
        for word in &words {
            for syl in word {
                let dur = 0.16 + 0.55 * (syl.len() as f32 / total as f32);
                syls.push(Syl {
                    text: syl.clone(),
                    start: st,
                    dur,
                });
                st += dur;
            }
            st += 0.04;
        }
        let end = st + 0.1;
        lines.push(LyricLine {
            syls,
            words: words.iter().map(|w| w.len()).collect(),
            roman: (i == 1 || i == 11).then(|| "romanized second row goes here".to_owned()),
            start: t,
            end,
            duet: i >= 8 && i % 2 == 1,
        });
        t = end + LINE_GAP;
        if i == 7 {
            t += 3.5;
        }
    }
    lines
}

fn make_art(w: usize, h: usize) -> ColorImage {
    let blobs = [
        (0.25, 0.30, 0.28, 240.0, 60.0, 30.0),
        (0.75, 0.65, 0.32, 30.0, 200.0, 160.0),
        (0.60, 0.20, 0.20, 230.0, 120.0, 180.0),
        (0.20, 0.80, 0.25, 60.0, 90.0, 220.0),
    ];
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let mut r = 30.0 + 150.0 * fx + 20.0 * fy;
            let mut g = 24.0 + 30.0 * (1.0 - fx) * fy;
            let mut b = 90.0 + 110.0 * (1.0 - fx * 0.4) * (1.0 - fy * 0.5);
            for (bx, by, br, cr, cg, cb) in blobs {
                let d = ((fx - bx).powi(2) + (fy - by).powi(2)).sqrt();
                let wgt = (-(d / br).powi(2)).exp();
                r += cr * wgt;
                g += cg * wgt;
                b += cb * wgt;
            }
            px.push(Color32::from_rgb(
                r.clamp(0.0, 255.0) as u8,
                g.clamp(0.0, 255.0) as u8,
                b.clamp(0.0, 255.0) as u8,
            ));
        }
    }
    ColorImage::new([w, h], px)
}

fn downscale(img: &ColorImage, n: usize) -> ColorImage {
    let (w, h) = (img.resolution()[0], img.resolution()[1]);
    let src = img.pixels();
    let mut out = vec![Color32::BLACK; n * n];
    for y in 0..n {
        for x in 0..n {
            let x0 = x * w / n;
            let x1 = ((x + 1) * w / n).max(x0 + 1);
            let y0 = y * h / n;
            let y1 = ((y + 1) * h / n).max(y0 + 1);
            let (mut r, mut g, mut b, mut k) = (0u32, 0u32, 0u32, 0u32);
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let c = src[yy * w + xx];
                    r += c.r() as u32;
                    g += c.g() as u32;
                    b += c.b() as u32;
                    k += 1;
                }
            }
            out[y * n + x] = Color32::from_rgb((r / k) as u8, (g / k) as u8, (b / k) as u8);
        }
    }
    ColorImage::new([n, n], out)
}

fn box_blur(img: &mut ColorImage, radius: usize) {
    let n = img.resolution()[0];
    let mut tmp = img.pixels().to_vec();
    for _ in 0..2 {
        for y in 0..n {
            for x in 0..n {
                let (mut r, mut g, mut b, mut k) = (0u32, 0u32, 0u32, 0u32);
                for dx in x.saturating_sub(radius)..=(x + radius).min(n - 1) {
                    let c = img.pixels()[y * n + dx];
                    r += c.r() as u32;
                    g += c.g() as u32;
                    b += c.b() as u32;
                    k += 1;
                }
                tmp[y * n + x] = Color32::from_rgb((r / k) as u8, (g / k) as u8, (b / k) as u8);
            }
        }
        for y in 0..n {
            for x in 0..n {
                let (mut r, mut g, mut b, mut k) = (0u32, 0u32, 0u32, 0u32);
                for dy in y.saturating_sub(radius)..=(y + radius).min(n - 1) {
                    let c = tmp[dy * n + x];
                    r += c.r() as u32;
                    g += c.g() as u32;
                    b += c.b() as u32;
                    k += 1;
                }
                img.pixels_mut()[y * n + x] =
                    Color32::from_rgb((r / k) as u8, (g / k) as u8, (b / k) as u8);
            }
        }
    }
}

fn dim_color(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(235, 235, 245, (a * 255.0) as u8)
}

fn bright_color(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 244, 240, (a * 255.0) as u8)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn fmt_time(t: f32) -> String {
    format!("{}:{:02}", (t / 60.0) as i32, (t % 60.0) as i32)
}

struct Cell {
    x: f32,
    w: f32,
    row: usize,
    galley: Arc<egui::Galley>,
    syl: usize,
}

/// One laid-out lyric line: the active line keeps per-syllable cells for the
/// wipe; every other line is a single wrapped galley.
struct LaidLine {
    cells: Vec<Cell>,
    simple: Option<Arc<egui::Galley>>,
    size: f32,
    height: f32,
}

struct SpikeApp {
    mode: Mode,
    playing: bool,
    t: f32,
    queue_open: bool,
    queue_anim: f32,
    fullscreen: bool,
    scroll: f32,
    art: TextureHandle,
    art_blur: TextureHandle,
    lyrics: Vec<LyricLine>,
    galley_cache: HashMap<(String, u32), Arc<egui::Galley>>,
    laid_key: Option<(usize, i32, i32)>,
    laid: Vec<LaidLine>,
    fps: f32,
    bg_fps: f32,
    renderer: &'static str,
    frame_ema: f32,
    our_ms_ema: f32,
    last_report: f64,
    last_frame: Option<f64>,
}

fn galley_of(
    cache: &mut HashMap<(String, u32), Arc<egui::Galley>>,
    p: &egui::Painter,
    text: &str,
    size: f32,
) -> Arc<egui::Galley> {
    let key = (text.to_owned(), (size * 4.0).round() as u32);
    if let Some(g) = cache.get(&key) {
        return g.clone();
    }
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE);
    cache.insert(key, g.clone());
    g
}

impl SpikeApp {
    fn new(cc: &eframe::CreationContext, args: &Args) -> Self {
        if args.thin_fonts {
            let mut fonts = egui::FontDefinitions::default();
            let mut load = |path: &str, name: &str| {
                if let Ok(data) = std::fs::read(path) {
                    fonts.font_data.insert(
                        name.to_owned(),
                        std::sync::Arc::new(egui::FontData::from_owned(data)),
                    );
                }
            };
            load(r"C:\Windows\Fonts\segoeui.ttf", "seg-ui");
            load(r"C:\Windows\Fonts\segoeuib.ttf", "seg-ui-bold");
            if fonts.font_data.contains_key("seg-ui") {
                fonts.families = std::collections::BTreeMap::new();
                fonts.families.insert(
                    egui::FontFamily::Proportional,
                    vec!["seg-ui".into(), "seg-ui-bold".into()],
                );
                fonts
                    .families
                    .insert(egui::FontFamily::Monospace, vec!["seg-ui".into()]);
                fonts.families.insert(
                    egui::FontFamily::Name("small".into()),
                    vec!["seg-ui".into()],
                );
                cc.egui_ctx.set_fonts(fonts);
            }
        }
        if args.no_feather {
            cc.egui_ctx.tessellation_options_mut(|o| {
                o.feathering = false;
                o.round_text_to_pixels = true;
            });
        }
        let art = make_art(256, 256);
        let mut blur = downscale(&art, 96);
        box_blur(&mut blur, 10);
        SpikeApp {
            mode: args.mode,
            playing: !args.paused,
            t: 0.0,
            queue_open: false,
            queue_anim: 0.0,
            fullscreen: false,
            scroll: 0.0,
            art: cc.egui_ctx.load_texture("art", art, TextureOptions::LINEAR),
            art_blur: cc
                .egui_ctx
                .load_texture("art_blur", blur, TextureOptions::LINEAR),
            lyrics: build_lyrics(),
            galley_cache: HashMap::new(),
            laid_key: None,
            laid: Vec::new(),
            fps: args.fps,
            bg_fps: args.bg_fps,
            renderer: args.renderer,
            frame_ema: 0.0,
            our_ms_ema: 0.0,
            last_report: 0.0,
            last_frame: None,
        }
    }

    fn active_line(&self) -> usize {
        let mut idx = 0;
        for (i, l) in self.lyrics.iter().enumerate() {
            if self.t >= l.start - 0.3 {
                idx = i;
            }
        }
        idx
    }

    fn painter(ctx: &egui::Context, name: &str) -> egui::Painter {
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique(name),
        ))
    }
}

impl eframe::App for SpikeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let dt = match self.last_frame {
            Some(prev) => ((now - prev) as f32).clamp(0.0, 0.05),
            None => 0.0,
        };
        self.last_frame = Some(now);
        self.frame_ema = if self.frame_ema <= 0.0 {
            dt
        } else {
            self.frame_ema * 0.9 + dt * 0.1
        };
        if now - self.last_report > 2.0 {
            self.last_report = now;
            let mode = if self.mode == Mode::Fullscreen {
                "fullscreen"
            } else {
                "browse"
            };
            let fps = if self.frame_ema > 0.0 {
                1.0 / self.frame_ema
            } else {
                0.0
            };
            eprintln!(
                "spike renderer={} mode={} fps_ema={fps:.1} frame_ms={:.2} our_ms={:.2} queue={:.2} playing={}",
                self.renderer,
                mode,
                self.frame_ema * 1000.0,
                self.our_ms_ema * 1000.0,
                self.queue_anim,
                self.playing
            );
        }

        if self.playing {
            self.t = (self.t + dt) % DURATION;
        }
        let target = if self.queue_open { 1.0 } else { 0.0 };
        if (self.queue_anim - target).abs() > 0.0005 {
            let k = 1.0 - (-dt * 11.0).exp();
            self.queue_anim += (target - self.queue_anim) * k;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Q)) {
            self.queue_open = !self.queue_open;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.playing = !self.playing;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::M)) {
            self.mode = if self.mode == Mode::Fullscreen {
                Mode::Browse
            } else {
                Mode::Fullscreen
            };
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.fullscreen {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            self.t = (self.t - 5.0).max(0.0);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            self.t = (self.t + 5.0) % DURATION;
        }

        let screen = ctx.input(|i| i.viewport_rect());
        let t_draw = std::time::Instant::now();
        self.draw_background(&ctx, screen, now);
        match self.mode {
            Mode::Fullscreen => self.draw_fullscreen(&ctx, screen, dt),
            Mode::Browse => self.draw_browse(&ctx, screen),
        }
        let our = t_draw.elapsed().as_secs_f32();
        self.our_ms_ema = if self.our_ms_ema <= 0.0 {
            our
        } else {
            self.our_ms_ema * 0.9 + our * 0.1
        };

        let animating = self.playing
            || (self.queue_anim - if self.queue_open { 1.0 } else { 0.0 }).abs() > 0.001;
        if animating {
            let fps = if self.mode == Mode::Fullscreen {
                self.fps
            } else {
                self.bg_fps
            };
            ctx.request_repaint_after(Duration::from_secs_f64((1.0 / fps) as f64));
        }
    }
}

impl SpikeApp {
    fn draw_background(&mut self, ctx: &egui::Context, screen: Rect, now: f64) {
        let p = ctx.layer_painter(egui::LayerId::background());
        let drift = 0.09;
        let half = 0.5 - 0.5 / 1.25;
        let u0 = half + drift * (now * 0.05).sin() as f32;
        let v0 = half + drift * (now * 0.041).cos() as f32;
        let span = 1.0 / 1.25;
        let uv = Rect::from_min_size(Pos2::new(u0, v0), Vec2::new(span, span));
        p.image(self.art_blur.id(), screen, uv, Color32::WHITE);
        p.rect_filled(screen, 0, Color32::from_black_alpha(120));
    }

    fn draw_fullscreen(&mut self, ctx: &egui::Context, screen: Rect, dt: f32) {
        let p = Self::painter(ctx, "fs");
        let queue_w = QUEUE_W * ease_out(self.queue_anim);
        let content_max_x = screen.max.x - queue_w;
        let art_w = ((content_max_x - screen.min.x) * 0.44).round();
        let pad = 56.0;

        let art_size = (art_w - pad * 2.0).max(80.0);
        let art_rect = Rect::from_min_size(Pos2::new(pad, pad + 24.0), Vec2::splat(art_size));
        p.image(
            self.art.id(),
            art_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        let mut cy = art_rect.max.y + 28.0;
        let title = p.layout_no_wrap(
            "Streetlights (feat. the night)".to_owned(),
            FontId::proportional(30.0),
            Color32::WHITE,
        );
        p.galley(Pos2::new(pad, cy), title, Color32::WHITE);
        cy += 42.0;
        let artist = p.layout_no_wrap(
            "FasTUBE demo artists - Long Night Roads (2026)".to_owned(),
            FontId::proportional(18.0),
            dim_color(0.6),
        );
        p.galley(Pos2::new(pad, cy), artist, Color32::WHITE);
        cy += 48.0;
        for (i, label) in ["dislike", "add", "more"].iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(pad + i as f32 * 46.0, cy), Vec2::splat(38.0));
            p.rect_filled(r, CornerRadius::same(10), Color32::from_white_alpha(18));
            let g = p.layout_no_wrap(
                (*label).to_owned(),
                FontId::proportional(10.0),
                dim_color(0.7),
            );
            p.galley(Pos2::new(r.min.x + 5.0, r.min.y + 12.0), g, Color32::WHITE);
        }

        cy += 64.0;
        let bar = Rect::from_min_max(Pos2::new(pad, cy), Pos2::new(art_w - pad, cy + 6.0));
        p.rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(28));
        let frac = (self.t / DURATION).clamp(0.0, 1.0);
        p.rect_filled(
            Rect::from_min_max(
                bar.min,
                Pos2::new(bar.min.x + bar.width() * frac, bar.max.y),
            ),
            CornerRadius::same(3),
            ACCENT,
        );
        cy += 28.0;
        let times = p.layout_no_wrap(
            format!("{}  /  {}", fmt_time(self.t), fmt_time(DURATION)),
            FontId::proportional(13.0),
            dim_color(0.6),
        );
        p.galley(Pos2::new(pad, cy), times, Color32::WHITE);
        cy += 36.0;
        draw_transport(&p, Pos2::new(pad, cy), art_w - pad * 2.0, self.playing);

        let lyrics_rect = Rect::from_min_max(
            Pos2::new(art_w + 10.0, screen.min.y),
            Pos2::new(content_max_x, screen.max.y),
        );
        self.draw_lyrics(ctx, lyrics_rect, dt);

        if self.queue_anim > 0.003 {
            let qrect =
                Rect::from_min_max(Pos2::new(screen.max.x - queue_w, screen.min.y), screen.max);
            self.draw_queue(ctx, qrect);
        }
    }

    fn draw_lyrics(&mut self, ctx: &egui::Context, area: Rect, dt: f32) {
        let p = Self::painter(ctx, "lyrics");
        let active = self.active_line();
        let base = (area.height() / 13.0).clamp(26.0, 46.0);
        let max_w = area.width() - 48.0;
        let pad_x = area.min.x + 24.0;
        let anchor_y = area.min.y + area.height() * 0.36;

        // layout is cached: rebuilt only when the active line, width or size changes
        let key = (active, max_w.round() as i32, (base * 4.0) as i32);
        if self.laid_key != Some(key) {
            self.laid_key = Some(key);
            self.laid = self.build_laid(active, base, max_w, &p);
        }

        let mut ys = Vec::with_capacity(self.laid.len());
        let mut y = 0.0f32;
        for i in 0..self.laid.len() {
            if i < active {
                y -= self.laid[i].height + 16.0;
            } else if i > active {
                y += self.laid[i - 1].height + 16.0;
            }
            ys.push(y);
        }
        let target = -ys[active];
        let k = 1.0 - (-dt * 9.0).exp();
        self.scroll += (target - self.scroll) * k;

        let cur = &self.lyrics[active];
        let next_start = self.lyrics.get(active + 1).map(|l| l.start);
        let in_break = self.t < self.lyrics[0].start - 0.2
            || (self.t >= cur.end && next_start.is_none_or(|s| self.t < s - 0.2));

        for (i, ll) in self.laid.iter().enumerate() {
            let d = (i as i32 - active as i32).abs();
            let y_top = anchor_y + ys[i] + self.scroll - ll.height * 0.5;
            if y_top + ll.height < area.min.y || y_top > area.max.y {
                continue;
            }
            let alpha = if i == active {
                1.0
            } else {
                (0.5 - 0.08 * (d - 1) as f32).clamp(0.14, 0.5)
            };
            if i != active {
                p.galley(
                    Pos2::new(pad_x, y_top),
                    ll.simple.as_ref().unwrap().clone(),
                    dim_color(alpha * 0.8),
                );
                continue;
            }
            let line = &self.lyrics[i];
            if line.duet {
                p.line_segment(
                    [
                        Pos2::new(pad_x - 14.0, y_top + 6.0),
                        Pos2::new(pad_x - 14.0, y_top + ll.height - 6.0),
                    ],
                    Stroke::new(3.0, ACCENT.gamma_multiply(alpha)),
                );
            }
            let row_h = ll.size * 1.32;
            for cell in &ll.cells {
                let s = &line.syls[cell.syl];
                let pos = Pos2::new(pad_x + cell.x, y_top + cell.row as f32 * row_h);
                let bright = bright_color(alpha);
                let dim = dim_color(alpha * 0.8);
                if self.t >= s.start + s.dur {
                    p.galley(pos, cell.galley.clone(), bright);
                } else if self.t >= s.start {
                    p.galley(pos, cell.galley.clone(), dim);
                    let frac = ((self.t - s.start) / s.dur).clamp(0.0, 1.0);
                    let clip = Rect::from_min_size(pos, Vec2::new(cell.w * frac, row_h));
                    p.with_clip_rect(clip)
                        .galley(pos, cell.galley.clone(), bright);
                } else {
                    p.galley(pos, cell.galley.clone(), dim);
                }
            }
            if let Some(roman) = &line.roman {
                let g = galley_of(&mut self.galley_cache, &p, roman, base * 0.4);
                p.galley(
                    Pos2::new(pad_x, y_top + ll.height - row_h * 0.5 + 2.0),
                    g,
                    dim_color(alpha * 0.55),
                );
            }
        }

        if in_break {
            for j in 0..3i32 {
                let phase = (self.t * 2.0 - j as f32 * 0.25).sin() * 0.5 + 0.5;
                let r = 4.0 + 3.0 * phase.clamp(0.0, 1.0);
                p.circle_filled(
                    Pos2::new(pad_x + j as f32 * 26.0 + 6.0, anchor_y),
                    r,
                    dim_color(0.25 + 0.5 * phase.clamp(0.0, 1.0)),
                );
            }
        }
    }

    fn build_laid(
        &mut self,
        active: usize,
        base: f32,
        max_w: f32,
        p: &egui::Painter,
    ) -> Vec<LaidLine> {
        let mut laid = Vec::with_capacity(self.lyrics.len());
        for (i, line) in self.lyrics.iter().enumerate() {
            if i == active {
                let size = base;
                let row_h = size * 1.32;
                let space = galley_of(&mut self.galley_cache, p, " ", size);
                let sw = space.size().x.max(4.0);
                let mut cells: Vec<Cell> = Vec::new();
                let mut x = 0.0f32;
                let mut row = 0usize;
                let mut si = 0usize;
                for (wi, count) in line.words.iter().enumerate() {
                    if wi > 0 {
                        if x + sw > max_w {
                            x = 0.0;
                            row += 1;
                        } else {
                            x += sw;
                        }
                    }
                    for _ in 0..*count {
                        let s = &line.syls[si];
                        let g = galley_of(&mut self.galley_cache, p, &s.text, size);
                        let gw = g.size().x;
                        if x + gw > max_w && x > 0.0 {
                            x = 0.0;
                            row += 1;
                        }
                        cells.push(Cell {
                            x,
                            w: gw,
                            row,
                            galley: g,
                            syl: si,
                        });
                        x += gw;
                        si += 1;
                    }
                }
                let mut height = (row + 1) as f32 * row_h;
                if line.roman.is_some() {
                    height += row_h * 0.5;
                }
                laid.push(LaidLine {
                    cells,
                    simple: None,
                    size,
                    height,
                });
            } else {
                let size = base * 0.84;
                let text = line
                    .words
                    .iter()
                    .scan(0usize, |start, count| {
                        let s = &line.syls[*start..*start + *count];
                        *start += *count;
                        Some(
                            s.iter()
                                .map(|s| s.text.as_str())
                                .collect::<Vec<_>>()
                                .concat(),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let g = p.layout(text, FontId::proportional(size), Color32::WHITE, max_w);
                let height = g.size().y;
                laid.push(LaidLine {
                    cells: Vec::new(),
                    simple: Some(g),
                    size,
                    height,
                });
            }
        }
        laid
    }

    fn draw_queue(&mut self, ctx: &egui::Context, rect: Rect) {
        let p = Self::painter(ctx, "queue");
        let alpha = ease_out(self.queue_anim);
        p.rect_filled(
            rect,
            CornerRadius::same(16),
            Color32::from_black_alpha((175.0 * alpha) as u8),
        );
        let title = p.layout_no_wrap(
            "Queue".to_owned(),
            FontId::proportional(22.0),
            Color32::WHITE,
        );
        p.galley(
            Pos2::new(rect.min.x + 20.0, rect.min.y + 18.0),
            title,
            Color32::WHITE,
        );
        let row_h = 34.0;
        let mut y = rect.min.y + 62.0;
        let mut idx = 0usize;
        while y + row_h < rect.max.y {
            let g = galley_of(
                &mut self.galley_cache,
                &p,
                &format!("{}. Song title number {} - Some artist", idx % 10, idx),
                15.0,
            );
            p.galley(Pos2::new(rect.min.x + 20.0, y), g, dim_color(0.75));
            y += row_h;
            idx += 1;
        }
    }

    fn draw_browse(&mut self, ctx: &egui::Context, screen: Rect) {
        let p = Self::painter(ctx, "browse");
        let queue_w = QUEUE_W * ease_out(self.queue_anim);
        let sidebar = Rect::from_min_size(
            screen.min + Vec2::new(16.0, 16.0),
            Vec2::new(210.0, screen.height() - 130.0),
        );
        p.rect_filled(
            sidebar,
            CornerRadius::same(14),
            Color32::from_black_alpha(90),
        );
        for (i, item) in [
            "Home",
            "Explore",
            "Search",
            "Library",
            "History",
            "Downloads",
        ]
        .iter()
        .enumerate()
        {
            let size = if i == 0 { 17.0 } else { 15.0 };
            let alpha = if i == 0 { 1.0 } else { 0.62 };
            let g = galley_of(&mut self.galley_cache, &p, item, size);
            p.galley(
                Pos2::new(sidebar.min.x + 22.0, sidebar.min.y + 20.0 + i as f32 * 36.0),
                g,
                dim_color(alpha),
            );
        }

        let grid = Rect::from_min_max(
            Pos2::new(sidebar.max.x + 24.0, screen.min.y + 24.0),
            Pos2::new(screen.max.x - queue_w, screen.max.y - 110.0),
        );
        let card_w = 168.0;
        let gap = 18.0;
        let cols = (((grid.width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let rows = 7;
        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                let x = grid.min.x + col as f32 * (card_w + gap);
                let y = grid.min.y + row as f32 * (card_w + 44.0 + gap);
                if y + card_w + 44.0 > grid.max.y {
                    break;
                }
                let hue = ((idx * 47) % 255) as u8;
                let cell = Rect::from_min_size(Pos2::new(x, y), Vec2::new(card_w, card_w));
                p.rect_filled(
                    cell,
                    CornerRadius::same(12),
                    Color32::from_rgb(hue, (255 - hue as u32 / 2) as u8, ((idx * 94) % 255) as u8),
                );
                let g1 = galley_of(&mut self.galley_cache, &p, &format!("Album {idx}"), 14.0);
                p.galley(Pos2::new(x + 2.0, y + card_w + 8.0), g1, dim_color(0.85));
            }
        }

        let bar = Rect::from_min_max(
            Pos2::new(screen.min.x + 16.0, screen.max.y - 86.0),
            Pos2::new(screen.max.x - queue_w - 8.0, screen.max.y - 16.0),
        );
        p.rect_filled(bar, CornerRadius::same(18), Color32::from_black_alpha(150));
        p.image(
            self.art.id(),
            Rect::from_min_size(
                Pos2::new(bar.min.x + 14.0, bar.min.y + 13.0),
                Vec2::splat(56.0),
            ),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let pbar = Rect::from_min_max(
            Pos2::new(bar.min.x + 320.0, bar.min.y + 20.0),
            Pos2::new(bar.max.x - 380.0, bar.min.y + 26.0),
        );
        p.rect_filled(pbar, CornerRadius::same(3), Color32::from_white_alpha(28));
        let frac = (self.t / DURATION).clamp(0.0, 1.0);
        p.rect_filled(
            Rect::from_min_max(
                pbar.min,
                Pos2::new(pbar.min.x + pbar.width() * frac, pbar.max.y),
            ),
            CornerRadius::same(3),
            ACCENT,
        );
        draw_transport(
            &p,
            Pos2::new(bar.center().x - 260.0, bar.min.y + 8.0),
            160.0,
            self.playing,
        );

        if self.queue_anim > 0.003 {
            let qrect = Rect::from_min_max(
                Pos2::new(screen.max.x - queue_w, screen.min.y + 16.0),
                Pos2::new(screen.max.x - 8.0, screen.max.y - 16.0),
            );
            self.draw_queue(ctx, qrect);
        }
    }
}

fn draw_transport(p: &egui::Painter, at: Pos2, width: f32, playing: bool) {
    let y = at.y + 22.0;
    let cx = at.x + width * 0.5;
    let spots = [cx - 120.0, cx - 60.0, cx, cx + 60.0, cx + 120.0];
    let c = Color32::from_white_alpha(200);
    for (i, x) in spots.iter().enumerate() {
        match i {
            0 | 4 => {
                p.line_segment(
                    [Pos2::new(x - 8.0, y - 6.0), Pos2::new(x + 8.0, y - 6.0)],
                    Stroke::new(2.0, c),
                );
                p.line_segment(
                    [Pos2::new(x - 8.0, y + 4.0), Pos2::new(x + 8.0, y + 4.0)],
                    Stroke::new(2.0, c),
                );
            }
            1 => {
                p.line_segment(
                    [Pos2::new(x + 6.0, y - 9.0), Pos2::new(x - 4.0, y)],
                    Stroke::new(2.5, c),
                );
                p.line_segment(
                    [Pos2::new(x - 4.0, y), Pos2::new(x + 6.0, y + 9.0)],
                    Stroke::new(2.5, c),
                );
            }
            3 => {
                p.line_segment(
                    [Pos2::new(x - 6.0, y - 9.0), Pos2::new(x + 4.0, y)],
                    Stroke::new(2.5, c),
                );
                p.line_segment(
                    [Pos2::new(x + 4.0, y), Pos2::new(x - 6.0, y + 9.0)],
                    Stroke::new(2.5, c),
                );
            }
            _ => {
                if playing {
                    p.rect_filled(
                        Rect::from_min_size(Pos2::new(x - 9.0, y - 10.0), Vec2::new(6.0, 20.0)),
                        CornerRadius::same(2),
                        c,
                    );
                    p.rect_filled(
                        Rect::from_min_size(Pos2::new(x + 3.0, y - 10.0), Vec2::new(6.0, 20.0)),
                        CornerRadius::same(2),
                        c,
                    );
                } else {
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x - 7.0, y - 11.0),
                            Pos2::new(x - 7.0, y + 11.0),
                            Pos2::new(x + 11.0, y),
                        ],
                        c,
                        egui::Stroke::NONE,
                    ));
                }
            }
        }
    }
}

fn main() -> Result<(), eframe::Error> {
    let args = Args::parse();
    let renderer = if args.renderer == "wgpu" {
        eframe::Renderer::Wgpu
    } else {
        eframe::Renderer::Glow
    };
    let options = eframe::NativeOptions {
        renderer,
        glow_options: egui_glow::GlowConfiguration {
            vsync: !args.novsync,
            ..Default::default()
        },
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([args.width, args.height])
            .with_title(format!("FasTUBE spike - {}", args.renderer)),
        ..Default::default()
    };
    let label = args.renderer;
    let mode = args.mode;
    let fps = args.fps;
    let bg_fps = args.bg_fps;
    let paused = args.paused;
    let no_feather = args.no_feather;
    let thin_fonts = args.thin_fonts;
    eframe::run_native(
        "fastube-spike",
        options,
        Box::new(move |cc| {
            Ok(Box::new(SpikeApp::new(
                cc,
                &Args {
                    renderer: label,
                    mode,
                    fps,
                    bg_fps,
                    width: 0.0,
                    height: 0.0,
                    paused,
                    no_feather,
                    novsync: false,
                    thin_fonts,
                },
            )))
        }),
    )
}
