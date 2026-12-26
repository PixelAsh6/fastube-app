//! The fixed chrome around the content area: the title row with its notch,
//! the sidebar and the player bar.

use std::time::Duration;

use egui::{Color32, Id, Rect, ScrollArea, Sense, Shape, Ui, UiBuilder, ViewportCommand};
use fastube_core::action::{Action, Setting, SettingsPane};
use fastube_core::domain::{Card, CardKind};
use fastube_core::model::{LibraryTab, Page};
use fastube_core::queue::Repeat;

use super::shell::{Geometry, Panel, Pass, cover};
use crate::icons::{self, Icon};
use crate::layout::{BarFold, size};
use crate::motion;
use crate::text;
use crate::theme::{Cx, HOVER, INPUT, PRESSED, Role, SELECTED, mix};
use crate::widgets;

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The app mark: a super-rounded purple box with the "\ v /" glyph, as in
/// `design/logo.svg`. Three nested boxes stand in for the radial gradient.
fn logo(ui: &Ui, rect: Rect) {
    let painter = ui.painter();
    let s = rect.width() / 32.0;
    painter.rect_filled(rect, 11.5, c(0x4A1FA0));
    painter.rect_filled(rect.shrink(1.6 * s), 10.0, c(0x6D2FD6));
    painter.rect_filled(rect.shrink(3.6 * s), 8.0, c(0x9A52FF));
    let stroke = egui::Stroke::new(2.67 * s, c(0xF5F1FF));
    let (left, top, bottom) = (rect.left(), rect.top() + 6.0 * s, rect.bottom() - 6.0 * s);
    painter.line(
        vec![
            egui::pos2(left + 0.67 * s, top),
            egui::pos2(left + 9.73 * s, bottom),
        ],
        stroke,
    );
    painter.line(
        vec![
            egui::pos2(left + 31.33 * s, top),
            egui::pos2(left + 22.67 * s, bottom),
        ],
        stroke,
    );
    painter.add(Shape::convex_polygon(
        vec![
            egui::pos2(left + 4.47 * s, top),
            egui::pos2(left + 27.53 * s, top),
            egui::pos2(left + 16.0 * s, bottom),
        ],
        c(0xF5F1FF),
        egui::Stroke::NONE,
    ));
}

