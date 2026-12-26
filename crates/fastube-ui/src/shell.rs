//! The browse-mode shell. Each frame paints, in this order: the background
//! gradient, the title row, the player bar, the sidebar, the right panel,
//! then the content area the caller fills in.

use egui::{
    CentralPanel, Color32, Frame, Id, Rect, ScrollArea, Sense, Shape, TextureHandle, Ui, UiBuilder,
    ViewportCommand,
};
use fastube_core::action::{Action, SettingsPane};
use fastube_core::domain::{Card, Cover, Lyrics, Track};
use fastube_core::model::{LyricsStatus, Model};

use crate::art::{Accent, ArtCache};
use crate::layout::{self, size};
use crate::motion;
use crate::text;
use crate::theme::{Cx, IDLE_TINT, Role, mix, palette, parse_hex};
use crate::widgets;

/// Which panel is docked on the right, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    None,
    Queue,
    Lyrics,
}

impl Panel {
    /// Opening a panel that is already open closes it.
    pub fn toggle(self, wanted: Panel) -> Panel {
        if self == wanted { Panel::None } else { wanted }
    }

    pub(crate) fn heading(self) -> Option<&'static str> {
        match self {
            Panel::None => None,
            Panel::Queue => Some("Queue"),
            Panel::Lyrics => Some("Lyrics"),
        }
    }
}

/// Which half of the devices popover is shown while a jam is running or
/// being joined. With no jam the popover has one continuous column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DevicesTab {
    #[default]
    Devices,
    Listen,
}

/// What a context menu is about.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    Track(Track),
    Card(Card),
}

/// The context menu that is open: what it is about, and the point it was
/// asked at.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub target: MenuTarget,
    pub at: egui::Pos2,
}

/// A step that must be confirmed before it happens.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    /// The label of the button that goes ahead.
    pub go: &'static str,
    /// What that button does.
    pub action: Action,
}

/// The dialog that is open, if any.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    /// Pick a playlist for these tracks. Creating one is offered in the
    /// same dialog.
    AddToPlaylist {
        tracks: Vec<Track>,
    },
    Confirm(Box<Confirm>),
}

/// What the UI remembers between frames and the app never needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiState {
    pub panel: Panel,
    pub devices_open: bool,
    pub devices_tab: DevicesTab,
    /// The jam room's QR code is shown over the whole window.
    pub jam_qr: bool,
    pub settings: Option<SettingsPane>,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    /// The fullscreen view replaces the title row, the sidebar and the bar.
    pub fullscreen: bool,
}

/// Where everything sits this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub window: Rect,
    /// Sidebar width as drawn (it animates toward `sidebar_target`).
    pub sidebar: f32,
    pub sidebar_target: f32,
    /// Right panel width as drawn (it animates toward `panel_target`).
    pub panel: f32,
    pub panel_target: f32,
    /// The window is too narrow for the panel to sit beside the page, so it
    /// floats over the page's right side instead.
    pub panel_floats: bool,
    pub bar_h: f32,
    /// The content area between the chrome.
    pub content: Rect,
}

impl Geometry {
    /// True while a width is still moving, so the window keeps repainting.
    fn moving(&self) -> bool {
        (self.sidebar - self.sidebar_target).abs() > 0.01
            || (self.panel - self.panel_target).abs() > 0.01
    }
}

/// Everything one frame of drawing shares.
pub struct Pass<'a> {
    pub ctx: egui::Context,
    pub cx: Cx,
    /// Colour the background gradient starts from.
    pub tint: Color32,
    pub art: &'a mut ArtCache,
    pub actions: &'a mut Vec<Action>,
    pub model: &'a Model,
    /// The UI's own state. A screen changes it straight away: something a
    /// click opened is drawn later in the same frame.
    pub state: &'a mut UiState,
}

/// The texture for a cover drawn `px` points wide, or its procedural
/// stand-in. A free function so callers can hold a borrow of the model while
/// they draw.
pub fn cover(
    ctx: &egui::Context,
    art: &mut ArtCache,
    cover: Option<&Cover>,
    px: f32,
) -> Option<TextureHandle> {
    let cover = cover?;
    art.cover(&cover.url, px)
        .or_else(|| art.placeholder(ctx, &cover.url))
}

