//! Home: the shelves in server order.

use egui::{Rect, ScrollArea, Ui, UiBuilder};
use fastube_core::action::Action;
use fastube_core::domain::{Card, CardKind, MediaItem, ShelfKind, Track};
use fastube_core::model::Page;

use crate::art::ArtCache;
use crate::icons::Icon;
use crate::layout::{self, size};
use crate::shell::{Geometry, Pass, cover};
use crate::text;
use crate::theme::{Cx, Role};
use crate::widgets::{self, Face};

/// Home: the shelves in server order.
pub fn home(ui: &mut Ui, p: &mut Pass, _g: &Geometry) {
    ScrollArea::vertical()
        .id_salt("page-home")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            text::scrolling(ui);
            // The one width every cell on this page is sized from, and the x
            // it starts at (layout rule 2). Both come from the scroll area
            // itself, so the sidebar's width and a visible scrollbar are
            // already accounted for.
            let width = ui.available_width() - size::CONTENT_LEFT;
            let left = ui.cursor().left() + size::CONTENT_LEFT;
            ui.add_space(size::CONTENT_TOP);
            let count = p.model.home.data().map_or(0, Vec::len);
            for index in 0..count {
                shelf(ui, p, left, width, index);
                ui.add_space(28.0);
            }
            ui.add_space(size::CONTENT_BOTTOM);
        });
}

/// The page a card's text opens, if it opens one.
pub(super) fn card_page(card: &Card) -> Option<Page> {
    match card.kind {
        CardKind::Artist => Some(Page::Artist {
            id: card.id.clone(),
        }),
        kind if kind.is_collection() => Some(Page::Collection {
            id: card.id.clone(),
        }),
        _ => None,
    }
}

pub(super) fn item_page(item: &MediaItem) -> Option<Page> {
    match item {
        MediaItem::Card(card) => card_page(card),
        MediaItem::Track(track) => {
            let id = track.album.as_ref()?.id.clone()?;
            Some(Page::Collection { id })
        }
    }
}

/// One grid card, cover on top of two title lines and a subtitle.
pub(super) fn grid_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    art: &mut ArtCache,
    cx: Cx,
    item: &MediaItem,
    width: f32,
) -> widgets::CardOut {
    let (card, track) = match item {
        MediaItem::Card(card) => (Some(card), None),
        MediaItem::Track(track) => (None, Some(track)),
    };
    let title = match (card, track) {
        (Some(card), _) => card.title.as_str(),
        (_, Some(track)) => track.title.as_str(),
        _ => "",
    };
    // A song shown as a card carries its artists as the subtitle.
    let artists;
    let subtitle = match (card, track) {
        (Some(card), _) => card.subtitle.as_str(),
        (_, Some(track)) => {
            artists = track.artist_names();
            artists.as_str()
        }
        _ => "",
    };
    let cover_ref = card
        .and_then(|card| card.cover.as_ref())
        .or_else(|| track.and_then(|track| track.cover.as_ref()));
    let texture = cover(ctx, art, cover_ref, width);
    widgets::card(ui, &cx, texture, title, subtitle, width)
}

