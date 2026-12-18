//! The Help window: the reference topics and tutorials from `docs/`, built into the program
//! and drawn with kit-shell's Markdown view. Links between topics switch the page.

use crate::theme;
use eframe::egui::{self, Key, RichText};
use kit_shell::markdown::{Host, MarkdownView, Picture};
use std::collections::HashMap;
use std::path::Path;

pub struct Topic {
    pub group: &'static str,
    pub title: &'static str,
    /// The file name without `.md`; links in the documents use it.
    pub slug: &'static str,
    pub text: &'static str,
}

macro_rules! topic {
    ($group:expr, $title:expr, $dir:literal, $slug:literal) => {
        Topic {
            group: $group,
            title: $title,
            slug: $slug,
            text: include_str!(concat!("../docs/", $dir, "/", $slug, ".md")),
        }
    };
}

const START: &str = "Start here";
const TUTORIALS: &str = "Tutorials";
const REFERENCE: &str = "Reference";
const LEGAL: &str = "Legal";

/// Every help page, in reading order.
pub const TOPICS: &[Topic] = &[
    topic!(START, "Welcome to Dirtle", "help", "welcome"),
    topic!(TUTORIALS, "1. Your first five minutes", "tutorials", "t1-first-five-minutes"),
    topic!(TUTORIALS, "2. Find anything fast", "tutorials", "t2-find-anything-fast"),
    topic!(TUTORIALS, "3. Keyboard only", "tutorials", "t3-keyboard-only"),
    topic!(TUTORIALS, "4. Tabs and quick navs", "tutorials", "t4-tabs-and-quick-navs"),
    topic!(TUTORIALS, "5. Reclaim disk space", "tutorials", "t5-reclaim-disk-space"),
    topic!(TUTORIALS, "6. Working in git projects", "tutorials", "t6-working-in-git-projects"),
    topic!(TUTORIALS, "7. Automate with MCP", "tutorials", "t7-automate-with-mcp"),
    topic!(REFERENCE, "Moving around", "help", "navigation"),
    topic!(REFERENCE, "The filter box and typed paths", "help", "filter"),
    topic!(REFERENCE, "Quick navs", "help", "quick-navs"),
    topic!(REFERENCE, "Views", "help", "views"),
    topic!(REFERENCE, "Folder sizes and the treemap", "help", "folder-sizes"),
    topic!(REFERENCE, "Working with files", "help", "files"),
    topic!(REFERENCE, "The preview pane", "help", "preview"),
    topic!(REFERENCE, "Hidden items and .gitignore", "help", "hidden"),
    topic!(REFERENCE, "The window, status bar and About", "help", "window"),
    topic!(REFERENCE, "Keyboard shortcuts", "help", "shortcuts"),
    topic!(REFERENCE, "Automation with MCP", "help", "automation"),
    topic!(REFERENCE, "Troubleshooting", "help", "troubleshooting"),
    topic!(LEGAL, "Licenses", "help", "licenses"),
    topic!(LEGAL, "License texts", "help", "license-texts"),
];

macro_rules! pictures {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../docs/img/", $name)) as &[u8])),*]
    };
}

/// The screenshots the pages show, built into the program. Pages name them as `../img/<file>`.
pub const PICTURES: &[(&str, &[u8])] = pictures![
    "about.png",
    "blocks.png",
    "cone.png",
    "drives.png",
    "filter.png",
    "help.png",
    "icons.png",
    "new-dialog.png",
    "overview.png",
    "preview.png",
    "quick-navs.png",
    "sizes.png",
    "tabs.png",
    "types-bubbles.png",
    "types-files.png",
    "types-scan.png",
    "types-sunburst.png",
    "types.png",
    "titlebar-1.png",
    "titlebar-2.png",
    "treemap.png",
];

/// Gives the Markdown view its pictures, decoding each the first time a page shows it.
struct Shots<'a>(&'a mut HashMap<&'static str, Option<egui::TextureHandle>>);

impl Host for Shots<'_> {
    fn picture(&mut self, ctx: &egui::Context, path: &Path) -> Picture {
        let wanted = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let Some(&(name, bytes)) = PICTURES.iter().find(|(n, _)| *n == wanted) else {
            return Picture::Failed(format!("No picture named {wanted}"));
        };
        let texture = self.0.entry(name).or_insert_with(|| {
            let img = image::load_from_memory(bytes).ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            Some(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &img), egui::TextureOptions::LINEAR))
        });
        match texture {
            Some(t) => Picture::Ready(t.id(), t.resolution_vec2()),
            None => Picture::Failed(format!("Could not read {name}")),
        }
    }
}

/// The index of the topic a link points at, and its `#anchor` if it has one.
/// Links look like `filter.md` or `filter.md#typed-paths`.
pub fn resolve_link(link: &str) -> Option<(usize, Option<&str>)> {
    let (file, anchor) = match link.split_once('#') {
        Some((f, a)) => (f, Some(a)),
        None => (link, None),
    };
    let slug = file.rsplit(['/', '\\']).next()?.strip_suffix(".md")?;
    let index = TOPICS.iter().position(|t| t.slug == slug)?;
    Some((index, anchor.filter(|a| !a.is_empty())))
}

