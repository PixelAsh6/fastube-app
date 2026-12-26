//! Building blocks: buttons, pills, chips, toggles, sliders, covers, cards
//! and track rows. Each takes the frame's [`Cx`], so no widget picks its own
//! colour or size, and each reports what the user did instead of acting.

use std::time::Duration;

use egui::load::SizedTexture;
use egui::{Color32, Image, Pos2, Rect, Response, Sense, TextureHandle, Ui};
use fastube_core::model::format_time;

use crate::icons::{self, Icon};
use crate::layout::size;
use crate::motion;
use crate::text;
use crate::theme::{BUTTON_HOVER, Cx, HALO, HOVER, INPUT, PRESSED, Role, SELECTED, mix};

/// Seconds a hover highlight takes.
pub const HOVER_SECS: f32 = 0.15;

/// 0 -> 1 as the pointer arrives on `response`, 1 -> 0 as it leaves.
fn hover_fade(ui: &Ui, cx: &Cx, response: &Response, salt: &'static str) -> f32 {
    motion::fade(
        ui.ctx(),
        response.id.with(salt),
        response.hovered(),
        HOVER_SECS,
        cx.reduce_motion,
    )
}

/// True while the pointer is pressed on `response`.
fn pressed(response: &Response) -> bool {
    response.is_pointer_button_down_on()
}

/// A square button with one icon. `label` is its accessible name and tooltip.
pub fn icon_button(ui: &mut Ui, cx: &Cx, icon: Icon, glyph: f32, label: &str) -> Response {
    icon_button_state(ui, cx, icon, glyph, label, false)
}

/// [`icon_button`] with an on state: a glass disc behind the glyph, drawn in
/// the accent colour.
pub fn icon_toggle(
    ui: &mut Ui,
    cx: &Cx,
    icon: Icon,
    glyph: f32,
    label: &str,
    on: bool,
) -> Response {
    icon_button_state(ui, cx, icon, glyph, label, on)
}

fn icon_button_state(
    ui: &mut Ui,
    cx: &Cx,
    icon: Icon,
    glyph: f32,
    label: &str,
    on: bool,
) -> Response {
    let pal = &cx.palette;
    let side = size::ICON_BUTTON;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), Sense::click());
    let response = response.accessible_name(label);
    let hover = hover_fade(ui, cx, &response, "halo");
    let fill = if pressed(&response) {
        pal.glass(PRESSED)
    } else if on {
        pal.glass(SELECTED)
    } else {
        pal.glass(HALO * hover)
    };
    if fill.a() > 0 {
        ui.painter().rect_filled(rect, 10, fill);
    }
    let color = if on {
        cx.lift()
    } else if response.hovered() {
        pal.text
    } else {
        pal.dim
    };
    icons::paint_at(ui, rect, icon, glyph, color);
    response.on_hover_text(label)
}

/// Fill of a pill or round button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The main action of a group: white in the dark theme.
    Primary,
    /// A secondary action on glass.
    Glass,
    /// No fill until hovered.
    Ghost,
}

fn fill_for(cx: &Cx, response: &Response, fill: Fill) -> (Color32, Color32) {
    let pal = &cx.palette;
    match fill {
        Fill::Primary => {
            let bg = if pressed(response) {
                mix(pal.primary, pal.dim, 0.25)
            } else {
                pal.primary
            };
            (bg, pal.on_primary)
        }
        Fill::Glass => {
            let alpha = if pressed(response) {
                PRESSED
            } else if response.hovered() {
                BUTTON_HOVER
            } else {
                INPUT
            };
            (pal.glass(alpha), pal.text)
        }
        Fill::Ghost => {
            let alpha = if pressed(response) {
                PRESSED
            } else if response.hovered() {
                HOVER
            } else {
                0.0
            };
            (pal.glass(alpha), pal.text)
        }
    }
}

