use super::edit::{actions_menu, edit_panel, stamp_palette};
use super::{
    Align2, Availability, Color32, CornerRadius, LeftPanel, PdfCraftApp, Rect, Sense, Stroke, Tokens, ToolGroup, catalog, icons, theme, vec2,
    widgets,
};

pub(crate) enum ShortcutAction {
    QuickTool(crate::QuickTool),
    Command(&'static str),
    Tool(&'static str),
}

pub(crate) struct ShortcutDef {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub hue: [u8; 3],
    pub action: ShortcutAction,
}

pub(crate) const SHORTCUT_CATALOG: &[ShortcutDef] = &[
    ShortcutDef { id: "select", label: "Select", icon: "mouse-pointer-2", hue: [0x3B, 0x82, 0xF6], action: ShortcutAction::QuickTool(crate::QuickTool::Select) },
    ShortcutDef { id: "hand", label: "Hand", icon: "hand", hue: [0x64, 0x74, 0x8B], action: ShortcutAction::QuickTool(crate::QuickTool::Hand) },
    ShortcutDef { id: "edit-text", label: "Edit Text", icon: "pencil", hue: [0x16, 0xA3, 0x4A], action: ShortcutAction::QuickTool(crate::QuickTool::EditText) },
    ShortcutDef { id: "add-text", label: "Add Text", icon: "type", hue: [0x0D, 0x94, 0x88], action: ShortcutAction::QuickTool(crate::QuickTool::AddText) },
    ShortcutDef { id: "vector-edit", label: "Edit Vector Lines", icon: "pen-tool", hue: [0x02, 0x84, 0xC7], action: ShortcutAction::QuickTool(crate::QuickTool::VectorEdit) },
    ShortcutDef { id: "fill-sign", label: "Fill & Sign", icon: "signature", hue: [0x93, 0x33, 0xEA], action: ShortcutAction::QuickTool(crate::QuickTool::Fill(crate::fill_sign::FillTool::Text)) },
    ShortcutDef { id: "highlight", label: "Highlight", icon: "highlighter", hue: [0xCA, 0x8A, 0x04], action: ShortcutAction::Command("comment.highlight") },
    ShortcutDef { id: "sticky-note", label: "Sticky Note", icon: "message-square", hue: [0xEA, 0x58, 0x0C], action: ShortcutAction::Command("comment.sticky_note") },
    ShortcutDef { id: "draw", label: "Draw", icon: "pencil", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.ink") },
    ShortcutDef { id: "line", label: "Line", icon: "minus", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.line") },
    ShortcutDef { id: "arrow", label: "Arrow", icon: "move-right", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.arrow") },
    ShortcutDef { id: "rectangle", label: "Rectangle", icon: "square", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.square") },
    ShortcutDef { id: "oval", label: "Oval", icon: "circle", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.circle") },
    ShortcutDef { id: "connected-lines", label: "Connected lines", icon: "spline", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.polyline") },
    ShortcutDef { id: "polygon", label: "Polygon", icon: "pentagon", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.polygon") },
    ShortcutDef { id: "cloud", label: "Cloud", icon: "cloud", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.cloud") },
    ShortcutDef { id: "draw-eraser", label: "Eraser", icon: "eraser", hue: [0xE1, 0x1D, 0x48], action: ShortcutAction::Command("comment.eraser") },
    ShortcutDef { id: "organize", label: "Organize Pages", icon: "layout-grid", hue: [0x25, 0x63, 0xEB], action: ShortcutAction::Tool("organize") },
    ShortcutDef { id: "combine", label: "Combine Files", icon: "files", hue: [0x4F, 0x46, 0xE5], action: ShortcutAction::Tool("combine") },
    ShortcutDef { id: "measure", label: "Measure", icon: "ruler", hue: [0x08, 0x91, 0xB2], action: ShortcutAction::Tool("measure") },
    ShortcutDef { id: "redact", label: "Redact", icon: "eraser", hue: [0xDC, 0x26, 0x26], action: ShortcutAction::Tool("redact") },
    ShortcutDef { id: "stamp", label: "Stamp", icon: "stamp", hue: [0xDB, 0x27, 0x77], action: ShortcutAction::Tool("stamp") },
    ShortcutDef { id: "export", label: "Export PDF", icon: "file-output", hue: [0xD9, 0x77, 0x06], action: ShortcutAction::Tool("export") },
];

pub(crate) fn default_shortcuts() -> Vec<String> {
    ["select", "hand", "edit-text", "add-text", "vector-edit", "fill-sign", "highlight", "sticky-note", "draw", "line", "arrow", "rectangle", "oval"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

pub(crate) fn is_valid_shortcut(id: &str) -> bool {
    SHORTCUT_CATALOG.iter().any(|s| s.id == id)
}

fn hue(g: &ToolGroup) -> Color32 {
    Color32::from_rgb(g.hue[0], g.hue[1], g.hue[2])
}

pub fn left_panel(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // Organize closed another way (the grid's Close, or a page opened from it) closes the tool too,
    // as its panel's Close does, back to the workspace's own panel.
    if app.left == LeftPanel::Tool("organize") && app.active.and_then(|i| app.views.get(i)).is_some_and(|v| !v.organize) {
        app.left = crate::organize_panel::workspace_panel(app.mode);
    }
    egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 10 }).stroke(Stroke::new(1.0, t.divider)).show(
        ui,
        |ui| match app.left {
            // Organize pages has its own panel whenever the grid shows (with a document open).
            _ if app.active.is_some() && crate::organize_panel::showing(app) => crate::organize_panel::panel(app, ui, &t),
            LeftPanel::AllTools => all_tools(app, ui, &t),
            LeftPanel::Tool(id) => match catalog::group(id) {
                Some(g) => tool_detail(app, ui, &t, g),
                None => app.left = LeftPanel::AllTools,
            },
            LeftPanel::CalculationOrder => crate::calc_order_ui::panel(app, ui, &t),
        },
    );
}

/// A panel's title row: a leading button (`lead`: its icon and tooltip) when given, the title
/// and Close. Returns whether the leading button and Close were clicked.
pub(crate) fn panel_header(ui: &mut egui::Ui, t: &Tokens, title: &str, lead: Option<(&str, &str)>) -> (bool, bool) {
    let mut go_back = false;
    let mut close = false;
    ui.horizontal(|ui| {
        if let Some((icon, tip)) = lead
            && icons::button(ui, icon, 26.0, false, tip).clicked()
        {
            go_back = true;
        }
        // Reserve space for Close before laying out the translated title. Long tool names
        // must never expand the fixed-width sidebar or push the Close control off-screen.
        let title_width = (ui.available_width() - 26.0 - ui.spacing().item_spacing.x).max(1.0);
        ui.add_sized([title_width, 26.0], egui::Label::new(egui::RichText::new(tl!(title)).font(theme::semibold(15.5)).color(t.text)).truncate())
            .on_hover_text(tl!(title));
        if icons::button(ui, "x", 26.0, false, tl!("Close panel")).clicked() {
            close = true;
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);
    (go_back, close)
}

/// Width kept free at the right of a scrolling list for the floating scrollbar.
const SCROLLBAR_GUTTER: f32 = 18.0;

/// The scrollbar floats over the right edge: keeps the rows of the scroll area `ui` is in (and
/// their rounded hover wash) clear of it.
pub(super) fn clear_of_scrollbar(ui: &mut egui::Ui) {
    ui.set_max_width((ui.available_width() - SCROLLBAR_GUTTER).max(0.0));
}

fn shortcut_def(id: &str) -> Option<&'static ShortcutDef> {
    SHORTCUT_CATALOG.iter().find(|s| s.id == id)
}

fn shortcut_active(app: &PdfCraftApp, def: &ShortcutDef) -> bool {
    match def.action {
        ShortcutAction::QuickTool(qt) => match (app.quick_tool, qt) {
            (crate::QuickTool::Fill(_), crate::QuickTool::Fill(_)) => true,
            (a, b) => a == b,
        },
        ShortcutAction::Tool(id) => app.left == LeftPanel::Tool(id),
        ShortcutAction::Command(id) => matches!(app.quick_tool, crate::QuickTool::Comment(t) if t.command() == id),
    }
}

fn run_shortcut(app: &mut PdfCraftApp, def: &ShortcutDef) {
    match def.action {
        ShortcutAction::QuickTool(qt) => {
            app.quick_tool = qt;
            if matches!(qt, crate::QuickTool::EditText | crate::QuickTool::AddText | crate::QuickTool::VectorEdit) {
                app.all_tools_full = false;
            }
        }
        ShortcutAction::Command(cmd) => app.run_command(cmd),
        ShortcutAction::Tool(id) => app.select_tool(id),
    }
}

/// The All tools sidebar: Shortcuts list with Customize, VectorEdit delete-all, and inline Fill & Sign card.
fn all_tools(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let (expand, close) = panel_header(ui, t, "All tools", Some(("maximize-2", tl!("Expand all tools"))));
    if expand {
        app.expand_all_tools();
    }
    if close {
        app.left_open = false;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        clear_of_scrollbar(ui);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("⚡ Shortcuts").font(theme::semibold(12.5)).color(t.text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if app.customizing_shortcuts { "Done" } else { "⚙ Customize" };
                if widgets::pill_button(ui, label, app.customizing_shortcuts).clicked() {
                    app.customizing_shortcuts = !app.customizing_shortcuts;
                }
            });
        });
        ui.add_space(4.0);

        let mut move_up = None;
        let mut move_down = None;
        let mut remove_idx = None;
        let mut run_def = None;
        let count = app.custom_shortcuts.len();

        for (idx, id) in app.custom_shortcuts.iter().enumerate() {
            let Some(def) = shortcut_def(id) else { continue };
            let active = shortcut_active(app, def);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, def.label));
            let press = theme::Press::track(ui, &resp);
            press.wash(ui, rect, 6, active);
            let body = rect.translate(press.offset());
            let icon_color = Color32::from_rgb(def.hue[0], def.hue[1], def.hue[2]);
            icons::paint(ui, Rect::from_min_size(body.min + vec2(6.0, 5.0), vec2(18.0, 18.0)), def.icon, 16.0, icon_color);

            let right_reserved = if app.customizing_shortcuts { 66.0 } else { 8.0 };
            row_label(
                ui,
                def.label,
                if active { theme::semibold(13.0) } else { theme::regular(13.0) },
                if active { t.accent_text } else { t.text },
                body.left_center() + vec2(30.0, 0.0),
                rect.width() - 30.0 - right_reserved,
            );

            if app.customizing_shortcuts {
                let btn_size = vec2(20.0, 20.0);
                let del_r = Rect::from_center_size(body.right_center() - vec2(12.0, 0.0), btn_size);
                let down_r = Rect::from_center_size(body.right_center() - vec2(34.0, 0.0), btn_size);
                let up_r = Rect::from_center_size(body.right_center() - vec2(56.0, 0.0), btn_size);
                if ui.scope_builder(egui::UiBuilder::new().max_rect(up_r), |ui| {
                    ui.add_enabled_ui(idx > 0, |ui| icons::button(ui, "chevron-up", 20.0, false, "Move up")).inner
                }).inner.clicked() {
                    move_up = Some(idx);
                }
                if ui.scope_builder(egui::UiBuilder::new().max_rect(down_r), |ui| {
                    ui.add_enabled_ui(idx + 1 < count, |ui| icons::button(ui, "chevron-down", 20.0, false, "Move down")).inner
                }).inner.clicked() {
                    move_down = Some(idx);
                }
                if ui.scope_builder(egui::UiBuilder::new().max_rect(del_r), |ui| {
                    icons::button(ui, "x", 20.0, false, "Remove shortcut")
                }).inner.clicked() {
                    remove_idx = Some(idx);
                }
            } else if theme::hand(resp).clicked() {
                run_def = Some(def);
            }
        }

        if let Some(i) = move_up
            && i > 0
        {
            app.custom_shortcuts.swap(i, i - 1);
        }
        if let Some(i) = move_down
            && i + 1 < app.custom_shortcuts.len()
        {
            app.custom_shortcuts.swap(i, i + 1);
        }
        if let Some(i) = remove_idx {
            app.custom_shortcuts.remove(i);
        }
        if let Some(def) = run_def {
            run_shortcut(app, def);
        }

        if app.customizing_shortcuts {
            let unused: Vec<_> = SHORTCUT_CATALOG.iter().filter(|d| !app.custom_shortcuts.iter().any(|id| id == d.id)).collect();
            if !unused.is_empty() {
                ui.add_space(6.0);
                widgets::section_title(ui, "Add shortcut");
                for def in unused {
                    if widgets::ghost_button(ui, def.icon, def.label).clicked() {
                        app.custom_shortcuts.push(def.id.to_string());
                    }
                }
            }
        }

        if app.quick_tool == crate::QuickTool::VectorEdit
            && let Some((i, _)) = app.active_ids()
            && let Some(ve) = app.views[i].vector_edit.as_ref()
            && !ve.paths.is_empty()
        {
            ui.add_space(8.0);
            let label = format!("Delete All Captured ({})", ve.paths.len());
            if widgets::pill_button(ui, &label, false).clicked() {
                let page = ve.page;
                let deleted: Vec<_> = ve.paths.iter().map(|p| p.id).collect();
                app.apply_edit(pdfcraft_engine::Edit::EditVectors {
                    page,
                    edits: pdfcraft_engine::VectorEdits { deleted, ..Default::default() },
                });
                app.refresh_vectors(i);
            }
        }

        if matches!(app.quick_tool, crate::QuickTool::Fill(_)) || app.company_sign.managed {
            ui.add_space(8.0);
            widgets::section_title(ui, "Fill & Sign");
            crate::fill_sign::company_sign_card(ui, app, t);
        }
    });
}

/// Draw a one-line row label without painting into the status chip or beyond the sidebar.
/// Accessibility retains the complete name through the row's WidgetInfo.
pub(super) fn row_label(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: Color32, left_center: egui::Pos2, max_width: f32) -> bool {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_width.max(1.0), max_rows: 1, break_anywhere: true, ..Default::default() };
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let elided = galley.elided;
    ui.painter().galley(left_center - vec2(0.0, galley.size().y / 2.0), galley, color);
    elided
}

/// Draw the detail view for one tool group, dispatching its commands and tool-specific panels.
fn tool_detail(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, g: &'static ToolGroup) {
    if g.id == "edit" {
        edit_panel(app, ui, t, g);
        return;
    }
    let (back, close) = panel_header(ui, t, g.label, Some(("chevron-left", tl!("Back to all tools"))));
    if back {
        app.left = LeftPanel::AllTools;
        app.enter_mode(crate::Mode::AllTools);
    }
    if close {
        app.left_open = false;
    }
    if let Availability::Planned(m) = g.availability {
        egui::Frame::NONE.fill(t.accent_soft).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(format!("{} {m}. {}", tl!("Coming in milestone"), tl!("Items marked Ready work today.")))
                    .color(t.text)
                    .font(theme::regular(12.0)),
            );
        });
    }
    if g.id == "measure" {
        crate::measure_ui::panel(app, ui, t);
        return;
    }
    // Add a stamp: the palette.
    if g.id == "stamp" {
        stamp_palette(app, ui, t);
        return;
    }
    // Prepare a form: Preview fills the form as a reader would; Edit goes back.
    if g.id == "form" {
        if let Some(view) = app.active.and_then(|i| app.views.get_mut(i)) {
            ui.add(widgets::checkbox(&mut view.prepare.show_tab_numbers, tl!("Show tab numbers")));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let label = if app.form_preview { "Edit fields" } else { "Preview" };
            if widgets::pill_button(ui, tl!(label), app.form_preview).on_hover_text(tl!("Try the form as people filling it in will see it")).clicked()
            {
                app.form_preview = !app.form_preview;
                if app.form_preview {
                    app.quick_tool = crate::QuickTool::Select;
                }
            }
        });
        ui.add_space(6.0);
    }
    let mut run = None;
    // Redact a PDF has Acrobat's footer: Clear all / Redact all.
    let footer = g.id == "redact";
    let marks = if footer { app.active_ids().and_then(|(_, id)| app.session.get(id)).map_or(0, |d| d.redaction_marks()) } else { 0 };
    let list_h = if footer { (ui.available_height() - 52.0).max(80.0) } else { ui.available_height() };
    egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h).show(ui, |ui| {
        clear_of_scrollbar(ui);
        ui.add_space(2.0);
        for s in g.sections {
            widgets::section_title(ui, tl!(s.title));
            for item in s.items {
                if g.id == "fill_sign" && (item.command.starts_with("sign.fill.signature") || item.command.starts_with("sign.fill.initials")) {
                    continue;
                }
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!(item.label)));
                let ready = item.availability == Availability::Ready;
                let press = theme::Press::track(ui, &resp);
                press.wash(ui, rect, 6, false);
                let body = rect.translate(press.offset());
                let fg = if ready { t.text } else { t.text_muted };
                icons::paint(
                    ui,
                    Rect::from_min_size(body.min + vec2(6.0, 8.0), vec2(18.0, 18.0)),
                    item.icon,
                    17.0,
                    if ready { hue(g) } else { t.text_faint },
                );
                let (chip, fill, cfg) = match item.availability {
                    Availability::Ready => (tl!("Ready"), Color32::from_rgb(0xDD, 0xF3, 0xE4), Color32::from_rgb(0x1E, 0x7B, 0x43)),
                    Availability::Planned(m) => (m, t.pressed, t.text_muted),
                    Availability::Provider => ("AI", t.pressed, t.text_muted),
                };
                let font = theme::semibold(9.5);
                let chip_label = tl!(chip).to_string();
                let w = crate::widgets::text_width(ui, &chip_label, &font);
                let r = Rect::from_center_size(body.right_center() - vec2(w / 2.0 + 10.0, 0.0), vec2(w + 10.0, 16.0));
                row_label(ui, tl!(item.label), theme::regular(13.0), fg, body.left_center() + vec2(34.0, 0.0), r.left() - body.left() - 42.0);
                ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, chip_label, font, cfg);
                let resp = theme::hand(resp).on_hover_text(format!("{} — {}", tl!(item.label), item.command));
                // An entry with further commands opens a menu; its caret goes before the chip.
                if item.actions.is_empty() {
                    if resp.clicked() {
                        run = Some(item.command);
                    }
                } else if let Some(cmd) = actions_menu(app, ui, &resp, item, r.left_center() - vec2(10.0, 0.0), fg) {
                    run = Some(cmd);
                }
            }
        }
        if g.id == "fill_sign" {
            widgets::section_title(ui, tl!("Sign yourself"));
            if let Some(cmd) = crate::fill_sign::signature_entries(ui, app, t) {
                run = Some(cmd);
            }
            // Where the signing happens, not only in Preferences, and once: not also in the Sign
            // menu over the page, where it was easy to miss (#2149).
            ui.add(widgets::checkbox(&mut app.flatten_fill_sign_on_save, tl!("Lock into the page when saving")));
        }
    });
    if footer {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if marks > 0 {
                ui.label(
                    egui::RichText::new(if marks == 1 {
                        crate::i18n::fmt(tl!("1 mark"), &[])
                    } else {
                        crate::i18n::fmt(tl!("{n} marks"), &[("n", &marks.to_string())])
                    })
                    .color(t.text_muted),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled_ui(marks > 0, |ui| widgets::pill_button(ui, tl!("Redact all"), true)).inner.clicked() {
                    run = Some("redact.apply");
                }
                if ui.add_enabled_ui(marks > 0, |ui| widgets::pill_button(ui, tl!("Clear all"), false)).inner.clicked() {
                    run = Some("redact.clear");
                }
            });
        });
    }
    if let Some(cmd) = run {
        app.run_command(cmd);
    }
}
