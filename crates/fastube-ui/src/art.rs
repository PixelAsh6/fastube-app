//! Cover art: textures in size buckets under a byte budget, procedural
//! covers for anything not fetched yet, and the accent colour sampled from a
//! cover.
//!
//! The cache never downloads anything. It queues [`ArtRequest`]s for the app
//! to fetch and takes the decoded images back with [`ArtCache::store`].

use std::collections::HashMap;

use egui::{Color32, ColorImage, TextureHandle, TextureOptions};
use fastube_core::domain::{COVER_BUCKETS, bucket_for, sized_url};

use crate::motion::smoothstep;
use crate::theme::mix;

/// Ceiling for cover textures: 48 MB.
pub const TEXTURE_BUDGET: usize = 48 * 1024 * 1024;

/// One cover the app should download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtRequest {
    /// Url to fetch, already rewritten to the bucket's size.
    pub url: String,
    /// The cover it belongs to (the unsized url from the model).
    pub key: String,
    pub bucket: usize,
}

struct Entry {
    texture: TextureHandle,
    bytes: usize,
    /// Frame the texture was last drawn in.
    used: u64,
}

#[derive(Default)]
struct Sizes {
    /// Sorted by bucket.
    sizes: Vec<(usize, Entry)>,
}

/// Cover textures, keyed by cover url and size bucket, evicted least recently
/// used first once they pass the byte budget.
pub struct ArtCache {
    covers: HashMap<String, Sizes>,
    placeholders: HashMap<String, TextureHandle>,
    /// Accent colour per cover, sampled when the image first arrives.
    accents: HashMap<String, Option<Color32>>,
    pending: Vec<ArtRequest>,
    requests: Vec<ArtRequest>,
    bytes: usize,
    budget: usize,
    tick: u64,
}

fn bucket_index(bucket: u32) -> usize {
    COVER_BUCKETS
        .iter()
        .position(|b| *b == bucket)
        .unwrap_or(COVER_BUCKETS.len() - 1)
}

impl Default for ArtCache {
    fn default() -> Self {
        Self::new(TEXTURE_BUDGET)
    }
}