/// A pill button, 38 points high: an optional icon and a label.
pub fn pill(ui: &mut Ui, cx: &Cx, label: &str, icon: Option<Icon>, fill: Fill) -> Response {
    let text_w = text::width(ui, Role::Button, label);
    let icon_w = if icon.is_some() { 26.0 } else { 0.0 };
    let width = (32.0 + icon_w + text_w).max(64.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, size::PILL_H), Sense::click());
    let (bg, fg) = fill_for(cx, &response, fill);
    let mid = rect.center().y;
    ui.painter().rect_filled(rect, size::PILL_H / 2.0, bg);
    let mut x = rect.left() + (rect.width() - icon_w - text_w) / 2.0;
    if let Some(icon) = icon {
        icons::paint_at(
            ui,
            Rect::from_center_size(egui::pos2(x + 9.0, mid), egui::vec2(18.0, 18.0)),
            icon,
            18.0,
            fg,
        );
        x += 26.0;
    }
    text::line_centred_on(
        ui,
        Role::Button,
        label,
        fg,
        egui::pos2(x, mid),
        rect.right() - x,
    );
    response.accessible_name(label)
}

/// Width [`pill`] needs for `label` and an optional icon.
pub fn pill_width(ui: &Ui, label: &str, icon: bool) -> f32 {
    (32.0 + if icon { 26.0 } else { 0.0 } + text::width(ui, Role::Button, label)).max(64.0)
}

/// [`pill`] drawn inside a hit area the caller placed, at any height.
pub fn pill_at(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    salt: &'static str,
    label: &str,
    icon: Option<Icon>,
    fill: Fill,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(salt), Sense::click())
        .accessible_name(label);
    let (bg, fg) = fill_for(cx, &response, fill);
    let mid = rect.center().y;
    ui.painter().rect_filled(rect, rect.height() / 2.0, bg);
    let text_w = text::width(ui, Role::Button, label);
    let icon_w = if icon.is_some() { 26.0 } else { 0.0 };
    let mut x = rect.left() + (rect.width() - icon_w - text_w) / 2.0;
    if let Some(icon) = icon {
        icons::paint_at(
            ui,
            Rect::from_center_size(egui::pos2(x + 9.0, mid), egui::vec2(16.0, 16.0)),
            icon,
            16.0,
            fg,
        );
        x += 26.0;
    }
    text::line_centred_on(
        ui,
        Role::Button,
        label,
        fg,
        egui::pos2(x, mid),
        rect.right() - x,
    );
    response.on_hover_text(label)
}

/// 0 -> 1 as the pointer arrives on `response`, 1 -> 0 as it leaves.
pub fn hover(ui: &Ui, cx: &Cx, response: &Response) -> f32 {
    hover_fade(ui, cx, response, "hover")
}

/// Width [`mode_switch`] needs for its two names.
pub fn switch_width(ui: &Ui, off: &str, on: &str) -> f32 {
    text::width(ui, Role::Chip, off).max(text::width(ui, Role::Chip, on)) + 56.0
}

/// A switch with one name that changes: `names.0` while it is off, `names.1`
/// while it is on. The knob slides and the name cross-fades as it flips.
/// Returns the new state when the user flipped it.
pub fn mode_switch(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    salt: &'static str,
    names: (&str, &str),
    is_on: bool,
    enabled: bool,
) -> Option<bool> {
    let (off, on) = names;
    let pal = cx.palette;
    let id = ui.scope_id().with(salt);
    // While it cannot be changed it is only shown: not a control at all.
    let response = if enabled {
        Some(
            ui.interact(rect, id, Sense::click())
                .accessible_name(if is_on { on } else { off }),
        )
    } else {
        None
    };
    let t = motion::fade(ui.ctx(), id, is_on, 0.20, cx.reduce_motion);
    let ink = if enabled { pal.text } else { pal.dim };
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pal.glass(INPUT));
    // The knob goes under the name, so the name stays readable while the
    // knob passes it.
    let radius = (rect.height() - 10.0) / 2.0;
    let travel = rect.width() - 10.0 - 2.0 * radius;
    let knob_x = rect.left() + 5.0 + radius + travel * t;
    ui.painter()
        .circle_filled(egui::pos2(knob_x, rect.center().y), radius, pal.primary);
    text::line_centred(
        ui,
        Role::Chip,
        off,
        ink.gamma_multiply(1.0 - t),
        rect.center(),
        rect.width(),
    );
    text::line_centred(
        ui,
        Role::Chip,
        on,
        ink.gamma_multiply(t),
        rect.center(),
        rect.width(),
    );
    response
        .is_some_and(|response| response.clicked())
        .then_some(!is_on)
}