/// One shelf: heading with its arrows, then cards, chips or song rows.
pub(super) fn shelf(ui: &mut Ui, p: &mut Pass, left: f32, width: f32, index: usize) {
    let cx = p.cx;
    let pal = cx.palette;
    let Some(shelf) = p.model.home.data().and_then(|shelves| shelves.get(index)) else {
        return;
    };
    let right = left + width;
    let top = ui.cursor().top();

    text::line_in(
        ui,
        Role::Heading,
        &shelf.title,
        pal.text,
        Rect::from_min_size(egui::pos2(left, top), egui::vec2(width - 96.0, 30.0)),
    );
    let arrows = [
        (
            right - 74.0,
            Face::new("shelf-back", Icon::ChevronLeft, 16.0, "Scroll back"),
        ),
        (
            right - 36.0,
            Face::new("shelf-forward", Icon::ChevronRight, 16.0, "Scroll forward"),
        ),
    ];
    // Every shelf has the same pair, so the buttons need the shelf in their
    // IDs.
    ui.push_id(index, |ui| {
        for (x, face) in arrows {
            widgets::icon_button_at(
                ui,
                &cx,
                Rect::from_min_size(egui::pos2(x, top - 4.0), egui::vec2(36.0, 36.0)),
                face,
                18,
            );
        }
    });
    ui.add_space(40.0);

    let count = shelf.items.len();
    match shelf.kind {
        ShelfKind::Grid | ShelfKind::VideoCards => {
            let cols = layout::grid(width, size::CARD, size::CARD_GAP).max(1);
            ui.push_id(index, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(size::CARD_GAP, 0.0);
                    ui.add_space(size::CONTENT_LEFT);
                    for item in shelf.items.iter().take(count.min(cols)) {
                        let key = match item {
                            MediaItem::Card(card) => card.id.as_str(),
                            MediaItem::Track(track) => track.id.as_str(),
                        };
                        ui.push_id(key, |ui| {
                            let out = grid_card(ui, &p.ctx, p.art, cx, item, size::CARD);
                            if out.play {
                                match item {
                                    MediaItem::Card(card) => p.actions.push(Action::PlayCard {
                                        card: card.clone(),
                                        shuffle: false,
                                    }),
                                    MediaItem::Track(track) => p.actions.push(Action::Play {
                                        tracks: vec![track.clone()],
                                        start: 0,
                                    }),
                                }
                            }
                            if out.open
                                && let Some(page) = item_page(item)
                            {
                                p.actions.push(Action::Go(page));
                            }
                        });
                    }
                });
            });
        }
        ShelfKind::Chips => {
            // Chips wrap onto a second row and stop there, whatever the
            // window width: the page never scrolls sideways.
            ui.push_id(index, |ui| {
                ui.scope_builder(
                    UiBuilder::new()
                        .id_salt("chips")
                        .max_rect(Rect::from_min_size(
                            egui::pos2(ui.cursor().left(), ui.cursor().top()),
                            egui::vec2(ui.available_width(), 2.0 * size::CHIP_H + 8.0),
                        ))
                        .layout(
                            egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                        ),
                    |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.add_space(size::CONTENT_LEFT);
                        let top = ui.cursor().top();
                        for item in &shelf.items {
                            if ui.cursor().top() > top + size::CHIP_H {
                                break;
                            }
                            if let MediaItem::Card(card) = item {
                                widgets::chip(ui, &cx, &card.title, false);
                            }
                        }
                    },
                );
            });
        }
        _ => {
            let shown = count.min(5);
            ui.push_id(index, |ui| {
                for (row, item) in shelf.items.iter().enumerate().take(shown) {
                    let MediaItem::Track(track) = item else {
                        continue;
                    };
                    ui.push_id(&track.id, |ui| {
                        let artists = track.artist_names();
                        let texture = cover(&p.ctx, p.art, track.cover.as_ref(), size::THUMB);
                        // Rows keep the page's padding on both sides, like the
                        // heading and the cards, not only at the sidebar.
                        let slot = Rect::from_min_size(
                            egui::pos2(left, ui.cursor().top()),
                            egui::vec2(width - size::CONTENT_LEFT, size::ROW),
                        );
                        let out = ui
                            .scope_builder(UiBuilder::new().max_rect(slot), |ui| {
                                widgets::track_row(
                                    ui,
                                    &cx,
                                    row + 1,
                                    &widgets::Row {
                                        title: &track.title,
                                        artist: &artists,
                                        album: track
                                            .album
                                            .as_ref()
                                            .map(|album| album.title.as_str()),
                                        duration: track.duration,
                                        explicit: track.explicit,
                                        current: false,
                                        playing: false,
                                        cover: texture,
                                    },
                                    slot.width(),
                                    false,
                                )
                            })
                            .inner;
                        // A row click plays the rest of the shelf from here.
                        if out.play {
                            let tracks: Vec<Track> = shelf
                                .items
                                .iter()
                                .filter_map(|item| match item {
                                    MediaItem::Track(track) => Some(track.clone()),
                                    MediaItem::Card(_) => None,
                                })
                                .collect();
                            p.actions.push(Action::Play { tracks, start: row });
                        }
                        if out.album
                            && let Some(id) =
                                track.album.as_ref().and_then(|album| album.id.clone())
                        {
                            p.actions.push(Action::Go(Page::Collection { id }));
                        }
                        if out.artist
                            && let Some(id) =
                                track.artists.iter().find_map(|artist| artist.id.clone())
                        {
                            p.actions.push(Action::Go(Page::Artist { id }));
                        }
                    });
                }
            });
        }
    }
}