impl ArtCache {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            covers: HashMap::new(),
            placeholders: HashMap::new(),
            accents: HashMap::new(),
            pending: Vec::new(),
            requests: Vec::new(),
            bytes: 0,
            budget: budget_bytes,
            tick: 0,
        }
    }

    /// Call once per frame before any lookup, so "used this frame" is exact.
    pub fn begin_frame(&mut self) {
        self.tick += 1;
    }

    /// The texture for a cover drawn `px` points wide. A size already cached
    /// shows while the right size is on its way; `None` means nothing is
    /// cached and the caller should draw a placeholder.
    pub fn cover(&mut self, key: &str, px: f32) -> Option<TextureHandle> {
        if key.is_empty() {
            return None;
        }
        let bucket = bucket_index(bucket_for(px));
        // The right size, else the smallest larger one, else the largest smaller one.
        let (exact, found) = self
            .covers
            .get_mut(key)
            .map(|sizes| {
                let exact = sizes.sizes.iter().any(|(b, _)| *b == bucket);
                let at = sizes
                    .sizes
                    .iter()
                    .position(|(b, _)| *b >= bucket)
                    .or_else(|| sizes.sizes.iter().rposition(|(b, _)| *b < bucket));
                let found = at.map(|at| {
                    let entry = &mut sizes.sizes[at].1;
                    entry.used = self.tick;
                    entry.texture.clone()
                });
                (exact, found)
            })
            .unwrap_or((false, None));
        if !exact {
            self.request(key, bucket);
        } else if self.bytes > self.budget {
            self.trim();
        }
        found
    }

    /// Queues a download for `bucket` unless it is cached or already on its way.
    fn request(&mut self, key: &str, bucket: usize) {
        let cached = self
            .covers
            .get(key)
            .is_some_and(|s| s.sizes.iter().any(|(b, _)| *b == bucket));
        if cached {
            return;
        }
        let url = sized_url(key, COVER_BUCKETS[bucket]).into_owned();
        if self.pending.iter().any(|r| r.url == url) {
            return;
        }
        let request = ArtRequest {
            url,
            key: key.to_owned(),
            bucket,
        };
        self.pending.push(request.clone());
        self.requests.push(request);
    }

    /// The downloads queued since the last call. The app fetches each one
    /// and answers with [`ArtCache::store`] or [`ArtCache::fail`].
    pub fn take_requests(&mut self) -> Vec<ArtRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Hands over a decoded cover for a request.
    pub fn store(&mut self, ctx: &egui::Context, request: &ArtRequest, image: ColorImage) {
        self.forget_pending(&request.url);
        let accent = accent_of(&image);
        let texture = ctx.load_texture(request.url.clone(), image, TextureOptions::LINEAR);
        let bytes = texture.byte_size();
        self.accents.entry(request.key.clone()).or_insert(accent);
        let sizes = self.covers.entry(request.key.clone()).or_default();
        sizes.sizes.retain(|(b, _)| *b != request.bucket);
        sizes.sizes.push((
            request.bucket,
            Entry {
                texture,
                bytes,
                used: self.tick,
            },
        ));
        sizes.sizes.sort_by_key(|(b, _)| *b);
        self.bytes += bytes;
        self.trim();
    }

    /// The download failed; the cover may be requested again later.
    pub fn fail(&mut self, request: &ArtRequest) {
        self.forget_pending(&request.url);
    }

    fn forget_pending(&mut self, url: &str) {
        if let Some(at) = self.pending.iter().position(|r| r.url == url) {
            self.pending.swap_remove(at);
        }
    }

    /// Evicts least recently used textures until the cache fits its budget.
    /// Textures drawn this frame are never evicted.
    fn trim(&mut self) {
        while self.bytes > self.budget {
            let oldest = self
                .covers
                .values()
                .flat_map(|sizes| sizes.sizes.iter())
                .filter(|(_, entry)| entry.used < self.tick)
                .map(|(_, entry)| entry.used)
                .min();
            let Some(oldest) = oldest else {
                break;
            };
            let mut freed = 0;
            for sizes in self.covers.values_mut() {
                if let Some(at) = sizes.sizes.iter().position(|(_, e)| e.used == oldest) {
                    let (_, entry) = sizes.sizes.remove(at);
                    freed += entry.bytes;
                    break;
                }
            }
            self.bytes = self.bytes.saturating_sub(freed);
            if freed == 0 {
                break;
            }
        }
        self.covers.retain(|_, sizes| !sizes.sizes.is_empty());
    }

    /// Bytes held by cover textures right now.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// A procedural stand-in for a cover that has not arrived. Deterministic
    /// per url, so it does not flicker between frames.
    pub fn placeholder(&mut self, ctx: &egui::Context, key: &str) -> Option<TextureHandle> {
        if key.is_empty() {
            return None;
        }
        if let Some(texture) = self.placeholders.get(key) {
            return Some(texture.clone());
        }
        let image = procedural(key, 96);
        self.accents
            .entry(key.to_owned())
            .or_insert_with(|| accent_of(&image));
        let texture = ctx.load_texture(format!("placeholder:{key}"), image, TextureOptions::LINEAR);
        self.placeholders.insert(key.to_owned(), texture.clone());
        Some(texture)
    }

    /// The accent colour sampled from a cover once it is cached.
    pub fn accent(&self, key: &str) -> Option<Color32> {
        self.accents.get(key).copied().flatten()
    }

    /// Drops every texture. Used by "Clear art cache".
    pub fn clear(&mut self) {
        self.covers.clear();
        self.placeholders.clear();
        self.accents.clear();
        self.bytes = 0;
    }
}

fn hash(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color32 {
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let hp = hue.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = lightness - c / 2.0;
    let channel = |v: f32| ((v + m) * 255.0 + 0.5) as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

/// A two-tone diagonal gradient with a soft light in one corner.
pub fn procedural(key: &str, side: usize) -> ColorImage {
    let hue = f64::from((hash(key) % 360) as u32);
    let from = hsl(hue as f32, 0.52, 0.56);
    let to = hsl(hue as f32 + 42.0, 0.58, 0.26);
    let span = 2.0 * (side.max(2) - 1) as f32;
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let t = (x + y) as f32 / span;
            let dx = x as f32 / (side - 1) as f32;
            let dy = y as f32 / (side - 1) as f32;
            let light =
                (1.0 - (dx * dx + dy * dy).sqrt() * std::f32::consts::SQRT_2).powi(2) * 0.16;
            pixels.push(mix(mix(from, to, t), Color32::WHITE, light));
        }
    }
    ColorImage::new([side, side], pixels)
}