/// A control with two named halves. Both names are always shown and a
/// highlight slides under the chosen one. Returns the half that was clicked,
/// when it is not the one shown.
pub fn segmented(
    ui: &mut Ui,
    cx: &Cx,
    rect: Rect,
    salt: &'static str,
    names: (&str, &str),
    selected: usize,
) -> Option<usize> {
    let (off, on) = names;
    let pal = cx.palette;
    let half = rect.width() / 2.0;
    let halves = [
        Rect::from_min_size(rect.min, egui::vec2(half, rect.height())),
        Rect::from_min_size(
            rect.right_top() - egui::vec2(half, 0.0),
            egui::vec2(half, rect.height()),
        ),
    ];
    // Each half is its own button, so each can be found by its name.
    let ids = [
        ui.scope_id().with(salt).with(0),
        ui.scope_id().with(salt).with(1),
    ];
    let responses = [
        ui.interact(halves[0], ids[0], Sense::click())
            .accessible_name(off),
        ui.interact(halves[1], ids[1], Sense::click())
            .accessible_name(on),
    ];
    let t = motion::fade(ui.ctx(), ids[0], selected == 1, 0.20, cx.reduce_motion);
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pal.glass(INPUT));

    // The chosen half holds the highlight; the other one lights up under
    // the pointer. A press on either deepens it.
    const INSET: f32 = 3.0;
    let radius = (rect.height() - 2.0 * INSET) / 2.0;
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + INSET + half * t, rect.top() + INSET),
        egui::vec2(half - 2.0 * INSET, rect.height() - 2.0 * INSET),
    );
    ui.painter()
        .rect_filled(thumb, radius, pal.glass(BUTTON_HOVER));
    let other = halves[1 - selected].shrink(INSET);
    let hover = hover_fade(ui, cx, &responses[1 - selected], "hover");
    if hover > 0.001 {
        let alpha = if responses[1 - selected].is_pointer_button_down_on() {
            PRESSED
        } else {
            BUTTON_HOVER
        };
        ui.painter()
            .rect_filled(other, radius, pal.glass(alpha * hover));
    }
    if responses[selected].is_pointer_button_down_on() {
        ui.painter().rect_filled(thumb, radius, pal.glass(PRESSED));
    }
    text::line_centred(
        ui,
        Role::Chip,
        off,
        mix(pal.dim, pal.text, 1.0 - t),
        halves[0].center(),
        half - 8.0,
    );
    text::line_centred(
        ui,
        Role::Chip,
        on,
        mix(pal.dim, pal.text, t),
        halves[1].center(),
        half - 8.0,
    );
    responses
        .into_iter()
        .position(|response| response.clicked())
        .filter(|&index| index != selected)
}

/// A round icon button, 38 points across.
pub fn round_button(
    ui: &mut Ui,
    cx: &Cx,
    icon: Icon,
    glyph: f32,
    label: &str,
    fill: Fill,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(size::PILL_H, size::PILL_H), Sense::click());
    let (bg, fg) = fill_for(cx, &response, fill);
    ui.painter()
        .circle_filled(rect.center(), size::PILL_H / 2.0, bg);
    icons::paint_at(ui, rect, icon, glyph, fg);
    response.accessible_name(label).on_hover_text(label)
}

/// A filter chip, 34 points high. Selected chips sit on a stronger glass.
pub fn chip(ui: &mut Ui, cx: &Cx, label: &str, selected: bool) -> Response {
    let text_w = text::width(ui, Role::Chip, label);
    let width = 28.0 + text_w;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, size::CHIP_H), Sense::click());
    let pal = &cx.palette;
    let chosen = motion::fade(ui.ctx(), response.id, selected, 0.20, cx.reduce_motion);
    let base = if pressed(&response) {
        PRESSED
    } else if response.hovered() {
        BUTTON_HOVER
    } else {
        0.0
    };
    let alpha = base + (SELECTED - base).max(0.0) * chosen;
    ui.painter()
        .rect_filled(rect, size::CHIP_H / 2.0, pal.glass(alpha));
    let color = mix(pal.dim, pal.text, chosen);
    text::line_centred(ui, Role::Chip, label, color, rect.center(), text_w);
    response.accessible_name(label)
}