/// The back and forward arrows. Unavailable ones sit at 30% opacity.
fn arrow(ui: &mut Ui, cx: Cx, rect: Rect, icon: Icon, label: &'static str, enabled: bool) -> bool {
    let pal = cx.palette;
    let response = ui
        .interact(
            rect,
            Id::unique(label),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .accessible_name(label);
    let hover = motion::fade(
        ui.ctx(),
        response.id,
        response.hovered(),
        widgets::HOVER_SECS,
        cx.reduce_motion,
    );
    if hover > 0.001 {
        ui.painter().rect_filled(rect, 10, pal.glass(0.14 * hover));
    }
    let color = match (enabled, response.hovered()) {
        (false, _) => pal.text.gamma_multiply(0.30),
        (true, true) => pal.text,
        (true, false) => pal.dim,
    };
    icons::paint_at(ui, rect, icon, 20.0, color);
    enabled && response.clicked()
}

/// The search pill. Typing and focus arrive with the app wiring; for now it
/// shows the query and clears it.
fn search_field(ui: &mut Ui, p: &mut Pass, rect: Rect) {
    let cx = p.cx;
    let pal = cx.palette;
    ui.painter()
        .rect_filled(rect, size::SEARCH_H / 2.0, pal.glass(INPUT));
    icons::paint_at(
        ui,
        Rect::from_min_size(
            egui::pos2(rect.left() + 14.0, rect.center().y - 8.5),
            egui::vec2(17.0, 17.0),
        ),
        Icon::Search,
        17.0,
        pal.dim,
    );
    let clear_w = 36.0;
    let text_rect = Rect::from_min_size(
        egui::pos2(rect.left() + 40.0, rect.top()),
        egui::vec2((rect.width() - 40.0 - clear_w).max(20.0), rect.height()),
    );
    let filled = !p.model.search.text.is_empty();
    if filled {
        text::line_in(ui, Role::Body, &p.model.search.text, pal.text, text_rect);
    } else {
        text::line_in(ui, Role::Body, "Search", pal.faint, text_rect);
    }
    if filled {
        let clear = Rect::from_center_size(
            egui::pos2(rect.right() - 6.0 - clear_w / 2.0, rect.center().y),
            egui::vec2(clear_w, clear_w),
        );
        if widgets::icon_button_at(
            ui,
            &cx,
            clear,
            widgets::Face::new("search-clear", Icon::X, 14.0, "Clear search"),
            18,
        )
        .clicked()
        {
            p.actions.push(Action::TypeSearch(String::new()));
        }
    }
}

/// The account picture in the notch: as tall as the window buttons beside
/// it, and round.
const NOTCH_AVATAR: f32 = 24.0;
/// The notch's width. The picture and the divider sit close to the buttons,
/// so the notch is no wider than it needs to be.
const NOTCH_W: f32 = 4.0 + NOTCH_AVATAR + 8.0 + 1.0 + 4.0 + 3.0 * 30.0 + 2.0 * 2.0 + 2.0;

/// The notch hanging from the top edge: the account, then minimise,
/// maximise and close. 32 points high, bottom corners 14, black at 42%.
fn notch(ui: &mut Ui, p: &mut Pass, row: Rect) {
    let cx = p.cx;
    let pal = cx.palette;
    let (button_w, button_h, gap) = (30.0, 24.0, 2.0);
    let width = NOTCH_W;
    // Flush in the window's corner.
    let rect = Rect::from_min_max(
        egui::pos2(row.right() - width, row.top()),
        egui::pos2(row.right(), row.top() + size::NOTCH_H),
    );
    ui.painter().rect(
        rect,
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 14,
            se: 14,
        },
        pal.notch_fill,
        egui::Stroke::NONE,
        egui::StrokeKind::Middle,
    );
    let mid = rect.center().y;

    let avatar_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 4.0 + NOTCH_AVATAR / 2.0, mid),
        egui::vec2(NOTCH_AVATAR, NOTCH_AVATAR),
    );
    let account_hit = ui.interact(avatar_rect, Id::unique("account"), Sense::click());
    let avatar_cover = p
        .model
        .account
        .as_ref()
        .and_then(|account| account.avatar.as_ref());
    let texture = cover(&p.ctx, p.art, avatar_cover, NOTCH_AVATAR);
    widgets::avatar(ui, &cx, avatar_rect, texture);
    if account_hit.clicked() {
        p.actions
            .push(Action::OpenSettings(Some(SettingsPane::Account)));
    }
    let divider_x = avatar_rect.right() + 8.0;
    ui.painter().vline(
        divider_x,
        egui::Rangef::new(mid - 8.0, mid + 8.0),
        egui::Stroke::new(1.0, pal.glass(0.12)),
    );

    let ctx = ui.ctx().clone();
    let mut x = rect.right() - 2.0 - 3.0 * button_w - 2.0 * gap;
    let button = |ui: &mut Ui,
                  x: f32,
                  salt: &'static str,
                  icon: Icon,
                  label: &'static str,
                  close: bool|
     -> bool {
        let r = Rect::from_min_size(
            egui::pos2(x, mid - button_h / 2.0),
            egui::vec2(button_w, button_h),
        );
        let response = ui
            .interact(r, Id::unique("window").with(salt), Sense::click())
            .accessible_name(label);
        let hover = motion::fade(
            ui.ctx(),
            response.id,
            response.hovered(),
            0.10,
            cx.reduce_motion,
        );
        let down = response.is_pointer_button_down_on();
        let (fill, glyph) = if close {
            let fill = if down {
                c(0xB80F1D)
            } else {
                pal.close_hover.gamma_multiply(hover)
            };
            (
                fill,
                mix(pal.dim, pal.primary, if down { 1.0 } else { hover }),
            )
        } else {
            let alpha = if down { PRESSED } else { 0.14 * hover };
            (pal.glass(alpha), mix(pal.dim, pal.text, hover))
        };
        if fill.a() > 0 {
            ui.painter().rect_filled(r, 7, fill);
        }
        icons::paint_at(ui, r, icon, size::WINDOW_BUTTON_GLYPH, glyph);
        response.clicked()
    };
    if button(ui, x, "minimise", Icon::Minus, "Minimize", false) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    x += button_w + gap;
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let (icon, label) = if maximized {
        (Icon::Copy, "Restore")
    } else {
        (Icon::Square, "Maximize")
    };
    if button(ui, x, "maximise", icon, label, false) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    x += button_w + gap;
    if button(ui, x, "close", Icon::X, "Close", true) {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

/// The 56 point row at the top: the sidebar's own block, navigation, the
/// search pill and the notch.
pub(crate) fn title_row(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    let cx = p.cx;
    let pal = cx.palette;
    let row = ui.max_rect();
    let expanded = g.sidebar_target > size::RAIL;
    let ctx = ui.ctx().clone();
    let (can_back, can_forward) = (p.model.nav.can_back, p.model.nav.can_forward);

    // The free space of the row drags the window; a double click maximizes it.
    let drag = ui.interact(row, Id::unique("title-drag"), Sense::drag());
    if drag.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    // Left block, as wide as the sidebar.
    let burger_x = if expanded {
        row.left() + 8.0
    } else {
        row.left() + (size::RAIL - 40.0) / 2.0
    };
    let burger = Rect::from_min_size(
        egui::pos2(burger_x, row.center().y - 16.0),
        egui::vec2(40.0, 32.0),
    );
    let burger_label = if expanded {
        "Collapse sidebar"
    } else {
        "Expand sidebar"
    };
    let toggled = widgets::icon_button_at(
        ui,
        &cx,
        burger,
        widgets::Face::new("sidebar-toggle", Icon::PanelLeft, 18.0, burger_label),
        10,
    )
    .clicked();
    if toggled {
        p.actions
            .push(Action::Set(Setting::SidebarCollapsed(expanded)));
    }
    if expanded {
        logo(
            ui,
            Rect::from_min_size(
                egui::pos2(row.left() + 52.0, row.center().y - 16.0),
                egui::vec2(32.0, 32.0),
            ),
        );
        let word = Rect::from_min_size(
            egui::pos2(row.left() + 92.0, row.top()),
            egui::vec2(120.0, row.height()),
        );
        let hit = ui.interact(word, Id::unique("brand"), Sense::click());
        text::line_in(ui, Role::Brand, "FasTUBE", pal.text, word);
        if hit.clicked() {
            p.actions.push(Action::Go(Page::Home));
        }
    }

    // Navigation arrows and reload.
    let side =
        |x: f32| Rect::from_min_size(egui::pos2(x, row.center().y - 18.0), egui::vec2(36.0, 36.0));
    let mut x = row.left() + g.sidebar + 12.0;
    if arrow(ui, cx, side(x), Icon::ArrowLeft, "Back", can_back) {
        p.actions.push(Action::Back);
    }
    x += 40.0;
    if arrow(ui, cx, side(x), Icon::ArrowRight, "Forward", can_forward) {
        p.actions.push(Action::Forward);
    }
    x += 40.0;
    let reloaded = widgets::icon_button_at(
        ui,
        &cx,
        side(x),
        widgets::Face::new("reload", Icon::RotateCw, 18.0, "Reload"),
        10,
    )
    .clicked();
    if reloaded {
        p.actions.push(Action::Reload);
    }
    x += 36.0 + 6.0;

    // The search pill keeps clear of the notch, which sits in the corner.
    let notch_w = NOTCH_W;
    let notch_right = row.right();
    // An open panel writes its heading at its left edge, so the pill keeps
    // clear of that too. A panel that floats over the page is not in this
    // row at all: it writes its heading inside itself.
    let panel_left = g.window.right() - g.panel_target - 16.0;
    if let Some(heading) = p.state.panel.heading()
        && !g.panel_floats
    {
        let heading_rect = Rect::from_min_size(
            egui::pos2(g.window.right() - g.panel_target + 16.0, row.top()),
            egui::vec2(200.0, row.height()),
        );
        text::line_in(ui, Role::NavSelected, heading, pal.text, heading_rect);
    }
    let search_right = (x + size::SEARCH_MAX_W)
        .min(notch_right - notch_w - 16.0)
        .min(if g.panel_floats {
            f32::INFINITY
        } else {
            panel_left
        });
    let search = Rect::from_min_size(
        egui::pos2(x, row.center().y - size::SEARCH_H / 2.0),
        egui::vec2((search_right - x).max(80.0), size::SEARCH_H),
    );
    search_field(ui, p, search);

    notch(ui, p, row);
}

/// One sidebar navigation item. Returns true when it was clicked.
fn nav_item(
    ui: &mut Ui,
    cx: Cx,
    rect: Rect,
    icon: Icon,
    label: &'static str,
    with_text: bool,
    selected: bool,
) -> bool {
    let pal = cx.palette;
    let response = ui
        .interact(rect, Id::unique("nav").with(label), Sense::click())
        .accessible_name(label);
    let on = motion::fade(ui.ctx(), response.id, selected, 0.20, cx.reduce_motion);
    let hover = motion::fade(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        widgets::HOVER_SECS,
        cx.reduce_motion,
    );
    let alpha = SELECTED * on + HOVER * hover * (1.0 - on);
    if alpha > 0.001 {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, pal.glass(alpha));
    }
    let color = mix(pal.dim, pal.text, on.max(hover));
    let icon_size = size::NAV_ICON;
    let icon_rect = if with_text {
        Rect::from_min_size(
            egui::pos2(rect.left() + 12.0, rect.center().y - icon_size / 2.0),
            egui::vec2(icon_size, icon_size),
        )
    } else {
        Rect::from_center_size(rect.center(), egui::vec2(icon_size, icon_size))
    };
    icons::paint_at(ui, icon_rect, icon, icon_size, color);
    if with_text {
        let label_rect = Rect::from_min_max(
            egui::pos2(rect.left() + 44.0, rect.top()),
            egui::pos2(rect.right() - 8.0, rect.bottom()),
        );
        let role = if on > 0.5 {
            Role::NavSelected
        } else {
            Role::Nav
        };
        text::line_in(ui, role, label, color, label_rect);
    } else {
        response.clone().on_hover_text(label);
    }
    response.clicked()
}