/// Relative luminance-ish luma on the 0..255 scale.
pub fn luma(color: Color32) -> f32 {
    (f32::from(color.r()) * 299.0 + f32::from(color.g()) * 587.0 + f32::from(color.b()) * 114.0)
        / 1000.0
}

/// The accent colour of a cover: the average of its dominant hue, lifted to
/// luma 90 so text on the dark background stays readable. `None` for covers
/// with no colour in them.
pub fn accent_of(image: &ColorImage) -> Option<Color32> {
    const BINS: usize = 12;
    let mut weight = [0.0f32; BINS];
    let mut count = [0usize; BINS];
    let mut sum = [[0.0f32; 3]; BINS];
    let pixels = image.pixels();
    let step = (pixels.len() / 4096).max(1);
    for color in (0..pixels.len()).step_by(step) {
        let color = pixels[color];
        let (r, g, b) = (
            f32::from(color.r()),
            f32::from(color.g()),
            f32::from(color.b()),
        );
        let max = r.max(g.max(b));
        let min = r.min(g.min(b));
        let spread = max - min;
        if max < 40.0 || spread <= 0.0 || spread / max < 0.25 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        } * 60.0;
        let bin = (hue / 360.0 * BINS as f32) as usize % BINS;
        weight[bin] += spread / max;
        count[bin] += 1;
        sum[bin][0] += r;
        sum[bin][1] += g;
        sum[bin][2] += b;
    }
    let best = (0..BINS).max_by(|a, b| weight[*a].total_cmp(&weight[*b]))?;
    if count[best] == 0 {
        return None;
    }
    let n = count[best] as f32;
    let mut accent = Color32::from_rgb(
        (sum[best][0] / n + 0.5) as u8,
        (sum[best][1] / n + 0.5) as u8,
        (sum[best][2] / n + 0.5) as u8,
    );
    let l = luma(accent);
    if l < 90.0 {
        accent = mix(accent, Color32::WHITE, (90.0 - l) / (255.0 - l));
    }
    Some(accent)
}

/// The accent colour on screen. It eases to a new cover's colour over 1.2 s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accent {
    shown: Color32,
    to: Color32,
    /// When the move started and where from; `None` when settled.
    start: Option<(f64, Color32)>,
}

/// Seconds the accent takes to move to a new cover.
pub const ACCENT_SECS: f64 = 1.2;

impl Accent {
    pub const fn new(idle: Color32) -> Self {
        Self {
            shown: idle,
            to: idle,
            start: None,
        }
    }

    /// Points the accent at a new colour. Same colour: nothing happens.
    pub fn retarget(&mut self, to: Color32, now: f64) {
        if to != self.to {
            self.start = Some((now, self.shown));
            self.to = to;
        }
    }

    /// The colour to draw this frame.
    pub fn current(&mut self, now: f64, reduce_motion: bool) -> Color32 {
        if let Some((start, from)) = self.start {
            let t = (now - start) / ACCENT_SECS;
            if reduce_motion || t >= 1.0 {
                self.shown = self.to;
                self.start = None;
            } else {
                let shown = mix(from, self.to, smoothstep(t as f32));
                // Settle as soon as the colour stops changing, or the window
                // would repaint for nothing until `t` reaches exactly 1.
                if shown == self.to {
                    self.shown = self.to;
                    self.start = None;
                } else {
                    self.shown = shown;
                }
            }
        }
        self.shown
    }