/// An on/off switch, 44 x 26 points. Returns a response whose `changed()`
/// is set on the click that flips it.
pub fn toggle(ui: &mut Ui, cx: &Cx, on: bool) -> Response {
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(size::TOGGLE_W, size::TOGGLE_H), Sense::click());
    let pal = &cx.palette;
    let t = motion::fade(ui.ctx(), response.id, on, 0.20, cx.reduce_motion);
    ui.painter().rect_filled(
        rect,
        size::TOGGLE_H / 2.0,
        mix(pal.glass(INPUT), pal.primary, t),
    );
    let knob = (size::TOGGLE_H - 4.0) / 2.0;
    let travel = rect.width() - 4.0 - 2.0 * knob;
    let x = rect.left() + 2.0 + knob + travel * t;
    ui.painter().circle_filled(
        egui::pos2(x, rect.center().y),
        knob,
        mix(pal.dim, pal.on_primary, t),
    );
    if response.clicked() {
        response.mark_changed();
    }
    response
}

/// What a slider did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderOut {
    /// Position under the pointer while dragging.
    pub scrub: Option<f32>,
    /// A position to act on: a click, or a drag that just ended.
    pub commit: Option<f32>,
}

/// A thin slider, 3 points thick, growing to 5 and growing a knob while the
/// pointer is on it. `value` is 0..1. The track is drawn in the accent when
/// `on`, for instance while a track plays.
pub fn slider(ui: &mut Ui, cx: &Cx, side: egui::Vec2, value: f32, on: bool) -> SliderOut {
    let (rect, response) = ui.allocate_exact_size(side, Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    slider_on(ui, cx, rect, rect.center().y, response, value, on)
}

/// [`slider`] over a hit area the caller already owns, with the track drawn
/// at `track_y`. For the seek line on the top edge of the player bar.
pub fn slider_on(
    ui: &Ui,
    cx: &Cx,
    rect: Rect,
    track_y: f32,
    response: Response,
    value: f32,
    on: bool,
) -> SliderOut {
    let active = response.hovered() || response.dragged() || response.has_focus();
    let grow = motion::fade(ui.ctx(), response.id, active, HOVER_SECS, cx.reduce_motion);
    let at = |pos: Pos2| ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let mut out = SliderOut::default();
    if response.dragged() {
        out.scrub = response.interact_pointer_pos().map(at);
    } else if response.drag_stopped() || response.clicked() {
        out.commit = response.hover_pos().map(at);
    }
    let shown = out
        .scrub
        .or(out.commit)
        .unwrap_or_else(|| value.clamp(0.0, 1.0));

    let pal = &cx.palette;
    let mid = track_y;
    let thickness = 3.0 + 2.0 * grow;
    let track = Rect::from_min_max(
        egui::pos2(rect.left(), mid - thickness / 2.0),
        egui::pos2(rect.right(), mid + thickness / 2.0),
    );
    ui.painter()
        .rect_filled(track, thickness / 2.0, pal.glass(0.18 + 0.10 * grow));
    let reached = rect.left() + rect.width() * shown;
    ui.painter().rect_filled(
        Rect::from_min_max(track.min, egui::pos2(reached, track.bottom())),
        thickness / 2.0,
        if on { cx.lift() } else { pal.text },
    );
    if grow > 0.001 {
        ui.painter()
            .circle_filled(egui::pos2(reached, mid), 6.0 * grow, pal.text);
    }
    out
}

/// What an icon button shows: a stable id salt, the glyph, its size in
/// points, and its accessible name, which doubles as its tooltip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face<'a> {
    pub salt: &'static str,
    pub icon: Icon,
    pub glyph: f32,
    pub label: &'a str,
}

impl<'a> Face<'a> {
    pub const fn new(salt: &'static str, icon: Icon, glyph: f32, label: &'a str) -> Self {
        Self {
            salt,
            icon,
            glyph,
            label,
        }
    }
}

/// [`icon_button`] over a hit area the caller placed, with its own corner
/// radius. For the title row arrows and the window buttons.
pub fn icon_button_at(ui: &mut Ui, cx: &Cx, rect: Rect, face: Face<'_>, radius: u8) -> Response {
    let pal = &cx.palette;
    let response = ui
        .interact(rect, ui.scope_id().with(face.salt), Sense::click())
        .accessible_name(face.label);
    let hover = hover_fade(ui, cx, &response, "halo");
    let alpha = if pressed(&response) {
        PRESSED
    } else {
        BUTTON_HOVER * hover
    };
    if alpha > 0.0 {
        ui.painter().rect_filled(rect, radius, pal.glass(alpha));
    }
    let color = if response.hovered() {
        pal.text
    } else {
        pal.dim
    };
    icons::paint_at(ui, rect, face.icon, face.glyph, color);
    response.on_hover_text(face.label)
}

