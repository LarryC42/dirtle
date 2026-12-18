//! egui front end. It only draws `Explorer` state and turns user input into `Action`s.

use crate::explorer::{self, fmt_size, squarify, Action, Explorer, Rect2, SortKey};
use eframe::egui::{self, Align2, Key, Modifiers, RichText};
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const ROW_H: f32 = 22.0;

enum Prompt {
    None,
    NewFolder(String),
    NewFile(String),
    Rename(PathBuf, String),
}

pub struct Gui {
    ex: Arc<Mutex<Explorer>>,
    prompt: Prompt,
    address: String,
    filter_edit: String,
    toast: Option<(String, bool, Instant)>,
}

/// Opens the window. `ex` may also be driven by the MCP server on another thread.
pub fn run(ex: Arc<Mutex<Explorer>>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 700.0])
            .with_title("File Manager"),
        ..Default::default()
    };
    eframe::run_native(
        "File Manager",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(Gui {
                ex,
                prompt: Prompt::None,
                address: String::new(),
                filter_edit: String::new(),
                toast: None,
            }))
        }),
    )
}

fn address_id() -> egui::Id {
    egui::Id::new("address-bar")
}

fn filter_id() -> egui::Id {
    egui::Id::new("filter-box")
}

fn fmt_time(t: Option<SystemTime>) -> String {
    t.map(|t| {
        chrono::DateTime::<chrono::Local>::from(t)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
    .unwrap_or_default()
}

fn type_label(e: &explorer::Entry) -> String {
    if e.is_dir {
        "Folder".into()
    } else if e.ext.is_empty() {
        "File".into()
    } else {
        format!("{} file", e.ext.to_uppercase())
    }
}

/// Stable pastel-ish colour per name, so the same item keeps its colour.
fn tile_color(name: &str, is_dir: bool) -> egui::Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = (h % 360) as f32 / 360.0;
    hsv(hue, 0.45, if is_dir { 0.50 } else { 0.38 })
}

fn hsv(h: f32, s: f32, v: f32) -> egui::Color32 {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match (i as i32) % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    egui::Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Draws the treemap for the active view. Clicks become actions.
fn draw_treemap(ui: &mut egui::Ui, ex: &Explorer, out: &mut Vec<Action>) {
    let entries = ex.treemap_entries();
    let items = ex.treemap_items();
    if items.is_empty() {
        ui.label("Nothing to show yet. Folder sizes are measured in the background; files need a non-zero size.");
        return;
    }
    let vals: Vec<f64> = items.iter().map(|x| x.1 as f64).collect();
    let (rect, mut resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
    let b = rect.shrink(1.0);
    let tiles = squarify(
        &vals,
        Rect2 { x: b.left() as f64, y: b.top() as f64, w: b.width() as f64, h: b.height() as f64 },
    );
    let painter = ui.painter_at(rect);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mods = ui.input(|i| i.modifiers);
    let selected = &ex.active_tab().selected;

    let mut hovered: Option<(usize, u64, egui::Rect)> = None;
    for (&(i, size), t) in items.iter().zip(tiles.iter()) {
        let e = &entries[i];
        let r = egui::Rect::from_min_size(
            egui::pos2(t.x as f32, t.y as f32),
            egui::vec2(t.w as f32, t.h as f32),
        );
        painter.rect_filled(r, 0.0, tile_color(&e.name, e.is_dir));
        let stroke = if selected.contains(&e.path) {
            egui::Stroke::new(2.0, egui::Color32::WHITE)
        } else {
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(140))
        };
        painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Inside);
        if r.width() > 60.0 && r.height() > 18.0 {
            let label = if r.height() > 34.0 {
                format!("{}\n{}", e.name, fmt_size(size))
            } else {
                e.name.clone()
            };
            painter.with_clip_rect(r).text(
                r.left_top() + egui::vec2(4.0, 3.0),
                egui::Align2::LEFT_TOP,
                label,
                egui::FontId::proportional(12.0),
                egui::Color32::WHITE,
            );
        }
        if pointer.is_some_and(|p| r.contains(p)) {
            hovered = Some((i, size, r));
        }
    }

    if let Some((i, size, _)) = hovered {
        let e = &entries[i];
        resp = resp.on_hover_text(format!("{}\n{}", e.name, fmt_size(size)));
        if resp.double_clicked() {
            // Folders drill down into the treemap; files open normally.
            out.push(if e.is_dir {
                Action::DrillDown(e.path.clone())
            } else {
                Action::Open(e.path.clone())
            });
        } else if resp.clicked() {
            out.push(Action::Select { paths: vec![e.path.clone()], toggle: mods.ctrl });
        }
    }
}

/// Modal dialog for new folder / new file / rename. Returns the action when confirmed.
fn draw_prompt(ctx: &egui::Context, prompt: &mut Prompt) -> Option<Action> {
    let (title, text) = match prompt {
        Prompt::None => return None,
        Prompt::NewFolder(s) => ("New folder", s),
        Prompt::NewFile(s) => ("New file", s),
        Prompt::Rename(_, s) => ("Rename", s),
    };
    let mut open = true;
    let mut ok = false;
    let mut cancel = false;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut open)
        .show(ctx, |ui| {
            let resp = ui.text_edit_singleline(text);
            resp.request_focus();
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                ok = true;
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if !(ok || cancel || !open) {
        return None;
    }
    let action = if ok {
        match prompt {
            Prompt::NewFolder(s) => Some(Action::NewFolder(s.clone())),
            Prompt::NewFile(s) => Some(Action::NewFile(s.clone())),
            Prompt::Rename(p, s) => Some(Action::Rename { path: p.clone(), name: s.clone() }),
            Prompt::None => None,
        }
    } else {
        None
    };
    *prompt = Prompt::None;
    action
}

/// Keyboard shortcuts. Returns actions; F2 opens the rename prompt and Ctrl+L/F focus fields.
fn keys(ctx: &egui::Context, ex: &Explorer, prompt: &mut Prompt) -> Vec<Action> {
    {
        let mut out = Vec::new();
        let typing = ctx.memory(|m| m.focused().is_some());
        let (ctrl_t, ctrl_w, ctrl_tab, ctrl_l, ctrl_f) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::CTRL, Key::T),
                i.consume_key(Modifiers::CTRL, Key::W),
                i.consume_key(Modifiers::CTRL, Key::Tab),
                i.consume_key(Modifiers::CTRL, Key::L),
                i.consume_key(Modifiers::CTRL, Key::F),
            )
        });
        if ctrl_t {
            out.push(Action::NewTab);
        }
        if ctrl_w {
            out.push(Action::CloseTab(ex.active));
        }
        if ctrl_tab && !ex.tabs.is_empty() {
            out.push(Action::SwitchTab((ex.active + 1) % ex.tabs.len()));
        }
        if ctrl_l {
            ctx.memory_mut(|m| m.request_focus(address_id()));
        }
        if ctrl_f {
            ctx.memory_mut(|m| m.request_focus(filter_id()));
        }
        if typing {
            return out;
        }
        let (alt_left, alt_right, backspace, enter, delete, f2, f5, arrow, mods, copy, cut, paste, all) =
            ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::ALT, Key::ArrowLeft),
                    i.consume_key(Modifiers::ALT, Key::ArrowRight),
                    i.consume_key(Modifiers::NONE, Key::Backspace),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    i.consume_key(Modifiers::NONE, Key::Delete),
                    i.consume_key(Modifiers::NONE, Key::F2),
                    i.consume_key(Modifiers::NONE, Key::F5),
                    if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                        1isize
                    } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                        -1
                    } else {
                        0
                    },
                    i.modifiers,
                    i.consume_key(Modifiers::CTRL, Key::C),
                    i.consume_key(Modifiers::CTRL, Key::X),
                    i.consume_key(Modifiers::CTRL, Key::V),
                    i.consume_key(Modifiers::CTRL, Key::A),
                )
            });
        let t = ex.active_tab();
        let focused_entry = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| t.entries[ei].clone());
        if alt_left {
            out.push(Action::Back);
        }
        if alt_right {
            out.push(Action::Forward);
        }
        if backspace {
            out.push(Action::Up);
        }
        if f5 {
            out.push(Action::Refresh);
        }
        if copy {
            out.push(Action::Copy(ex.targets()));
        }
        if cut {
            out.push(Action::Cut(ex.targets()));
        }
        if paste {
            out.push(Action::Paste);
        }
        if all {
            out.push(Action::SelectAll);
        }
        if delete {
            out.push(Action::Delete(ex.targets()));
        }
        if f2 {
            if let Some(e) = &focused_entry {
                *prompt = Prompt::Rename(e.path.clone(), e.name.clone());
            }
        }
        if enter {
            if let Some(e) = &focused_entry {
                out.push(Action::Open(e.path.clone()));
            }
        }
        if arrow != 0 && !t.view.is_empty() {
            let base = t.focus.map(|f| f as isize).unwrap_or(-1);
            let next = (base + arrow).clamp(0, t.view.len() as isize - 1) as usize;
            out.push(Action::SelectRow { index: next, ctrl: false, shift: mods.shift });
        }
        out
    }
}