/// Where the playlist row that starts at `y` sits: the full item width when
/// the sidebar is expanded, centred in the rail when it is collapsed.
fn playlist_row_rect(area: Rect, pad: f32, item_w: f32, y: f32, expanded: bool) -> Rect {
    if expanded {
        Rect::from_min_size(
            egui::pos2(area.left() + pad, y),
            egui::vec2(item_w, size::SIDEBAR_ROW),
        )
    } else {
        Rect::from_center_size(
            egui::pos2(
                area.left() + pad + item_w / 2.0,
                y + size::SIDEBAR_ROW / 2.0,
            ),
            egui::vec2(size::RAIL, size::SIDEBAR_ROW),
        )
    }
}

/// One playlist row of the sidebar, drawn in `row`.
fn playlist_row(ui: &mut Ui, p: &mut Pass, row: Rect, playlist_index: usize, expanded: bool) {
    let cx = p.cx;
    let pal = cx.palette;
    let playlist = &p.model.library_playlists[playlist_index];
    ui.push_id(&playlist.id, |ui| {
        let cover_rect = if expanded {
            Rect::from_min_size(
                egui::pos2(row.left() + 8.0, row.center().y - 18.0),
                egui::vec2(36.0, 36.0),
            )
        } else {
            Rect::from_center_size(row.center(), egui::vec2(36.0, 36.0))
        };
        let open = ui.interact(row, ui.scope_id().with("open"), Sense::click());
        let hover = motion::fade(
            ui.ctx(),
            open.id,
            open.hovered(),
            widgets::HOVER_SECS,
            cx.reduce_motion,
        );
        if expanded && hover > 0.001 {
            ui.painter().rect_filled(row, 10, pal.glass(HOVER * hover));
        }
        let play = ui.interact(cover_rect, ui.scope_id().with("play"), Sense::click());
        let texture = cover(&p.ctx, p.art, playlist.cover.as_ref(), 36.0);
        widgets::cover(ui, &cx, cover_rect, texture, size::THUMB_RADIUS);
        if play.hovered() {
            ui.painter().rect_filled(
                cover_rect,
                size::THUMB_RADIUS,
                Color32::from_black_alpha(90),
            );
            icons::paint_at(ui, cover_rect, Icon::Play, 14.0, pal.text);
        }
        if expanded {
            let title_rect = Rect::from_min_max(
                egui::pos2(cover_rect.right() + 10.0, row.top()),
                egui::pos2(row.right() - 8.0, row.bottom()),
            );
            let shown = text::line_in(
                ui,
                Role::SidebarItem,
                &playlist.title,
                mix(pal.dim, pal.text, hover),
                title_rect,
            );
            if hover > 0.001 {
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        egui::pos2(shown.left(), shown.bottom() + 1.0),
                        egui::pos2(shown.right(), shown.bottom() + 2.0),
                    ),
                    0.5,
                    pal.text.gamma_multiply(hover),
                );
            }
        }
        let _ = open
            .clone()
            .on_hover_text(&playlist.title)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if play.clicked() {
            p.actions.push(Action::PlayCard {
                card: Card {
                    id: playlist.id.clone(),
                    kind: CardKind::Playlist,
                    title: playlist.title.clone(),
                    subtitle: String::new(),
                    cover: playlist.cover.clone(),
                    explicit: false,
                },
                shuffle: false,
            });
        }
        if open.clicked() {
            p.actions.push(Action::Go(Page::Collection {
                id: playlist.id.clone(),
            }));
        }
    });
}