/// [`icon_toggle`] over a hit area the caller placed: for the shuffle and
/// repeat buttons in the player bar.
pub fn icon_toggle_at(ui: &mut Ui, cx: &Cx, rect: Rect, face: Face<'_>, on: bool) -> Response {
    let pal = &cx.palette;
    let response = ui
        .interact(rect, ui.scope_id().with(face.salt), Sense::click())
        .accessible_name(face.label);
    let hover = hover_fade(ui, cx, &response, "halo");
    let fill = if pressed(&response) {
        pal.glass(PRESSED)
    } else if on {
        pal.glass(SELECTED)
    } else {
        pal.glass(HALO * hover)
    };
    if fill.a() > 0 {
        ui.painter().rect_filled(rect, 10, fill);
    }
    let color = if on {
        cx.lift()
    } else if response.hovered() {
        pal.text
    } else {
        pal.dim
    };
    icons::paint_at(ui, rect, face.icon, face.glyph, color);
    response.on_hover_text(face.label)
}

/// The source rectangle that fills `dst` without distortion: the image is
/// scaled to cover and cropped in the middle.
fn cover_uv(dst: egui::Vec2, src: egui::Vec2) -> Rect {
    let unit = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
    if dst.x <= 0.0 || dst.y <= 0.0 || src.x <= 0.0 || src.y <= 0.0 {
        return unit;
    }
    let (dst_ar, src_ar) = (dst.x / dst.y, src.x / src.y);
    if src_ar > dst_ar {
        let w = dst_ar / src_ar;
        Rect::from_min_max(
            egui::pos2((1.0 - w) / 2.0, 0.0),
            egui::pos2((1.0 + w) / 2.0, 1.0),
        )
    } else {
        let h = src_ar / dst_ar;
        Rect::from_min_max(
            egui::pos2(0.0, (1.0 - h) / 2.0),
            egui::pos2(1.0, (1.0 + h) / 2.0),
        )
    }
}

/// Draws a cover so it fills `rect`, cropped in the middle, with corners of
/// `radius` points. Painted in place: it never moves the layout cursor, so a
/// cover never pushes the row it sits in. Without a texture it draws an
/// input-coloured block.
pub fn cover(ui: &mut Ui, cx: &Cx, rect: Rect, texture: Option<TextureHandle>, radius: u8) {
    match texture {
        Some(texture) => {
            let uv = cover_uv(rect.size(), texture.resolution_vec2());
            let sized = SizedTexture::new(texture.id(), rect.size());
            Image::from_texture(sized)
                .uv(uv)
                .corner_radius(radius)
                .paint_at(ui, rect);
        }
        None => {
            ui.painter()
                .rect_filled(rect, radius, cx.palette.glass(INPUT));
        }
    }
}

/// A round profile picture.
pub fn avatar(ui: &mut Ui, cx: &Cx, rect: Rect, texture: Option<TextureHandle>) {
    cover(ui, cx, rect, texture, (rect.width() / 2.0) as u8);
}

/// A placeholder block in the shape of content that is still loading.
pub fn skeleton(ui: &Ui, cx: &Cx, rect: Rect) {
    ui.painter()
        .rect_filled(rect, size::CARD_RADIUS, cx.palette.glass(INPUT));
}

/// A hairline between groups.
pub fn divider(ui: &Ui, cx: &Cx, x_range: egui::Rangef, y: f32) {
    ui.painter()
        .hline(x_range, y, egui::Stroke::new(1.0, cx.palette.divider()));
}

/// A link look: a rule that appears under the pointer only, so a list of
/// plain text does not read as a page of links.
fn underline(ui: &Ui, rect: Rect, hovered: bool, color: Color32) {
    if !hovered {
        return;
    }
    let y = rect.bottom() + 1.0;
    ui.painter().rect_filled(
        Rect::from_min_max(
            egui::pos2(rect.left(), y),
            egui::pos2(rect.right(), y + 1.0),
        ),
        0.5,
        color,
    );
}

/// What the user did to a card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardOut {
    /// The cover was clicked: play the playlist, album or mix.
    pub play: bool,
    /// The text was clicked: open it.
    pub open: bool,
    pub menu: bool,
}