/// Owns the UI's state and draws the shell. Create one per window.
pub struct Shell {
    pub state: UiState,
    pub art: ArtCache,
    pub accent: Accent,
    actions: Vec<Action>,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    pub fn new() -> Self {
        Self {
            state: UiState::default(),
            art: ArtCache::default(),
            accent: Accent::new(palette(Default::default()).accent_idle),
            actions: Vec::new(),
        }
    }

    /// Draws one frame into `root` and returns what the user asked for.
    /// `content` fills the content area.
    pub fn draw(
        &mut self,
        root: &mut Ui,
        model: &Model,
        content: &mut dyn FnMut(&mut Ui, &mut Pass<'_>, &Geometry),
    ) -> Vec<Action> {
        let ctx = root.ctx().clone();
        self.art.begin_frame();
        let prefs = &model.prefs;
        let now = ctx.input(|i| i.time);

        // The accent follows the cover that plays; the gradient follows the
        // accent, or the brand tint while nothing plays.
        let playing_cover = model.player.current.as_ref().and_then(|t| t.cover.as_ref());
        let target = playing_cover
            .and_then(|c| self.art.accent(&c.url))
            .unwrap_or(palette(prefs.theme).accent_idle);
        self.accent.retarget(target, now);
        let accent = self.accent.current(now, model.perf.reduce_motion);
        let tint = if playing_cover.is_some() {
            accent
        } else {
            prefs
                .accent_tint
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(IDLE_TINT)
        };

        let mut actions = std::mem::take(&mut self.actions);
        actions.extend(shortcuts(&ctx, &mut self.state, model));
        {
            let cx = Cx::new(prefs.theme, accent, model.perf.reduce_motion);
            let geometry = frame_geometry(&ctx, root.max_rect(), &self.state, model);
            let mut pass = Pass {
                ctx: ctx.clone(),
                cx,
                tint,
                art: &mut self.art,
                actions: &mut actions,
                model,
                state: &mut self.state,
            };
            if pass.state.fullscreen {
                // The fullscreen view is a frame of its own: no title row,
                // no sidebar and no player bar.
                crate::fullscreen::draw(root, &mut pass, &geometry);
            } else {
                background(root, &pass, &geometry);

                egui::Panel::top("title-row")
                    .exact_size(size::TITLE_H)
                    .frame(Frame::NONE)
                    .show(root, |ui| {
                        crate::chrome::title_row(ui, &mut pass, &geometry)
                    });

                if geometry.bar_h > 0.0 {
                    egui::Panel::bottom("player-bar")
                        .exact_size(geometry.bar_h)
                        .frame(Frame::NONE)
                        .show(root, |ui| {
                            crate::chrome::player_bar(ui, &mut pass, &geometry)
                        });
                }

                egui::Panel::left("sidebar")
                    .exact_size(geometry.sidebar)
                    .frame(Frame::NONE)
                    .show(root, |ui| crate::chrome::sidebar(ui, &mut pass, &geometry));

                if geometry.panel > 0.5 {
                    // The content is laid out at its final width and only clipped
                    // by the panel as it grows: it never reflows.
                    let full = Rect::from_min_max(
                        egui::pos2(
                            geometry.window.right() - geometry.panel_target,
                            geometry.window.top() + size::TITLE_H,
                        ),
                        egui::pos2(
                            geometry.window.right(),
                            geometry.window.bottom() - geometry.bar_h,
                        ),
                    );
                    let floats = geometry.panel_floats;
                    if floats {
                        // Over the page, under the title row: the page keeps
                        // its whole width underneath.
                        egui::Area::new(Id::unique("right-panel"))
                            .order(egui::Order::Middle)
                            .fixed_pos(full.min)
                            .show(&ctx, |ui| {
                                ui.set_width(full.width());
                                ui.set_height(full.height());
                                ui.painter().add(
                                    egui::Frame::NONE
                                        .fill(pass.cx.palette.zone_fill())
                                        .corner_radius(0)
                                        .shadow(egui::epaint::Shadow {
                                            offset: [-6, 0],
                                            blur: 20,
                                            spread: 0,
                                            color: Color32::from_black_alpha(90),
                                        })
                                        .paint(full),
                                );
                                ui.scope_builder(
                                    UiBuilder::new().id_salt("panel-content").max_rect(full),
                                    |ui| right_panel(ui, &mut pass, floats),
                                );
                            });
                    } else {
                        egui::Panel::right("right-panel")
                            .exact_size(geometry.panel)
                            .frame(Frame::NONE)
                            .show(root, |ui| {
                                ui.scope_builder(
                                    UiBuilder::new().id_salt("panel-content").max_rect(full),
                                    |ui| right_panel(ui, &mut pass, floats),
                                );
                            });
                    }
                }

                CentralPanel::no_frame().show(root, |ui| content(ui, &mut pass, &geometry));

                if pass.state.devices_open {
                    crate::devices::popover(root, &mut pass, &geometry);
                }
                if pass.state.jam_qr {
                    crate::devices::jam_qr(root, &mut pass, &geometry);
                }
            }

            // Over everything else, innermost last.
            if pass.state.menu.is_some() {
                crate::menus::draw(root, &mut pass, &geometry);
            }
            if pass.state.dialog.is_some() {
                crate::dialogs::draw(root, &mut pass, &geometry);
            }
            if pass.state.settings.is_some() {
                crate::settings::draw(root, &mut pass, &geometry);
            }
            crate::toasts::draw(root, &mut pass, &geometry);

            resize_borders(root, geometry.window);
            if self.accent.animating() || geometry.moving() {
                ctx.request_repaint();
            }
        }
        actions
    }
}

/// Keys that work anywhere, as long as no text field has the cursor. Space
/// plays and pauses. Ctrl with the left and right arrows goes to the
/// previous or the next track; Ctrl with the up and down arrows steps the
/// volume. Q and L switch the right panel (the other key swaps panels), D
/// opens the devices popover and F the fullscreen view. Escape closes what
/// is open, innermost first.
fn shortcuts(ctx: &egui::Context, state: &mut UiState, model: &Model) -> Vec<Action> {
    let mut out = Vec::new();
    if ctx.memory(|memory| memory.focused().is_some()) {
        return out;
    }
    let pressed = |key: egui::Key| ctx.input(|i| i.key_pressed(key));
    if pressed(egui::Key::Escape) {
        if state.menu.is_some() {
            state.menu = None;
        } else if state.dialog.is_some() {
            state.dialog = None;
        } else if state.fullscreen {
            state.fullscreen = false;
        } else if state.jam_qr {
            out.push(Action::HideJamQr);
        } else if state.devices_open || state.settings.is_some() {
            out.push(Action::CloseOverlay);
        } else if state.panel != Panel::None {
            out.push(Action::ClosePanel);
        }
        return out;
    }
    // The QR view, a settings sheet and a dialog keep the other keys out.
    if state.jam_qr || state.settings.is_some() || state.dialog.is_some() {
        return out;
    }
    if pressed(egui::Key::Q) {
        out.push(Action::ToggleQueue);
    }
    if pressed(egui::Key::L) {
        out.push(Action::ToggleLyrics);
    }
    if pressed(egui::Key::D) {
        out.push(Action::ToggleDevices);
    }
    if pressed(egui::Key::F) {
        out.push(Action::ToggleFullscreen);
    }
    if pressed(egui::Key::Space) {
        out.push(Action::TogglePlay);
    }
    if ctx.input(|i| i.modifiers.ctrl) {
        const STEP: f32 = 0.05;
        let volume = model.player.volume;
        if pressed(egui::Key::ArrowLeft) {
            out.push(Action::Previous);
        }
        if pressed(egui::Key::ArrowRight) {
            out.push(Action::Next);
        }
        if pressed(egui::Key::ArrowUp) {
            out.push(Action::SetVolume((volume + STEP).min(1.0)));
        }
        if pressed(egui::Key::ArrowDown) {
            out.push(Action::SetVolume((volume - STEP).max(0.0)));
        }
    }
    out
}

fn frame_geometry(ctx: &egui::Context, window: Rect, state: &UiState, model: &Model) -> Geometry {
    let prefs = &model.prefs;
    let reduce = model.perf.reduce_motion;
    let sidebar_target = layout::sidebar_width(!prefs.sidebar_collapsed, prefs.sidebar_width);
    let sidebar = motion::value(
        ctx,
        Id::unique("sidebar-width"),
        sidebar_target,
        0.28,
        motion::smoothstep,
        reduce,
    );
    let floats = layout::panel_floats(window.width());
    // Beside the page, a panel never leaves the page less than 420 points;
    // floating, it only has to stay narrower than the page.
    let (min, max) = if floats {
        (size::QUEUE_MIN, size::QUEUE_MAX)
    } else {
        (
            size::QUEUE_MIN,
            (window.width() - sidebar_target - 420.0).clamp(size::QUEUE_MIN, size::QUEUE_MAX),
        )
    };
    let panel_target = match state.panel {
        Panel::None => 0.0,
        _ => prefs.queue_width.clamp(min, max),
    };
    let panel = motion::value(
        ctx,
        Id::unique("panel-width"),
        panel_target,
        0.25,
        motion::smoothstep,
        reduce,
    );
    let bar_h = if model.player.current.is_some() || prefs.show_idle_bar {
        size::BAR_H
    } else {
        0.0
    };

    let content = Rect::from_min_max(
        egui::pos2(window.left() + sidebar, window.top() + size::TITLE_H),
        egui::pos2(
            window.right() - if floats { 0.0 } else { panel },
            window.bottom() - bar_h,
        ),
    );
    Geometry {
        window,
        sidebar,
        sidebar_target,
        panel,
        panel_target,
        panel_floats: floats,
        bar_h,
        content,
    }
}

/// The shared background: one smooth gradient from the tint at the top to
/// the background colour, then the washes that darken the side zones.
fn background(root: &Ui, pass: &Pass, geometry: &Geometry) {
    let pal = &pass.cx.palette;
    let above_bar = Rect::from_min_max(
        geometry.window.min,
        egui::pos2(
            geometry.window.right(),
            geometry.window.bottom() - geometry.bar_h,
        ),
    );
    let mut mesh = egui::Mesh::default();
    const SEGMENTS: usize = 16;
    for step in 0..=SEGMENTS {
        let t = step as f32 / SEGMENTS as f32;
        let y = above_bar.top() + above_bar.height() * t;
        let color = mix(pass.tint, pal.bg, motion::smoothstep(t));
        mesh.colored_vertex(egui::pos2(above_bar.left(), y), color);
        mesh.colored_vertex(egui::pos2(above_bar.right(), y), color);
        if step > 0 {
            let a = (step as u32 - 1) * 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 3, a + 2);
        }
    }
    root.painter().add(Shape::mesh(mesh));