/// The sidebar: navigation, then the playlist list. Collapsed it is a 64
/// point rail of icons. Settings is reached from the account picture in the
/// title row, so the sidebar carries no footer.
pub(crate) fn sidebar(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    let area = ui.max_rect();
    let expanded = g.sidebar_target > size::RAIL;
    // Content is laid out at the target width and clipped while the panel
    // animates, so nothing reflows or shifts sideways.
    let full = Rect::from_min_max(
        area.min,
        egui::pos2(area.left() + g.sidebar_target, area.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new().id_salt("sidebar-body").max_rect(full),
        |ui| sidebar_body(ui, p, expanded),
    );
}

fn sidebar_body(ui: &mut Ui, p: &mut Pass, expanded: bool) {
    let cx = p.cx;
    let pal = cx.palette;
    let area = ui.max_rect();
    let pad = 14.0;
    let item_w = area.width() - 2.0 * pad;
    let (home, explore, library) = match &p.model.nav.page {
        Some(Page::Home) => (true, false, false),
        Some(Page::Explore) => (false, true, false),
        Some(Page::Library(_)) => (false, false, true),
        _ => (false, false, false),
    };
    let count = p.model.library_playlists.len();
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

    let mut y = area.top() + 10.0;
    let nav = [
        (Icon::House, "Home", Page::Home, home),
        (Icon::Compass, "Explore", Page::Explore, explore),
        (
            Icon::Library,
            "Library",
            Page::Library(LibraryTab::Playlists),
            library,
        ),
    ];
    for (icon, label, target, selected) in nav {
        let rect = if expanded {
            Rect::from_min_size(
                egui::pos2(area.left() + pad, y),
                egui::vec2(item_w, size::NAV_ITEM),
            )
        } else {
            Rect::from_center_size(
                egui::pos2(area.left() + pad + item_w / 2.0, y + size::NAV_ITEM / 2.0),
                egui::vec2(size::NAV_ITEM, size::NAV_ITEM),
            )
        };
        if nav_item(ui, cx, rect, icon, label, expanded, selected) {
            p.actions.push(Action::Go(target));
        }
        y += size::NAV_ITEM;
    }
    y += 12.0;
    widgets::divider(
        ui,
        &cx,
        egui::Rangef::new(area.left() + pad, area.right() - pad),
        y,
    );
    y += 17.0;

    let list = Rect::from_min_max(
        egui::pos2(area.left(), y),
        egui::pos2(area.right(), area.bottom() - 6.0),
    );
    ui.scope_builder(
        UiBuilder::new().id_salt("sidebar-list").max_rect(list),
        |ui| {
            ScrollArea::vertical()
                .id_salt("sidebar-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    text::scrolling(ui);
                    let mut y = ui.max_rect().top();
                    if expanded {
                        text::line_in(
                            ui,
                            Role::Eyebrow,
                            "PLAYLISTS",
                            pal.faint,
                            Rect::from_min_size(
                                egui::pos2(ui.max_rect().left() + pad, y),
                                egui::vec2(item_w, 28.0),
                            ),
                        );
                        y += 28.0;
                    } else {
                        y += 6.0;
                    }
                    for index in 0..count {
                        playlist_row(
                            ui,
                            p,
                            playlist_row_rect(area, pad, item_w, y, expanded),
                            index,
                            expanded,
                        );
                        y += size::SIDEBAR_ROW;
                    }
                });
        },
    );
}