/// Height of a card's text block below its cover: two title lines, a gap,
/// one subtitle line.
pub const CARD_TEXT_H: f32 = 57.0;

/// A grid card: a square cover with a two-line title and a one-line subtitle.
/// Hovering lays a glass pill over the whole card and raises a play button
/// on the cover. `width` is the cell width.
pub fn card(
    ui: &mut Ui,
    cx: &Cx,
    texture: Option<TextureHandle>,
    title: &str,
    subtitle: &str,
    width: f32,
) -> CardOut {
    let pal = &cx.palette;
    let cover_rect = Rect::from_min_size(ui.cursor().min, egui::vec2(width, width));
    let rect = Rect::from_min_size(cover_rect.min, egui::vec2(width, width + CARD_TEXT_H));
    let response = ui.allocate_rect(rect, Sense::click());
    let hover = hover_fade(ui, cx, &response, "hover");
    if hover > 0.001 {
        ui.painter().rect_filled(
            rect.expand2(egui::vec2(8.0, 6.0)),
            size::CARD_RADIUS,
            pal.glass(HOVER * hover),
        );
    }
    cover(ui, cx, cover_rect, texture, size::CARD_RADIUS);

    if hover > 0.001 {
        let side = 44.0;
        let center = egui::pos2(
            cover_rect.right() - 12.0 - side / 2.0,
            cover_rect.bottom() - 12.0 - side / 2.0 + 6.0 * (1.0 - hover),
        );
        ui.painter()
            .circle_filled(center, side / 2.0, pal.primary.gamma_multiply(hover));
        let glyph = Rect::from_center_size(center + egui::vec2(1.5, 0.0), egui::vec2(18.0, 18.0));
        icons::paint_at(
            ui,
            glyph,
            Icon::Play,
            18.0,
            pal.on_primary.gamma_multiply(hover),
        );
    }

    let title_rect = text::block_at(
        ui,
        Role::Title,
        title,
        pal.text,
        egui::pos2(cover_rect.left(), cover_rect.bottom() + 8.0),
        width,
        2,
    );
    text::line_at(
        ui,
        Role::Small,
        subtitle,
        pal.dim,
        egui::pos2(cover_rect.left(), title_rect.bottom() + 1.0),
        width,
    );

    let mut out = CardOut::default();
    if response.clicked() {
        let on_cover = response
            .hover_pos()
            .is_some_and(|pos| cover_rect.contains(pos));
        out.play = on_cover;
        out.open = !on_cover;
    }
    out.menu = response.secondary_clicked();
    out
}

/// One track of a list, as drawn by [`track_row`].
#[derive(Clone, PartialEq)]
pub struct Row<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: Option<&'a str>,
    pub duration: Option<Duration>,
    pub explicit: bool,
    /// The track that is loaded, playing or not.
    pub current: bool,
    pub playing: bool,
    pub cover: Option<TextureHandle>,
}

/// What the user did to a track row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowOut {
    /// Play from here: a click on the row or on its play badge.
    pub play: bool,
    /// A click on the title: open the album.
    pub album: bool,
    /// A click on the artist: open the artist page.
    pub artist: bool,
    /// A right click, or a click on the menu button.
    pub menu: bool,
}