    // The sidebar zone includes its block of the title row, so the two read
    // as one surface. Same for the right panel.
    let zones_top = geometry.window.top();
    root.painter().rect_filled(
        Rect::from_min_max(
            egui::pos2(geometry.window.left(), zones_top),
            egui::pos2(
                geometry.window.left() + geometry.sidebar,
                above_bar.bottom(),
            ),
        ),
        0,
        pal.zone(),
    );
    // A floating panel has no block in the title row: it starts under it.
    let panel_top = if geometry.panel_floats {
        geometry.window.top() + size::TITLE_H
    } else {
        zones_top
    };
    if geometry.panel > 0.5 {
        root.painter().rect_filled(
            Rect::from_min_max(
                egui::pos2(geometry.window.right() - geometry.panel, panel_top),
                egui::pos2(geometry.window.right(), above_bar.bottom()),
            ),
            0,
            pal.zone(),
        );
    }
}

/// The queue or lyrics panel. Drawn inside a child laid out at the panel's
/// final width. A panel that floats over the page has no room in the title
/// row for its heading, so it writes the heading inside itself.
fn right_panel(ui: &mut Ui, p: &mut Pass, floats: bool) {
    match p.state.panel {
        Panel::Queue => queue_panel(ui, p, floats),
        Panel::Lyrics => lyrics_panel(ui, p, floats),
        Panel::None => {}
    }
}