/// The play disc: white in the dark theme, with the pause or play glyph.
fn play_disc(ui: &mut Ui, cx: Cx, center: egui::Pos2, diameter: f32, playing: bool) -> bool {
    let pal = cx.palette;
    let rect = Rect::from_center_size(center, egui::vec2(diameter, diameter));
    let response = ui
        .interact(rect, Id::unique("play-disc"), Sense::click())
        .accessible_name(if playing { "Pause" } else { "Play" });
    let hover = motion::fade(
        ui.ctx(),
        response.id,
        response.hovered(),
        widgets::HOVER_SECS,
        cx.reduce_motion,
    );
    let toward = if response.is_pointer_button_down_on() {
        0.25
    } else {
        0.08 * hover
    };
    ui.painter()
        .circle_filled(center, diameter / 2.0, mix(pal.primary, pal.dim, toward));
    let (icon, shift) = if playing {
        (Icon::Pause, 0.0)
    } else {
        (Icon::Play, 1.5)
    };
    let glyph = Rect::from_center_size(center + egui::vec2(shift, 0.0), egui::vec2(18.0, 18.0));
    icons::paint_at(ui, glyph, icon, 18.0, pal.on_primary);
    response.clicked()
}

/// One icon button of the transport. `on` makes it a toggle with the accent
/// colour, for shuffle and repeat.
fn transport(ui: &mut Ui, cx: Cx, rect: Rect, face: widgets::Face<'_>, on: Option<bool>) -> bool {
    match on {
        Some(on) => widgets::icon_toggle_at(ui, &cx, rect, face, on).clicked(),
        None => widgets::icon_button_at(ui, &cx, rect, face, 10).clicked(),
    }
}