/// A track row: index or play badge, cover, text, duration and a menu button.
///
/// A page row is 64 points with a 52 point cover. Its text is three lines:
/// the title and, under it, the artist start at the same x on the left; the
/// album has its own column on the right. Together the lines are a little
/// shorter than the cover, and the number, the duration and the menu button
/// sit on the middle line.
///
/// A `dense` row is the 56 point one of the queue: title over artist, no
/// album.
///
/// A click plays, a click on the title or the album opens the album, a click
/// on the artist opens the artist.
pub fn track_row(
    ui: &mut Ui,
    cx: &Cx,
    number: usize,
    row: &Row<'_>,
    width: f32,
    dense: bool,
) -> RowOut {
    let pal = &cx.palette;
    let (height, cover_side) = if dense {
        (size::ROW_DENSE, size::THUMB_DENSE)
    } else {
        (size::ROW, size::THUMB)
    };
    let rect = Rect::from_min_size(ui.cursor().min, egui::vec2(width, height));
    let whole = ui
        .allocate_rect(rect, Sense::click())
        .accessible_name(row.title);
    let id = whole.id;
    let hover = hover_fade(ui, cx, &whole, "hover");
    if hover > 0.001 {
        ui.painter().rect_filled(rect, 6, pal.glass(HOVER * hover));
    }

    let mut x = rect.left() + 16.0;
    let mid = rect.center().y;

    // The index, a play badge under the pointer, or bars while it plays.
    let lead = Rect::from_min_size(egui::pos2(x, mid - 11.0), egui::vec2(22.0, 22.0));
    let play = ui
        .interact(lead, id.with("play"), Sense::click())
        .accessible_name("Play");
    if row.current {
        equalizer_at(ui, cx, lead, row.playing);
    } else if whole.hovered() {
        icons::paint_at(ui, lead, Icon::Play, 15.0, pal.text);
    } else {
        text::line_centred(
            ui,
            Role::Small,
            &number.to_string(),
            pal.faint,
            lead.center(),
            22.0,
        );
    }
    x += 22.0 + 12.0;

    let cover_rect = Rect::from_center_size(
        egui::pos2(x + cover_side / 2.0, mid),
        egui::vec2(cover_side, cover_side),
    );
    cover(ui, cx, cover_rect, row.cover.clone(), size::THUMB_RADIUS);
    x += cover_side + 12.0;

    let (duration_w, menu_w) = (44.0, size::ICON_BUTTON);
    let menu_left = rect.right() - 12.0 - menu_w;
    let duration_left = menu_left - 8.0 - duration_w;
    // The album has its own column, between the text and the duration, as
    // long as the row leaves the title enough room beside it.
    let album_w = match (dense, row.album) {
        (false, Some(_)) if width >= size::ROW_ALBUM_MIN => (width * 0.22).clamp(96.0, 220.0),
        _ => 0.0,
    };
    let album_left = duration_left - 12.0 - album_w;
    let text_right = if album_w > 0.0 {
        album_left
    } else {
        duration_left
    };
    let text_w = (text_right - x).max(0.0);

    // Where the centre of each line goes, counted from the row's middle so
    // the whole stack is centred on it.
    let (title_h, small_h) = (
        text::line_height(ui, Role::Title),
        text::line_height(ui, Role::Small),
    );
    // Three lines around an album, two without one.
    let stacked = dense || album_w == 0.0;
    let lines = title_h + if stacked { 1.0 } else { 2.0 } * small_h;
    let top = mid - lines / 2.0;
    let (title_mid, album_mid, artist_mid) = if stacked {
        (top + title_h / 2.0, mid, top + title_h + small_h / 2.0)
    } else {
        (
            top + title_h / 2.0,
            top + title_h + small_h / 2.0,
            top + title_h + small_h + small_h / 2.0,
        )
    };

    // Line one: the title.
    let title_color = if row.current { cx.lift() } else { pal.text };
    let title_rect = text::line_centred_on(
        ui,
        Role::Title,
        row.title,
        title_color,
        egui::pos2(x, title_mid),
        text_w,
    );
    // On a page the title opens the album and the artist their page, each
    // underlined on hover. In the queue the whole row is one button.
    let title_hit = if dense {
        None
    } else {
        let hit = ui
            .interact(
                title_rect.expand2(egui::vec2(0.0, 3.0)),
                id.with("title"),
                Sense::click(),
            )
            .accessible_name("Album");
        underline(ui, title_rect, hit.hovered(), title_color);
        Some(hit.on_hover_cursor(egui::CursorIcon::PointingHand))
    };

    // Line two: the album, in its column.
    let mut album_clicked = false;
    if album_w > 0.0
        && let Some(album) = row.album
    {
        let shown = text::line_centred_on(
            ui,
            Role::Small,
            album,
            pal.dim,
            egui::pos2(album_left, album_mid),
            album_w,
        );
        let hit = ui
            .interact(
                shown.expand2(egui::vec2(0.0, 3.0)),
                id.with("album"),
                Sense::click(),
            )
            .accessible_name("Album");
        underline(ui, shown, hit.hovered(), pal.text);
        let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        album_clicked = hit.clicked();
    }

    // Line three: the artist, behind its badge when the track is explicit.
    let mut artist_x = x;
    if row.explicit {
        let badge = Rect::from_center_size(egui::pos2(x + 7.0, artist_mid), egui::vec2(14.0, 14.0));
        ui.painter().rect(
            badge,
            2,
            Color32::TRANSPARENT,
            egui::Stroke::new(1.0, pal.faint),
            egui::StrokeKind::Middle,
        );
        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            "E",
            egui::FontId::new(
                9.0,
                egui::FontFamily::Name(crate::theme::INTER_SEMIBOLD.into()),
            ),
            pal.dim,
        );
        artist_x += 19.0;
    }
    let artist_rect = text::line_centred_on(
        ui,
        Role::Small,
        row.artist,
        pal.dim,
        egui::pos2(artist_x, artist_mid),
        text_right - artist_x,
    );
    let artist_hit = if dense {
        None
    } else {
        let hit = ui
            .interact(
                artist_rect.expand2(egui::vec2(0.0, 3.0)),
                id.with("artist"),
                Sense::click(),
            )
            .accessible_name("Artist");
        underline(ui, artist_rect, hit.hovered(), pal.text);
        Some(hit.on_hover_cursor(egui::CursorIcon::PointingHand))
    };

    // The duration and the menu button, on the middle line.
    if let Some(duration) = row.duration {
        let label = format_time(duration);
        let w = text::width(ui, Role::Time, &label);
        let time_h = text::line_height(ui, Role::Time);
        text::line_at(
            ui,
            Role::Time,
            &label,
            pal.dim,
            egui::pos2(duration_left + duration_w - w, mid - time_h / 2.0),
            w.max(1.0),
        );
    }

    let menu_rect = Rect::from_min_size(
        egui::pos2(menu_left, mid - size::ICON_BUTTON / 2.0),
        egui::vec2(menu_w, size::ICON_BUTTON),
    );
    let menu = ui
        .interact(menu_rect, id.with("menu"), Sense::click())
        .accessible_name("More options");
    let menu_hover = hover_fade(ui, cx, &menu, "halo");
    if menu_hover > 0.001 {
        ui.painter()
            .rect_filled(menu_rect, 10, pal.glass(HALO * menu_hover));
    }
    let menu_color = if menu.hovered() { pal.text } else { pal.faint };
    icons::paint_at(ui, menu_rect, Icon::Ellipsis, 18.0, menu_color);

    RowOut {
        play: whole.clicked() || play.clicked(),
        album: title_hit.is_some_and(|hit| hit.clicked()) || album_clicked,
        artist: artist_hit.is_some_and(|hit| hit.clicked()),
        menu: whole.secondary_clicked() || menu.clicked(),
    }
}