/// The heading a floating panel writes at its own top edge. Returns the
/// height it takes.
fn panel_heading(ui: &Ui, cx: &Cx, area: Rect, label: &str) -> f32 {
    const HEADER_H: f32 = 52.0;
    text::line_in(
        ui,
        Role::NavSelected,
        label,
        cx.palette.text,
        Rect::from_min_size(
            egui::pos2(area.left() + 16.0, area.top()),
            egui::vec2(area.width() - 140.0, HEADER_H),
        ),
    );
    HEADER_H
}

/// Up next, as one continuous list: the current track, then the queue.
fn queue_panel(ui: &mut Ui, p: &mut Pass, floats: bool) {
    let cx = p.cx;
    let pal = cx.palette;
    let area = ui.max_rect();
    let width = area.width() - 4.0;
    let has_rows = p.model.player.current.is_some() || !p.model.queue.upcoming.is_empty();

    let header = if floats {
        panel_heading(ui, &cx, area, "Queue")
    } else {
        0.0
    };
    let clear = Rect::from_min_size(
        egui::pos2(
            area.right() - 12.0 - 60.0,
            area.top() + (header - 36.0).max(10.0),
        ),
        egui::vec2(60.0, 36.0),
    );
    let response = ui
        .interact(clear, Id::unique("queue-clear"), Sense::click())
        .accessible_name("Clear queue");
    let hover = motion::fade(
        ui.ctx(),
        response.id,
        response.hovered(),
        widgets::HOVER_SECS,
        cx.reduce_motion,
    );
    if hover > 0.001 {
        ui.painter().rect_filled(clear, 10, pal.glass(0.14 * hover));
    }
    text::line_in(
        ui,
        Role::Body,
        "Clear",
        mix(pal.dim, pal.text, hover),
        clear,
    );
    let clicked = response.clicked();
    if clicked && has_rows {
        p.actions.push(Action::ClearQueue);
    }

    let list = Rect::from_min_max(egui::pos2(area.left(), clear.bottom() + 8.0), area.max);
    ui.scope_builder(
        UiBuilder::new().id_salt("queue-list").max_rect(list),
        |ui| {
            ScrollArea::vertical()
                .id_salt("queue-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    text::scrolling(ui);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    if !has_rows {
                        let (left, top) = (ui.max_rect().left() + 28.0, ui.max_rect().top());
                        text::line_in(
                            ui,
                            Role::Body,
                            "Nothing up next",
                            pal.dim,
                            Rect::from_min_size(
                                egui::pos2(left, top + 24.0),
                                egui::vec2(width - 44.0, 24.0),
                            ),
                        );
                        text::line_in(
                            ui,
                            Role::Small,
                            "Play a song or a playlist to fill it.",
                            pal.faint,
                            Rect::from_min_size(
                                egui::pos2(left, top + 52.0),
                                egui::vec2(width - 44.0, 20.0),
                            ),
                        );
                        return;
                    }
                    let playing = p.model.player.playing;
                    if let Some(track) = p.model.player.current.as_ref() {
                        let artists = track.artist_names();
                        let texture = cover(&p.ctx, p.art, track.cover.as_ref(), 40.0);
                        let out = widgets::track_row(
                            ui,
                            &cx,
                            0,
                            &widgets::Row {
                                title: &track.title,
                                artist: &artists,
                                album: None,
                                duration: track.duration,
                                explicit: track.explicit,
                                current: true,
                                playing,
                                cover: texture,
                            },
                            width,
                            true,
                        );
                        if out.play {
                            p.actions.push(Action::TogglePlay);
                        }
                    }
                    let count = p.model.queue.upcoming.len();
                    for index in 0..count {
                        let track = &p.model.queue.upcoming[index];
                        ui.push_id(&track.id, |ui| {
                            let artists = track.artist_names();
                            let texture = cover(&p.ctx, p.art, track.cover.as_ref(), 40.0);
                            let out = widgets::track_row(
                                ui,
                                &cx,
                                index + 1,
                                &widgets::Row {
                                    title: &track.title,
                                    artist: &artists,
                                    album: None,
                                    duration: track.duration,
                                    explicit: track.explicit,
                                    current: false,
                                    playing: false,
                                    cover: texture,
                                },
                                width,
                                true,
                            );
                            if out.play {
                                p.actions.push(Action::JumpTo(index));
                            }
                        });
                    }
                });
        },
    );
}