/// Topics whose title or text contains every word of `query` (case ignored).
pub fn search(query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    TOPICS
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            let title = t.title.to_lowercase();
            let text = t.text.to_lowercase();
            words.iter().all(|w| title.contains(w) || text.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}

pub struct Help {
    pub open: bool,
    current: usize,
    /// The topic the view holds; reloaded when `current` changes.
    loaded: Option<usize>,
    query: String,
    view: MarkdownView,
    /// Puts the keyboard in the search box on the frame the window opens.
    focus_search: bool,
    /// How many pages have been opened.
    visits: u64,
    shots: HashMap<&'static str, Option<egui::TextureHandle>>,
}

impl Help {
    pub fn new() -> Self {
        Self {
            open: false,
            current: 0,
            loaded: None,
            query: String::new(),
            view: MarkdownView::new().max_width(720.0).base("help"),
            focus_search: false,
            visits: 0,
            shots: HashMap::new(),
        }
    }

    /// Opens Help at a topic, by slug. An unknown slug opens the welcome page.
    pub fn open_at(&mut self, slug: &str) {
        self.current = TOPICS.iter().position(|t| t.slug == slug).unwrap_or(0);
        self.open = true;
        self.focus_search = true;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.open = false;
        } else {
            self.open = true;
            self.focus_search = true;
        }
    }

    fn load(&mut self, anchor: Option<&str>) {
        self.view = MarkdownView::new().max_width(720.0).base("help");
        // A new salt each time, so a topic always opens at its top and not where it was left.
        self.visits += 1;
        self.view.set_id_salt(("help page", self.visits));
        self.view.set_markdown(TOPICS[self.current].text);
        if let Some(a) = anchor {
            self.view.jump_to(&format!("#{a}"));
        }
        self.loaded = Some(self.current);
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        if self.loaded != Some(self.current) {
            self.load(None);
        }
        let mut open = true;
        egui::Window::new("Dirtle Help")
            .id(egui::Id::unique("dirtle help window"))
            .open(&mut open)
            .collapsible(false)
            .default_size([1060.0, 660.0])
            .min_size([620.0, 360.0])
            .show(ctx, |ui| {
                let height = ui.available_height();
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(250.0, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.topic_list(ui),
                    );
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.page(ui),
                    );
                });
            });
        self.open = open;
    }

    /// The search box and the topics, grouped.
    fn topic_list(&mut self, ui: &mut egui::Ui) {
        let search_id = egui::Id::unique("dirtle help search");
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(search_id)
                .desired_width(f32::INFINITY)
                .hint_text("Search help"),
        );
        if std::mem::take(&mut self.focus_search) {
            search.request_focus();
        }
        let shown = search_all_or(&self.query);
        // Enter in the search box opens the first match; Up and Down step through the matches.
        if search.has_focus() && !shown.is_empty() {
            let at = shown.iter().position(|&i| i == self.current);
            let step = ui.input(|i| i32::from(i.key_pressed(Key::ArrowDown)) - i32::from(i.key_pressed(Key::ArrowUp)));
            if step != 0 {
                let next = match at {
                    Some(p) => (p as i32 + step).clamp(0, shown.len() as i32 - 1) as usize,
                    None => 0,
                };
                self.current = shown[next];
            } else if at.is_none() && search.changed() {
                self.current = shown[0];
            }
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("help topics").auto_shrink([false, false]).show(ui, |ui| {
            if shown.is_empty() {
                ui.weak("No topic matches.");
            }
            let mut group = "";
            for &i in &shown {
                let t = &TOPICS[i];
                if t.group != group {
                    group = t.group;
                    ui.add_space(8.0);
                    ui.label(RichText::new(group.to_uppercase()).small().strong().color(theme::ACCENT));
                }
                let clicked = ui
                    .with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        ui.selectable_label(self.current == i, t.title).clicked()
                    })
                    .inner;
                if clicked {
                    self.current = i;
                }
            }
        });
    }

    /// The current page. A link to another topic switches to it.
    fn page(&mut self, ui: &mut egui::Ui) {
        if self.loaded != Some(self.current) {
            self.load(None);
        }
        if let Some(link) = self.view.show_with(ui, &mut Shots(&mut self.shots)) {
            if let Some((index, anchor)) = resolve_link(&link) {
                self.current = index;
                self.load(anchor);
            } else if link.starts_with("http://") || link.starts_with("https://") {
                ui.ctx().open_url(egui::OpenUrl::new_tab(link));
            }
        }
    }
}

/// Every topic when the query is empty, otherwise the matches.
fn search_all_or(query: &str) -> Vec<usize> {
    if query.trim().is_empty() { (0..TOPICS.len()).collect() } else { search(query) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_link_in_every_topic_resolves() {
        for t in TOPICS {
            let mut rest = t.text;
            while let Some(at) = rest.find("](") {
                rest = &rest[at + 2..];
                let end = rest.find(')').expect("unclosed link");
                let link = &rest[..end];
                if link.starts_with("http") || link.starts_with('#') {
                    continue;
                }
                if let Some(picture) = link.strip_prefix("../img/") {
                    assert!(PICTURES.iter().any(|(n, _)| *n == picture), "{}: no picture {picture}", t.slug);
                    continue;
                }
                assert!(resolve_link(link).is_some(), "{}: broken link {link}", t.slug);
            }
        }
    }

    #[test]
    fn search_finds_topics_by_text() {
        let hits = search("recycle bin");
        assert!(hits.iter().any(|&i| TOPICS[i].slug == "files"));
        assert!(search("zzzz-not-a-word").is_empty());
    }
}