/// Three bars in the accent colour. They move while `playing`; the caller
/// must be repainting for that.
pub fn equalizer_at(ui: &Ui, cx: &Cx, rect: Rect, playing: bool) {
    let now = ui.ctx().input(|i| i.time) as f32;
    let color = cx.lift();
    let (bar, gap) = (3.0, 2.0);
    let total = 3.0 * bar + 2.0 * gap;
    let mut x = rect.center().x - total / 2.0;
    for (speed, phase) in [(5.1, 0.0), (7.3, 1.7), (6.2, 3.1)] {
        let wave = if playing {
            0.5 + 0.5 * (now * speed + phase).sin()
        } else {
            0.45
        };
        let bars = Rect::from_center_size(
            egui::pos2(x + bar / 2.0, rect.center().y),
            egui::vec2(bar, 5.0 + 11.0 * wave),
        );
        ui.painter().rect_filled(bars, 1.5, color);
        x += bar + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_cropped_in_the_middle_to_fill_its_slot() {
        let wide_source = cover_uv(egui::vec2(100.0, 100.0), egui::vec2(200.0, 100.0));
        assert_eq!(
            wide_source,
            Rect::from_min_max(egui::pos2(0.25, 0.0), egui::pos2(0.75, 1.0))
        );

        let tall_source = cover_uv(egui::vec2(100.0, 100.0), egui::vec2(100.0, 200.0));
        assert_eq!(
            tall_source,
            Rect::from_min_max(egui::pos2(0.0, 0.25), egui::pos2(1.0, 0.75))
        );

        let same = cover_uv(egui::vec2(100.0, 100.0), egui::vec2(300.0, 300.0));
        assert_eq!(same, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)));

        assert_eq!(
            cover_uv(egui::vec2(0.0, 10.0), egui::vec2(10.0, 10.0)).width(),
            1.0
        );
        assert_eq!(
            cover_uv(egui::vec2(10.0, 10.0), egui::vec2(0.0, 0.0)).width(),
            1.0
        );
    }
}