/// Lyrics, left-aligned: the active line larger and bright, the others
/// fading with distance. Click-to-seek and the sweep arrive in milestone M4.
fn lyrics_panel(ui: &mut Ui, p: &mut Pass, floats: bool) {
    let cx = p.cx;
    let pal = cx.palette;
    let header = if floats {
        panel_heading(ui, &cx, ui.max_rect(), "Lyrics")
    } else {
        0.0
    };
    ui.add_space(header);
    let width = ui.max_rect().width();
    let state = &p.model.lyrics;
    let position = p.model.player.position.saturating_add(state.offset);
    let column = width - 48.0;
    ScrollArea::vertical()
        .id_salt("lyrics-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            text::scrolling(ui);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            let left = ui.max_rect().left() + 24.0;
            let mut y = ui.max_rect().top() + 24.0;
            match state.lyrics.as_ref() {
                Some(Lyrics::Synced(lines)) => {
                    let active = lines.iter().rposition(|line| line.start <= position);
                    for (index, line) in lines.iter().enumerate() {
                        let is_active = Some(index) == active;
                        let (role, color, gap) = if is_active {
                            (Role::LyricsActive, pal.text, 14.0)
                        } else {
                            (Role::LyricsBase, pal.dim, 10.0)
                        };
                        let shown = text::block_at(
                            ui,
                            role,
                            &line.text,
                            color,
                            egui::pos2(left, y),
                            column,
                            3,
                        );
                        y = shown.bottom() + gap;
                    }
                }
                Some(Lyrics::Plain(texts)) => {
                    for line in texts {
                        let shown = text::block_at(
                            ui,
                            Role::LyricsBase,
                            line,
                            pal.dim,
                            egui::pos2(left, y),
                            column,
                            3,
                        );
                        y = shown.bottom() + 12.0;
                    }
                }
                None => match state.status {
                    // Blank while loading: no status strings.
                    LyricsStatus::Idle | LyricsStatus::Loading | LyricsStatus::Ready => {}
                    LyricsStatus::NotFound => {
                        text::line_at(
                            ui,
                            Role::Body,
                            "No lyrics found",
                            pal.dim,
                            egui::pos2(left, y),
                            column,
                        );
                    }
                },
            }
        });
}