    /// True while the colour is still moving, so the window keeps repainting.
    pub fn animating(&self) -> bool {
        self.start.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(rgb: u32) -> ColorImage {
        ColorImage::filled(
            [64, 64],
            Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
        )
    }

    #[test]
    fn accent_keeps_the_hue_and_reaches_luma_90() {
        let accent = accent_of(&solid(0x801818)).expect("red is colourful");
        assert!(accent.r() > accent.g() && accent.r() > accent.b());
        assert!((88.0..=92.0).contains(&luma(accent)), "{}", luma(accent));

        let bright = accent_of(&solid(0x20B040)).expect("green is colourful");
        assert_eq!(bright, Color32::from_rgb(0x20, 0xB0, 0x40));
    }

    #[test]
    fn grey_covers_have_no_accent() {
        assert_eq!(accent_of(&solid(0x808080)), None);
        assert_eq!(accent_of(&solid(0x101010)), None);
    }

    #[test]
    fn accent_eases_and_lands_exactly() {
        let mut accent = Accent::new(Color32::from_gray(0));
        let target = Color32::from_gray(100);
        accent.retarget(target, 10.0);
        assert!(accent.animating());
        let halfway = accent.current(10.6, false);
        assert_eq!(halfway, Color32::from_gray(50));
        assert_eq!(accent.current(11.2, false), target);
        assert!(!accent.animating());
        accent.retarget(Color32::WHITE, 20.0);
        assert_eq!(accent.current(20.0, true), Color32::WHITE);
    }

    #[test]
    fn procedural_covers_are_stable_per_key_and_differ_between_keys() {
        let a = procedural("cover-a", 8);
        let b = procedural("cover-b", 8);
        assert_eq!(procedural("cover-a", 8).pixels(), a.pixels());
        assert_ne!(a.pixels(), b.pixels());
        assert!(accent_of(&a).is_some());
    }

    #[test]
    fn cache_requests_each_size_once_and_evicts_the_least_recently_used() {
        let ctx = egui::Context::default();
        let key = "https://img.example/a=w544-h544-l90-rj";
        let mut cache = ArtCache::default();

        cache.begin_frame();
        assert!(cache.cover(key, 40.0).is_none());
        assert!(cache.cover(key, 40.0).is_none());
        let requests = cache.take_requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].url.contains("=w60-h60"));
        assert!(cache.take_requests().is_empty());

        cache.store(
            &ctx,
            &requests[0],
            ColorImage::filled([60, 60], Color32::WHITE),
        );
        let small = cache.cover(key, 40.0).expect("stored").resolution_vec2();
        assert_eq!(small, egui::vec2(60.0, 60.0));
        assert!(cache.take_requests().is_empty());

        // A bigger size shows the small one while the big one is requested.
        let shown = cache.cover(key, 400.0).map(|t| t.resolution_vec2());
        assert_eq!(shown, Some(egui::vec2(60.0, 60.0)));
        let bigger = cache.take_requests();
        assert_eq!(bigger.len(), 1);
        assert!(bigger[0].url.contains("=w544-h544"));
        cache.store(
            &ctx,
            &bigger[0],
            ColorImage::filled([544, 544], Color32::WHITE),
        );
        let big = cache.cover(key, 400.0).map(|t| t.resolution_vec2());
        assert_eq!(big, Some(egui::vec2(544.0, 544.0)));
        assert!(cache.take_requests().is_empty());
        assert_eq!(cache.bytes(), 60 * 60 * 4 + 544 * 544 * 4);

        // A failed download may be requested again.
        cache.begin_frame();
        assert!(cache.cover("https://img.example/b", 40.0).is_none());
        let request = cache.take_requests().pop().expect("queued");
        cache.fail(&request);
        cache.begin_frame();
        assert!(cache.cover("https://img.example/b", 40.0).is_none());
        assert_eq!(cache.take_requests().len(), 1);
    }

    #[test]
    fn cache_fits_its_budget_by_dropping_the_least_recently_used() {
        let ctx = egui::Context::default();
        // Room for two 60 px textures (14,400 bytes each).
        let mut cache = ArtCache::new(30_000);
        for key in ["a", "b", "c"] {
            cache.begin_frame();
            assert!(cache.cover(key, 40.0).is_none());
            let request = cache.take_requests().pop().expect("queued");
            cache.store(&ctx, &request, ColorImage::filled([60, 60], Color32::WHITE));
        }
        // Storing the third one runs over the budget, and "a" is the least
        // recently used, so it goes right away.
        assert_eq!(cache.bytes(), 28_800);

        cache.begin_frame();
        assert!(cache.cover("c", 40.0).is_some());
        assert!(cache.cover("b", 40.0).is_some());
        assert!(cache.cover("a", 40.0).is_none());
        assert_eq!(cache.take_requests().len(), 1);
    }
}
