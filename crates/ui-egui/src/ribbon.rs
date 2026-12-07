//! A Word-style ribbon: tabs (Home, Insert, Review, View), each a row of labelled groups. Every
//! button runs a command of the shared registry, so shortcuts, menus and the hotbar are unchanged.
use egui::{Align2, CornerRadius, Sense, Stroke, vec2};
use pdfcraft_engine::commands::command;

use crate::{PdfCraftApp, icons, theme, theme::Tokens};

/// Height of the tab row, and of the whole ribbon while it is open.
const TABS_H: f32 = 28.0;
const BODY_H: f32 = 100.0;
const BTN_W: f32 = 62.0;

/// (tab, [(group caption, [command ids])]). Commands the registry lacks are skipped.
type Group = (&'static str, &'static [&'static str]);
const TABS: &[(&str, &[Group])] = &[
    (
        "Home",
        &[
            ("File", &["file.open", "file.save", "file.save_as", "print.dialog"]),
            ("Edit", &["edit.undo", "edit.redo", "edit.find"]),
            ("Tools", &["view.select_tool", "view.hand_tool", "edit.edit_text", "edit.text"]),
            ("Pages", &["page.copy", "page.cut", "page.paste", "page.combine"]),
        ],
    ),
    (
        "Insert",
        &[
            ("Content", &["edit.text", "edit.image", "edit.link", "comment.stamp", "edit.attach"]),
            ("Draw", &["comment.ink", "comment.line", "comment.arrow", "comment.square", "comment.circle", "comment.cloud"]),
        ],
    ),
    (
        "Review",
        &[
            ("Markup", &["comment.highlight", "comment.underline", "comment.strikeout", "comment.note", "comment.freetext", "comment.callout"]),
            ("Comments", &["comment.list", "comment.summarize", "comment.hide_all"]),
            ("Redact", &["redact.mark", "redact.apply"]),
        ],
    ),
    (
        "View",
        &[
            ("Layout", &["view.layout.single", "view.layout.two_up", "view.continuous", "view.page_gaps"]),
            ("Zoom", &["view.fit_width_scrolling", "view.fit_one_page", "view.marquee_zoom"]),
            ("Window", &["view.split", "view.read_mode", "view.full_screen", "view.theme"]),
        ],
    ),
];

/// Ribbon state kept in egui memory: the open tab, and whether the body is folded away.
#[derive(Clone, Copy, Default)]
struct State {
    tab: usize,
    folded: bool,
}

pub fn ribbon(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let key = ui.scope_id().with("word-ribbon");
    let mut st: State = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_default();
    let height = if st.folded { TABS_H } else { TABS_H + BODY_H };
    let mut run: Option<&'static str> = None;
    egui::Panel::top("word_ribbon")
        .exact_size(height)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 0)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            ui.allocate_ui(vec2(ui.available_width(), TABS_H), |ui| {
                ui.horizontal_centered(|ui| {
                    for (i, (name, _)) in TABS.iter().enumerate() {
                        let active = i == st.tab && !st.folded;
                        let r = crate::widgets::mode_tab(ui, tl!(*name), active);
                        if r.clicked() {
                            // Clicking the open tab again folds the ribbon, like Word.
                            st.folded = if i == st.tab { !st.folded } else { false };
                            st.tab = i;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (icon, tip) = if st.folded { ("chevron-down", tl!("Show ribbon")) } else { ("chevron-up", tl!("Hide ribbon")) };
                        if icons::button(ui, icon, 22.0, false, tip).clicked() {
                            st.folded = !st.folded;
                        }
                    });
                });
            });
            if st.folded {
                return;
            }
            ui.horizontal_top(|ui| {
                let Some((_, groups)) = TABS.get(st.tab) else { return };
                for (caption, ids) in *groups {
                    group(ui, app, &t, caption, ids, &mut run);
                    let x = ui.cursor().left() + 2.0;
                    ui.painter().vline(x, ui.max_rect().y_range().shrink(6.0), Stroke::new(1.0, t.divider));
                    ui.add_space(6.0);
                }
            });
        });
    ui.ctx().data_mut(|d| d.insert_temp(key, st));
    if let Some(id) = run {
        app.execute(id);
    }
}

fn group(ui: &mut egui::Ui, app: &PdfCraftApp, t: &Tokens, caption: &str, ids: &[&str], run: &mut Option<&'static str>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.horizontal(|ui| {
            for id in ids {
                let Some(spec) = command(id) else { continue };
                let label = tl!(spec.label);
                let (rect, resp) = ui.allocate_exact_size(vec2(BTN_W, BODY_H - 22.0), Sense::click());
                let enabled = app.command_enabled(spec);
                let resp = if enabled { theme::hand(resp) } else { resp };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
                if resp.hovered() && enabled {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), t.accent_soft);
                }
                let tint = if enabled { t.icon } else { t.text_muted.gamma_multiply(0.5) };
                icons::paint(ui, egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 18.0), vec2(26.0, 26.0)), spec.icon, 24.0, tint);
                let galley = ui.painter().layout(label.to_owned(), theme::medium(11.0), if enabled { t.text } else { t.text_muted }, BTN_W - 4.0);
                let clip = ui.painter().with_clip_rect(rect);
                clip.galley(rect.center_top() + vec2(-galley.size().x / 2.0, 36.0), galley, t.text);
                if resp.clicked() && enabled {
                    *run = Some(spec.id);
                }
                resp.on_hover_text(label);
            }
        });
        ui.painter().text(
            vec2_to_pos(ui.min_rect().center().x, ui.max_rect().bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            tl!(caption),
            theme::medium(10.5),
            t.text_muted,
        );
    });
}

fn vec2_to_pos(x: f32, y: f32) -> egui::Pos2 {
    egui::pos2(x, y)
}