/// Strips along the window edges that resize it, 5 points wide and 14 at
/// the corners. Registered after everything else so they sit on top.
fn resize_borders(root: &mut Ui, window: Rect) {
    use egui::ResizeDirection as Dir;
    let (b, c) = (size::RESIZE_BORDER, size::RESIZE_CORNER);
    let (l, r, t, btm) = (window.left(), window.right(), window.top(), window.bottom());
    let strips = [
        (
            Rect::from_min_max(window.min, egui::pos2(r, t + b)),
            Dir::North,
            egui::CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(egui::pos2(l, btm - b), window.max),
            Dir::South,
            egui::CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(window.min, egui::pos2(l + b, btm)),
            Dir::West,
            egui::CursorIcon::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(egui::pos2(r - b, t), window.max),
            Dir::East,
            egui::CursorIcon::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(window.min, egui::pos2(l + c, t + c)),
            Dir::NorthWest,
            egui::CursorIcon::ResizeNwSe,
        ),
        (
            Rect::from_min_max(egui::pos2(r - c, t), egui::pos2(r, t + c)),
            Dir::NorthEast,
            egui::CursorIcon::ResizeNeSw,
        ),
        (
            Rect::from_min_max(egui::pos2(l, btm - c), egui::pos2(l + c, btm)),
            Dir::SouthWest,
            egui::CursorIcon::ResizeNeSw,
        ),
        (
            Rect::from_min_max(egui::pos2(r - c, btm - c), window.max),
            Dir::SouthEast,
            egui::CursorIcon::ResizeNwSe,
        ),
    ];
    // A fresh child over the whole window: by now the root's own rect has
    // shrunk to the content area.
    let whole = root.new_child(UiBuilder::new().id_salt("window-resize").max_rect(window));
    let ctx = whole.ctx().clone();
    for (index, (rect, direction, cursor)) in strips.into_iter().enumerate() {
        let response = whole.interact(rect, Id::unique("window-resize").with(index), Sense::drag());
        let response = response.on_hover_cursor(cursor);
        if response.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
    let used = whole.min_rect();
    root.advance_cursor_after_rect(used);
}