/// The state dot under shuffle and repeat.
fn state_dot(ui: &Ui, cx: Cx, rect: Rect, on: bool) {
    if on {
        ui.painter().circle_filled(
            egui::pos2(rect.center().x, rect.bottom() - 3.0),
            2.0,
            cx.lift(),
        );
    }
}

fn time_label(ui: &Ui, cx: Cx, rect: Rect, seconds: f64, align_right: bool) {
    let label = fastube_core::model::format_time(Duration::from_secs_f64(seconds.max(0.0)));
    let w = text::width(ui, Role::Time, &label);
    let x = if align_right {
        rect.right() - w
    } else {
        rect.left()
    };
    text::line_in(
        ui,
        Role::Time,
        &label,
        cx.palette.dim,
        Rect::from_min_size(
            egui::pos2(x, rect.top()),
            egui::vec2(w.max(1.0), rect.height()),
        ),
    );
}

/// The 86 point bar docked at the bottom: the seek line on its top edge, the
/// track on the left, the transport centred on the window, volume and view
/// buttons on the right. Controls fold away as the window narrows, in the
/// order [`BarFold`] records.
pub(crate) fn player_bar(ui: &mut Ui, p: &mut Pass, g: &Geometry) {
    let cx = p.cx;
    let pal = cx.palette;
    let bar = ui.max_rect();
    ui.painter()
        .rect_filled(bar, 0.0, pal.bg.gamma_multiply(0.96));
    let player = &p.model.player;
    let Some(track) = player.current.as_ref() else {
        return;
    };
    let fold = BarFold::at(g.window.width());
    let mid = bar.center().y;

    // Seek line on the top edge: 3 points thick, 5 with a knob under the pointer.
    let hit = Rect::from_min_size(bar.min, egui::vec2(bar.width(), 16.0));
    let response = ui.interact(hit, Id::unique("seek"), Sense::click_and_drag());
    let seek = widgets::slider_on(
        ui,
        &cx,
        hit,
        bar.top() + 1.5,
        response,
        player.progress(),
        true,
    );
    let length = player.duration.as_secs_f64();
    if let Some(at) = seek.commit
        && length > 0.0
    {
        p.actions.push(Action::SeekTo(Duration::from_secs_f64(
            f64::from(at) * length,
        )));
    }

    // Art on the left.
    let art = Rect::from_min_size(
        egui::pos2(bar.left() + 12.0, mid - 30.0),
        egui::vec2(60.0, 60.0),
    );
    let texture = cover(&p.ctx, p.art, track.cover.as_ref(), 60.0);
    widgets::cover(ui, &cx, art, texture, size::THUMB_RADIUS);

    // Transport, centred on the whole window.
    let (gap, disc) = (10.0, size::PLAY_DISC);
    let steps = [
        fold.time.then_some(44.0),
        fold.shuffle_repeat.then_some(36.0),
        Some(40.0),
        Some(disc),
        Some(40.0),
        fold.shuffle_repeat.then_some(36.0),
        fold.time.then_some(44.0),
    ];
    let shown: usize = steps.iter().flatten().count();
    let cluster: f32 = steps.iter().flatten().sum();
    let cluster = cluster + gap * (shown.saturating_sub(1)) as f32;
    let centre_left = g.window.center().x - cluster / 2.0;
    let side = |x: f32, w: f32| Rect::from_min_size(egui::pos2(x, mid - 18.0), egui::vec2(w, 36.0));

    // Title over artist, left of the transport.
    let extras_w = if fold.extras { 3.0 * 38.0 } else { 0.0 };
    let text_left = art.right() + 12.0;
    let text_right = (centre_left - 16.0 - extras_w).max(text_left + 60.0);
    let title_rect = Rect::from_min_max(
        egui::pos2(text_left, mid - 21.0),
        egui::pos2(text_right, mid),
    );
    let byline_rect = Rect::from_min_max(
        egui::pos2(text_left, mid),
        egui::pos2(text_right, mid + 21.0),
    );
    let album_id = track.album.as_ref().and_then(|album| album.id.clone());
    let artist_id = track.artists.iter().find_map(|artist| artist.id.clone());
    let artists = track.artist_names();
    let title_hit = ui.interact(title_rect, Id::unique("bar-title"), Sense::click());
    text::line_in(ui, Role::PlayerTitle, &track.title, pal.text, title_rect);
    let byline_hit = ui.interact(byline_rect, Id::unique("bar-artist"), Sense::click());
    text::line_in(ui, Role::Byline, &artists, pal.dim, byline_rect);
    if title_hit.clicked()
        && let Some(id) = album_id
    {
        p.actions.push(Action::Go(Page::Collection { id }));
    }
    if byline_hit.clicked()
        && let Some(id) = artist_id
    {
        p.actions.push(Action::Go(Page::Artist { id }));
    }
    let extras = [
        (Icon::CirclePlus, "Add to playlist", "bar-add"),
        (Icon::ThumbsDown, "Dislike", "bar-dislike"),
        (Icon::Ellipsis, "More", "bar-menu"),
    ];
    let mut ex = text_right + 8.0;
    for (icon, label, salt) in extras {
        if fold.extras {
            let clicked = widgets::icon_button_at(
                ui,
                &cx,
                Rect::from_min_size(egui::pos2(ex, mid - 18.0), egui::vec2(36.0, 36.0)),
                widgets::Face::new(salt, icon, 18.0, label),
                10,
            )
            .clicked();
            // Wired with the song menu in milestone M3: the picker, dislike
            // and the menu all need state this bar does not own yet.
            let _ = clicked;
        }
        ex += 38.0;
    }

    // Right cluster, laid out from the right edge.
    let mut x = bar.right() - 10.0 - 36.0;
    let fullscreen = widgets::icon_button_at(
        ui,
        &cx,
        side(x, 36.0),
        widgets::Face::new("fullscreen", Icon::Maximize, 18.0, "Fullscreen"),
        10,
    )
    .clicked();
    if fullscreen {
        p.actions.push(Action::ToggleFullscreen);
    }
    x -= 38.0;
    if fold.queue {
        let clicked = transport(
            ui,
            cx,
            side(x, 36.0),
            widgets::Face::new("queue", Icon::ListMusic, 18.0, "Queue"),
            Some(p.state.panel == Panel::Queue),
        );
        if clicked {
            p.actions.push(Action::ToggleQueue);
        }
        x -= 38.0;
    }
    if fold.lyrics {
        let clicked = transport(
            ui,
            cx,
            side(x, 36.0),
            widgets::Face::new("lyrics", Icon::MicVocal, 18.0, "Lyrics"),
            Some(p.state.panel == Panel::Lyrics),
        );
        if clicked {
            p.actions.push(Action::ToggleLyrics);
        }
        x -= 38.0;
    }
    let devices = transport(
        ui,
        cx,
        side(x, 36.0),
        widgets::Face::new("devices", Icon::Speaker, 18.0, "Devices"),
        Some(p.state.devices_open),
    );
    if devices {
        p.actions.push(Action::ToggleDevices);
    }
    x -= 38.0;
    let percent = format!("{}%", (player.volume * 100.0).round() as u32);
    let percent_rect =
        Rect::from_min_size(egui::pos2(x - 36.0, mid - 18.0), egui::vec2(36.0, 36.0));
    let percent_w = text::width(ui, Role::Time, &percent);
    text::line_in(
        ui,
        Role::Time,
        &percent,
        pal.dim,
        Rect::from_min_size(
            egui::pos2(percent_rect.right() - percent_w, mid - 18.0),
            egui::vec2(percent_w.max(1.0), 36.0),
        ),
    );
    x -= 36.0 + 6.0;
    if fold.volume_slider {
        let slider_rect =
            Rect::from_min_size(egui::pos2(x - 90.0, mid - 10.0), egui::vec2(90.0, 20.0));
        let response = ui.interact(slider_rect, Id::unique("volume"), Sense::click_and_drag());
        let out = widgets::slider_on(ui, &cx, slider_rect, mid, response, player.volume, false);
        if let Some(volume) = out.scrub.or(out.commit) {
            p.actions.push(Action::SetVolume(volume));
        }
        x -= 90.0 + 6.0;
    }
    let volume_icon = if player.muted || player.volume <= 0.001 {
        Icon::VolumeX
    } else if player.volume < 0.5 {
        Icon::Volume1
    } else {
        Icon::Volume2
    };
    let muted = widgets::icon_button_at(
        ui,
        &cx,
        side(x - 36.0, 36.0),
        widgets::Face::new("mute", volume_icon, 18.0, "Mute"),
        10,
    )
    .clicked();
    if muted {
        p.actions.push(Action::ToggleMute);
    }

    // The transport itself.
    let mut tx = centre_left;
    if fold.time {
        time_label(ui, cx, side(tx, 44.0), player.position.as_secs_f64(), true);
        tx += 44.0 + gap;
    }
    if fold.shuffle_repeat {
        let clicked = transport(
            ui,
            cx,
            side(tx, 36.0),
            widgets::Face::new("shuffle", Icon::Shuffle, 18.0, "Shuffle"),
            Some(player.shuffle),
        );
        if clicked {
            p.actions.push(Action::ToggleShuffle);
        }
        state_dot(ui, cx, side(tx, 36.0), player.shuffle);
        tx += 36.0 + gap;
    }
    let previous = widgets::icon_button_at(
        ui,
        &cx,
        side(tx, 40.0),
        widgets::Face::new("previous", Icon::SkipBack, 22.0, "Previous"),
        10,
    )
    .clicked();
    if previous {
        p.actions.push(Action::Previous);
    }
    tx += 40.0 + gap;
    if play_disc(
        ui,
        cx,
        egui::pos2(tx + disc / 2.0, mid),
        disc,
        player.playing,
    ) {
        p.actions.push(Action::TogglePlay);
    }
    tx += disc + gap;
    let next = widgets::icon_button_at(
        ui,
        &cx,
        side(tx, 40.0),
        widgets::Face::new("next", Icon::SkipForward, 22.0, "Next"),
        10,
    )
    .clicked();
    if next {
        p.actions.push(Action::Next);
    }
    tx += 40.0 + gap;
    if fold.shuffle_repeat {
        let repeat_rect = side(tx, 36.0);
        let clicked = transport(
            ui,
            cx,
            repeat_rect,
            widgets::Face::new("repeat", Icon::Repeat, 18.0, "Repeat"),
            Some(player.repeat != Repeat::Off),
        );
        if clicked {
            p.actions.push(Action::CycleRepeat);
        }
        state_dot(ui, cx, repeat_rect, player.repeat != Repeat::Off);
        if player.repeat == Repeat::One {
            ui.painter().text(
                egui::pos2(repeat_rect.right() - 6.0, repeat_rect.bottom() - 4.0),
                egui::Align2::RIGHT_BOTTOM,
                "1",
                egui::FontId::new(9.0, egui::FontFamily::Name(crate::theme::INTER_BOLD.into())),
                cx.lift(),
            );
        }
        tx += 36.0 + gap;
    }
    if fold.time {
        time_label(ui, cx, side(tx, 44.0), length, false);
    }
}