impl eframe::App for Gui {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let mut guard = self.ex.lock().unwrap();
        guard.poll();
        let mut actions: Vec<Action> = keys(&ctx, &guard, &mut self.prompt);
        let ex: &Explorer = &guard;
        let mut menu: Vec<Action> = Vec::new();
        let busy = ex.is_busy();

        // --- Tab strip
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, t) in ex.tabs.iter().enumerate() {
                    let mut label = RichText::new(t.title());
                    if i == ex.active {
                        label = label.strong();
                    }
                    if ui.selectable_label(i == ex.active, label).clicked() {
                        menu.push(Action::SwitchTab(i));
                    }
                    if ui.small_button("×").on_hover_text("Close tab (Ctrl+W)").clicked() {
                        menu.push(Action::CloseTab(i));
                    }
                    ui.separator();
                }
                if ui.button("+").on_hover_text("New tab (Ctrl+T)").clicked() {
                    menu.push(Action::NewTab);
                }
            });
        });

        // --- Navigation bar
        egui::Panel::top("nav").show(ui, |ui| {
            ui.horizontal(|ui| {
                let t = ex.active_tab();
                if ui.add_enabled(t.index > 0, egui::Button::new("←")).on_hover_text("Back (Alt+Left)").clicked() {
                    menu.push(Action::Back);
                }
                if ui
                    .add_enabled(t.index + 1 < t.history.len(), egui::Button::new("→"))
                    .on_hover_text("Forward (Alt+Right)")
                    .clicked()
                {
                    menu.push(Action::Forward);
                }
                if ui.add_enabled(t.cur().is_some(), egui::Button::new("↑")).on_hover_text("Up (Backspace)").clicked() {
                    menu.push(Action::Up);
                }
                if ui.button("⟳").on_hover_text("Refresh (F5)").clicked() {
                    menu.push(Action::Refresh);
                }

                if !ctx.memory(|m| m.has_focus(address_id())) {
                    self.address = t.cur().as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                }
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .id(address_id())
                        .desired_width(ui.available_width() - 220.0)
                        .hint_text("Type a path, or leave empty for This PC"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let typed = self.address.trim().trim_matches('"');
                    let loc = if typed.is_empty() { None } else { Some(PathBuf::from(typed)) };
                    menu.push(Action::Navigate(loc));
                }

                if !ctx.memory(|m| m.has_focus(filter_id())) {
                    self.filter_edit = t.filter.clone();
                }
                let filter = ui.add(
                    egui::TextEdit::singleline(&mut self.filter_edit)
                        .id(filter_id())
                        .desired_width(200.0)
                        .hint_text("Filter (Ctrl+F)"),
                );
                if filter.changed() {
                    menu.push(Action::SetFilter(self.filter_edit.clone()));
                }
            });
        });

        // --- Action bar
        egui::Panel::top("actions").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("New folder").clicked() {
                    self.prompt = Prompt::NewFolder("New folder".into());
                }
                if ui.button("New file").clicked() {
                    self.prompt = Prompt::NewFile("New file.txt".into());
                }
                ui.separator();
                if ui.button("Cut").clicked() {
                    menu.push(Action::Cut(ex.targets()));
                }
                if ui.button("Copy").clicked() {
                    menu.push(Action::Copy(ex.targets()));
                }
                if ui.button("Paste").clicked() {
                    menu.push(Action::Paste);
                }
                ui.separator();
                if ui.button("Rename").clicked() {
                    let t = ex.active_tab();
                    if let Some(e) = t.focus.and_then(|vi| t.view.get(vi)).map(|&ei| &t.entries[ei]) {
                        self.prompt = Prompt::Rename(e.path.clone(), e.name.clone());
                    }
                }
                if ui.button("Delete").on_hover_text("Moves to Recycle Bin").clicked() {
                    menu.push(Action::Delete(ex.targets()));
                }
                ui.separator();
                if ui.button("Analyze sizes").on_hover_text("Compute folder sizes in parallel").clicked() {
                    menu.push(Action::Analyze);
                }
                ui.separator();
                if ui.selectable_label(!ex.treemap, "List").clicked() && ex.treemap {
                    menu.push(Action::SetView(false));
                }
                if ui.selectable_label(ex.treemap, "Treemap").clicked() && !ex.treemap {
                    menu.push(Action::SetView(true));
                }
            });
        });

        // --- Status bar
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let t = ex.active_tab();
                let mut sel_size = 0u64;
                let sizes = ex.sizes.lock().unwrap();
                let mut sel_count = 0usize;
                for e in &t.entries {
                    if t.selected.contains(&e.path) {
                        sel_count += 1;
                        sel_size += explorer::entry_size(e, &sizes);
                    }
                }
                drop(sizes);
                let mut text = format!("{} items", t.view.len());
                if sel_count > 0 {
                    text += &format!(" · {sel_count} selected ({})", fmt_size(sel_size));
                }
                if let Some((cut, _)) = &ex.clipboard {
                    text += &format!(" · clipboard: {}", if *cut { "cut" } else { "copy" });
                }
                let pending = ex.analyzing.load(std::sync::atomic::Ordering::SeqCst);
                if pending > 0 {
                    text += &format!(" · analyzing {pending} folder(s)…");
                }
                if t.loading {
                    text += " · loading…";
                }
                ui.label(text);
                if let Some((msg, err, at)) = &self.toast {
                    if at.elapsed().as_secs() < 6 {
                        let rt = RichText::new(msg);
                        ui.label(if *err { rt.color(egui::Color32::LIGHT_RED) } else { rt });
                    }
                }
            });
        });

        // --- Main area: treemap or list
        egui::CentralPanel::default().show(ui, |ui| {
            let t = ex.active_tab();
            if let Some(err) = &t.error {
                ui.colored_label(egui::Color32::LIGHT_RED, err);
                return;
            }
            if ex.treemap {
                ui.horizontal(|ui| {
                    match &ex.tm_root {
                        None => {
                            let here = t.cur().as_ref().map(|p| p.display().to_string());
                            ui.strong(format!("Treemap: {}", here.unwrap_or_else(|| "This PC".into())));
                        }
                        Some(root) => {
                            ui.strong(format!("Treemap: {}", root.display()));
                            if ui.button("Up").on_hover_text("Parent folder").clicked() {
                                menu.push(Action::TmUp);
                            }
                            if ui.button("Reset").on_hover_text("Back to the tab's folder").clicked() {
                                menu.push(Action::TmReset);
                            }
                        }
                    }
                    ui.label("(double-click a folder to drill in)");
                });
                draw_treemap(ui, ex, &mut menu);
                return;
            }

            let sizes = ex.sizes.lock().unwrap().clone();
            let mods = ui.input(|i| i.modifiers);
            let (header_sort, header_asc) = (t.sort, t.ascending);
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .sense(egui::Sense::click())
                .column(Column::remainder().at_least(200.0).clip(true))
                .column(Column::initial(150.0).at_least(110.0))
                .column(Column::initial(120.0).at_least(80.0))
                .column(Column::initial(90.0).at_least(60.0))
                .max_scroll_height(f32::INFINITY)
                .auto_shrink([false, false])
                .header(22.0, |mut header| {
                    let mut sort_btn = |ui: &mut egui::Ui, key: SortKey, label: &str| {
                        let arrow = match (header_sort == key, header_asc) {
                            (true, true) => " ▲",
                            (true, false) => " ▼",
                            _ => "",
                        };
                        if ui.selectable_label(header_sort == key, format!("{label}{arrow}")).clicked() {
                            menu.push(Action::Sort(key));
                        }
                    };
                    header.col(|ui| sort_btn(ui, SortKey::Name, "Name"));
                    header.col(|ui| sort_btn(ui, SortKey::Modified, "Modified"));
                    header.col(|ui| sort_btn(ui, SortKey::Type, "Type"));
                    header.col(|ui| sort_btn(ui, SortKey::Size, "Size"));
                })
                .body(|body| {
                    body.rows(ROW_H, t.view.len(), |mut row| {
                        let vi = row.index();
                        let e = &t.entries[t.view[vi]];
                        row.set_selected(t.selected.contains(&e.path));
                        row.col(|ui| {
                            let icon = if e.is_dir { "📁" } else { "📄" };
                            ui.add(egui::Label::new(format!("{icon} {}", e.name)).truncate());
                        });
                        row.col(|ui| {
                            ui.label(fmt_time(e.modified));
                        });
                        row.col(|ui| {
                            ui.label(type_label(e));
                        });
                        row.col(|ui| {
                            let size = if e.is_dir {
                                sizes.get(&e.path).map(|&s| fmt_size(s)).unwrap_or_default()
                            } else {
                                fmt_size(e.size)
                            };
                            ui.label(size);
                        });
                        let resp = row.response();
                        if resp.double_clicked() {
                            menu.push(Action::Open(e.path.clone()));
                        } else if resp.clicked() {
                            menu.push(Action::SelectRow { index: vi, ctrl: mods.ctrl, shift: mods.shift });
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                menu.push(Action::Open(e.path.clone()));
                                ui.close();
                            }
                            if ui.button("Open in Explorer").clicked() {
                                menu.push(Action::OpenExternal(e.path.clone()));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Cut").clicked() {
                                menu.push(Action::Cut(ex.targets()));
                                ui.close();
                            }
                            if ui.button("Copy").clicked() {
                                menu.push(Action::Copy(ex.targets()));
                                ui.close();
                            }
                            if ui.button("Paste").clicked() {
                                menu.push(Action::Paste);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Rename").clicked() {
                                self.prompt = Prompt::Rename(e.path.clone(), e.name.clone());
                                ui.close();
                            }
                            if ui.button("Delete").clicked() {
                                menu.push(Action::Delete(ex.targets()));
                                ui.close();
                            }
                        });
                    });
                });
        });

        // Dialogs and actions run after drawing, while the lock is still held.
        if let Some(a) = draw_prompt(&ctx, &mut self.prompt) {
            actions.push(a);
        }
        actions.extend(menu);
        for a in actions {
            if let Err(e) = guard.apply(a) {
                self.toast = Some((e, true, Instant::now()));
            }
        }
        drop(guard);

        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 400 }));
    }
}
