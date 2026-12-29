//! The window.

use crate::engine::Container;
use crate::hub::{History, Hub, HISTORY};
use crate::look::{self, bold, bytes, mono, text};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui,
};
use glowkit::components::{
    toast, tooltip, AlertDialog, Button, ButtonVariant, Input, SegmentedControl, Toast, Toaster, UiIcon,
};
use glowkit::prelude::{with_alpha, Theme};

/// Something that needs a yes first.
enum Ask {
    RemoveContainer(Container),
    RemoveImage { id: String, name: String },
}

/// The whole window.
pub struct Window {
    /// Data and actions.
    pub hub: Hub,
    dark: bool,
    page: usize,
    search: String,
    /// Id of the open container.
    open: Option<String>,
    ask: Option<Ask>,
    ask_open: bool,
}

impl Window {
    /// Set up fonts and colours and start looking for an engine.
    pub fn new(ctx: &egui::Context) -> Self {
        look::fonts(ctx);
        let dark = ctx.system_theme() == Some(egui::Theme::Dark);
        look::theme(dark).install(ctx);
        Self { hub: Hub::start(ctx), dark, page: 0, search: String::new(), open: None, ask: None, ask_open: false }
    }

    /// Draw one frame.
    pub fn show(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui);
        for n in self.hub.notices.drain(..) {
            let note = match n {
                Ok(done) => Toast::success(done),
                Err(why) => Toast::error("That didn't work").description(why),
            };
            toast(ui.ctx(), note);
        }
        self.keep_selection();
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.background);
        egui::Panel::top("top")
            .frame(Frame::new().inner_margin(Margin { left: 22, right: 18, top: 16, bottom: 12 }))
            .show_separator_line(false)
            .show(ui, |ui| self.top(ui, &t));
        if self.hub.engine.is_none() {
            self.no_engine(ui, &t);
        } else if self.page == 0 {
            let wide = ui.available_width() > 900.0;
            if let Some(c) = self.selected().cloned() {
                let w = ui.available_width();
                egui::Panel::right("detail")
                    .resizable(true)
                    .default_size(w * 0.54)
                    .size_range(340.0..=(w - if wide { 420.0 } else { 300.0 }))
                    .frame(Frame::new().inner_margin(Margin { left: 6, right: 18, top: 0, bottom: 18 }))
                    .show_separator_line(false)
                    .show(ui, |ui| self.detail(ui, &t, &c));
            }
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(Margin { left: 18, right: 8, top: 0, bottom: 0 }))
                .show(ui, |ui| self.containers(ui, &t));
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(Margin::symmetric(18, 0)))
                .show(ui, |ui| self.images(ui, &t));
        }
        self.dialog(ui);
        Toaster::new().show(ui);
    }

    fn selected(&self) -> Option<&Container> {
        self.hub.containers.iter().find(|c| Some(&c.id) == self.open.as_ref())
    }

    fn keep_selection(&mut self) {
        if self.selected().is_none() {
            self.open =
                self.hub.containers.iter().find(|c| c.is_up()).or(self.hub.containers.first()).map(|c| c.id.clone());
            self.follow();
        }
    }

    fn follow(&mut self) {
        if let Some(id) = self.open.clone() {
            self.hub.follow(&id);
        }
    }

    fn top(&mut self, ui: &mut Ui, t: &Theme) {
        ui.horizontal(|ui| {
            let (r, logo) = ui.allocate_exact_size(vec2(38.0, 30.0), Sense::hover());
            let swim = if logo.hovered() {
                ui.ctx().request_repaint();
                (ui.input(|i| i.time) as f32 * 9.0).sin()
            } else {
                0.0
            };
            look::fish(ui.painter(), r, t.accent, t.background, swim);
            ui.add_space(2.0);
            ui.label(RichText::new("Minnow").font(bold(21.0)).color(t.foreground));
            if let Some(e) = &self.hub.engine {
                ui.add_space(6.0);
                let up = self.hub.containers.iter().filter(|c| c.is_up()).count();
                let last = |f: fn(&History) -> Option<&f64>| self.hub.history.values().filter_map(f).sum::<f64>();
                let line = format!(
                    "{up} running    {:.0}% CPU    {}",
                    last(|h| h.cpu.back()),
                    bytes(last(|h| h.memory.back()))
                );
                let r = ui.label(RichText::new(line).font(text(13.5)).color(t.muted_foreground));
                tooltip(&r, format!("{} at {}", e.version, e.endpoint.label()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (sr, r) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                let r = r.on_hover_cursor(CursorIcon::PointingHand);
                let tip = if self.dark { "Day colours" } else { "Night colours" };
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                let behind = if r.hovered() || r.has_focus() { t.muted } else { t.background };
                ui.painter().circle_filled(sr.center(), 16.0, behind);
                look::sky(ui.painter(), sr.center(), !self.dark, t.muted_foreground, behind);
                tooltip(&r, tip);
                if r.clicked() {
                    self.dark = !self.dark;
                    look::theme(self.dark).install(ui.ctx());
                }
                if self.hub.engine.is_some() {
                    let r = ui.add(
                        Input::new(&mut self.search)
                            .placeholder("Find")
                            .icon(UiIcon::Search)
                            .clearable(true)
                            .width(190.0)
                            .id_salt("find"),
                    );
                    if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                        r.request_focus();
                    }
                    ui.add(SegmentedControl::new(&mut self.page, ["Containers", "Images"]));
                }
            });
        });
    }

    fn containers(&mut self, ui: &mut Ui, t: &Theme) {
        let q = self.search.trim().to_lowercase();
        let hit = |c: &&Container| {
            q.is_empty() || [&c.name, &c.image, &c.project].iter().any(|s| s.to_lowercase().contains(&q))
        };
        let list: Vec<Container> = self.hub.containers.iter().filter(hit).cloned().collect();
        if list.is_empty() {
            let (a, b) = if q.is_empty() {
                ("No containers yet", "Start one with docker run or docker compose up. It shows up here by itself.")
            } else {
                ("Nothing by that name", "Try part of a name, an image or a project.")
            };
            return note(ui, t, a, b);
        }
        self.arrow_keys(ui, &list);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut project = None;
            for c in &list {
                if project != Some(&c.project) {
                    if project.is_some() {
                        ui.add_space(12.0);
                    }
                    project = Some(&c.project);
                    let name = if c.project.is_empty() { "On their own" } else { &c.project };
                    ui.add_space(2.0);
                    ui.label(RichText::new(name).font(bold(13.0)).color(t.muted_foreground));
                }
                self.row(ui, t, c);
            }
            ui.add_space(18.0);
        });
    }

    fn arrow_keys(&mut self, ui: &Ui, list: &[Container]) {
        if ui.memory(|m| m.focused().is_some()) {
            return;
        }
        let step = ui.input(|i| i32::from(i.key_pressed(Key::ArrowDown)) - i32::from(i.key_pressed(Key::ArrowUp)));
        let at = list.iter().position(|c| Some(&c.id) == self.open.as_ref());
        if let (true, Some(at)) = (step != 0, at) {
            let to = (at as i32 + step).clamp(0, list.len() as i32 - 1) as usize;
            if to != at {
                self.open = Some(list[to].id.clone());
                self.follow();
            }
        }
    }

    fn row(&mut self, ui: &mut Ui, t: &Theme, c: &Container) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
        let on = self.open.as_ref() == Some(&c.id);
        let over = ui.rect_contains_pointer(r);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            self.open = Some(c.id.clone());
            self.follow();
        }
        if !ui.is_rect_visible(r) {
            return;
        }
        let p = ui.painter().clone();
        let fill = if on { t.card } else { with_alpha(t.card, if over { 0.6 } else { 0.0 }) };
        p.rect(
            r,
            t.corner(),
            fill,
            Stroke::new(1.0, if on { t.border } else { Color32::TRANSPARENT }),
            StrokeKind::Inside,
        );
        dot(&p, pos2(r.left() + 18.0, r.center().y), t, c);

        let (left, wide) = (r.left() + 36.0, r.width() > 430.0);
        let right = r.right() - 12.0;
        let up = c.is_up();
        // from the right: the button, then the load
        let button = Rect::from_center_size(pos2(right - 15.0, r.center().y), vec2(32.0, 32.0));
        if round(ui, button, t, !up, over || on, ("toggle", &c.id)).clicked() {
            self.toggle(c);
        }
        let mut stop = button.left() - 10.0;
        if let Some(h) = self.hub.history.get(&c.id).filter(|h| !h.cpu.is_empty()) {
            let cpu = h.cpu.back().copied().unwrap_or(0.0);
            let mem = h.memory.back().copied().unwrap_or(0.0);
            p.text(
                pos2(stop, r.center().y - 9.0),
                Align2::RIGHT_CENTER,
                format!("{cpu:.1}%"),
                mono(12.5),
                t.foreground,
            );
            p.text(pos2(stop, r.center().y + 9.0), Align2::RIGHT_CENTER, bytes(mem), mono(11.5), t.muted_foreground);
            stop -= 66.0;
            if wide {
                let area = Rect::from_min_max(pos2(stop - 78.0, r.top() + 14.0), pos2(stop, r.bottom() - 14.0));
                look::trend(&p, area, &newest(&h.cpu, 40), 40, 10.0, t.success);
                stop = area.left() - 10.0;
            }
        } else if !up {
            let color = if c.failed() { t.destructive } else { t.muted_foreground };
            let g = p.layout_no_wrap(short_status(&c.status), text(12.5), color);
            let w = g.size().x;
            p.galley(pos2(stop - w, r.center().y - g.size().y / 2.0), g, color);
            stop -= w + 12.0;
        }
        let clip = p.with_clip_rect(Rect::from_min_max(pos2(left, r.top()), pos2(stop, r.bottom())));
        let name = if c.project.is_empty() {
            c.name.as_str()
        } else {
            c.name.strip_prefix(&format!("{}-", c.project)).unwrap_or(&c.name)
        };
        let tone = if up { t.foreground } else { t.muted_foreground };
        let g = clip.text(pos2(left, r.center().y - 9.0), Align2::LEFT_CENTER, name, bold(15.0), tone);
        clip.text(pos2(left, r.center().y + 10.0), Align2::LEFT_CENTER, &c.image, text(12.5), t.muted_foreground);
        let mut x = g.right() + 8.0;
        for (host, _) in c.ports.iter().filter(|_| up) {
            let label = format!(":{host}");
            let galley = p.layout_no_wrap(label, mono(11.5), t.accent);
            let chip = Rect::from_min_size(pos2(x, r.center().y - 18.0), galley.size() + vec2(8.0, 4.0));
            if chip.right() > stop {
                break;
            }
            let resp = ui
                .interact(chip, ui.scope_id().with((&c.id, host)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                p.rect_filled(chip, CornerRadius::same(4), with_alpha(t.accent, 0.14));
            }
            tooltip(&resp, format!("Open localhost:{host}"));
            if resp.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("http://localhost:{host}")));
            }
            p.galley(chip.min + vec2(4.0, 2.0), galley, t.accent);
            x = chip.right() + 2.0;
        }
    }

    fn toggle(&self, c: &Container) {
        let (verb, done) = match (c.state.as_str(), c.is_up()) {
            ("paused", _) => ("unpause", "is running again"),
            (_, true) => ("stop", "stopped"),
            _ => ("start", "started"),
        };
        self.hub.act("POST", format!("/containers/{}/{verb}", c.id), format!("{} {done}", c.name));
    }

    fn detail(&mut self, ui: &mut Ui, t: &Theme, c: &Container) {
        Frame::new().fill(t.card).corner_radius(t.corner_scaled(1.4)).stroke(t.border_stroke()).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new().inner_margin(Margin { left: 20, right: 14, top: 14, bottom: 8 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 250.0).max(120.0));
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            egui::Label::new(RichText::new(&c.name).font(bold(19.0)).color(t.foreground)).truncate(),
                        );
                        let tone = if c.failed() { t.destructive } else { t.muted_foreground };
                        ui.add(egui::Label::new(RichText::new(&c.status).font(text(13.0)).color(tone)).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui.add(Button::icon_only(UiIcon::Trash).variant(ButtonVariant::Ghost).small());
                        tooltip(&r, "Remove");
                        if r.clicked() {
                            self.ask = Some(Ask::RemoveContainer(c.clone()));
                            self.ask_open = true;
                        }
                        if c.is_up() && ui.add(Button::new("Restart").variant(ButtonVariant::Outline).small()).clicked()
                        {
                            self.hub.act(
                                "POST",
                                format!("/containers/{}/restart", c.id),
                                format!("{} restarted", c.name),
                            );
                        }
                        let (label, variant) = match (c.state.as_str(), c.is_up()) {
                            ("paused", _) => ("Resume", ButtonVariant::Default),
                            (_, true) => ("Stop", ButtonVariant::Outline),
                            _ => ("Start", ButtonVariant::Default),
                        };
                        if ui.add(Button::new(label).variant(variant).small()).clicked() {
                            self.toggle(c);
                        }
                    });
                });
            });
            if let Some(h) = self.hub.history.get(&c.id).filter(|h| h.cpu.len() > 1) {
                Frame::new().inner_margin(Margin { left: 20, right: 16, top: 4, bottom: 12 }).show(ui, |ui| {
                    ui.columns(2, |cols| {
                        let cpu = format!("{:.1}%", h.cpu.back().unwrap_or(&0.0));
                        meter(&mut cols[0], t, "CPU", &cpu, &newest(&h.cpu, HISTORY), 10.0, t.success);
                        let mem = bytes(*h.memory.back().unwrap_or(&0.0));
                        meter(&mut cols[1], t, "Memory", &mem, &newest(&h.memory, HISTORY), 16e6, t.accent);
                    });
                });
            }
            self.log(ui, t);
        });
    }

    fn log(&self, ui: &mut Ui, t: &Theme) {
        let r = ui.available_rect_before_wrap();
        let round = (t.radius * 1.4) as u8;
        ui.painter().rect_filled(
            r.shrink2(vec2(1.0, 0.0)),
            CornerRadius { nw: 0, ne: 0, sw: round, se: round },
            look::INK,
        );
        let log = &self.hub.log;
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(16.0, 10.0))));
        if log.lines.is_empty() {
            let line = log.error.as_deref().unwrap_or("Nothing logged yet.");
            ui.label(RichText::new(line).font(mono(12.5)).color(look::INK_DIM));
            return;
        }
        // the edge fade takes the window's colour, which is wrong on the dark log
        ui.spacing_mut().scroll.fade.strength = 0.0;
        ui.visuals_mut().extreme_bg_color = look::INK;
        ui.visuals_mut().widgets.inactive.bg_fill = with_alpha(look::INK_DIM, 0.5);
        ui.visuals_mut().selection.bg_fill = with_alpha(t.accent, 0.45);
        ui.spacing_mut().item_spacing.y = 3.0;
        let font = mono(12.5);
        let height = ui.fonts_mut(|f| f.row_height(&font));
        egui::ScrollArea::both().id_salt(&log.id).auto_shrink(false).stick_to_bottom(true).show_rows(
            &mut ui,
            height,
            log.lines.len(),
            |ui, rows| {
                for i in rows {
                    let (err, line) = &log.lines[i];
                    ui.add(
                        egui::Label::new(RichText::new(line).font(font.clone()).color(if *err {
                            look::INK_ERROR
                        } else {
                            look::INK_TEXT
                        }))
                        .extend(),
                    );
                }
            },
        );
    }

    fn images(&mut self, ui: &mut Ui, t: &Theme) {
        let q = self.search.trim().to_lowercase();
        let list: Vec<_> =
            self.hub.images.iter().filter(|i| q.is_empty() || i.tag.to_lowercase().contains(&q)).cloned().collect();
        if list.is_empty() {
            return note(ui, t, "No images", "Images you pull or build show up here.");
        }
        let total: u64 = self.hub.images.iter().map(|i| i.size).sum();
        ui.label(RichText::new(format!("{} on disk", bytes(total as f64))).font(bold(13.0)).color(t.muted_foreground));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in &list {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                let over = ui.rect_contains_pointer(r);
                let p = ui.painter().clone();
                p.rect_filled(r, t.corner(), with_alpha(t.card, if over { 1.0 } else { 0.55 }));
                let used = self.hub.containers.iter().filter(|c| c.image == i.tag || c.image == i.id).count();
                let short = i.id.trim_start_matches("sha256:").get(..12).unwrap_or_default();
                let name = if i.tag.is_empty() { short } else { &i.tag };
                let y = r.center().y;
                p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 270.0, r.bottom()))).text(
                    pos2(r.left() + 16.0, y),
                    Align2::LEFT_CENTER,
                    name,
                    bold(14.5),
                    if i.tag.is_empty() { t.muted_foreground } else { t.foreground },
                );
                let use_line = match used {
                    0 => "not in use".to_owned(),
                    1 => "1 container".to_owned(),
                    n => format!("{n} containers"),
                };
                p.text(pos2(r.right() - 140.0, y), Align2::RIGHT_CENTER, use_line, text(13.0), t.muted_foreground);
                p.text(pos2(r.right() - 58.0, y), Align2::RIGHT_CENTER, bytes(i.size as f64), mono(12.5), t.foreground);
                let b = Rect::from_center_size(pos2(r.right() - 26.0, y), vec2(28.0, 28.0));
                if over && ui.put(b, Button::icon_only(UiIcon::Trash).variant(ButtonVariant::Ghost).small()).clicked() {
                    self.ask = Some(Ask::RemoveImage { id: i.id.clone(), name: name.to_owned() });
                    self.ask_open = true;
                }
            }
            ui.add_space(18.0);
        });
    }

    fn dialog(&mut self, ui: &mut Ui) {
        let Some(ask) = &self.ask else { return };
        let (title, body, path, done) = match ask {
            Ask::RemoveContainer(c) => (
                format!("Remove {}?", c.name),
                if c.is_up() {
                    "It is running, so it will be stopped first. Anything saved only inside it is lost."
                } else {
                    "Anything saved only inside it is lost. Volumes stay."
                },
                format!("/containers/{}?force=1", c.id),
                format!("{} removed", c.name),
            ),
            Ask::RemoveImage { id, name } => (
                format!("Remove {name}?"),
                "You can pull or build it again later.",
                format!("/images/{id}"),
                format!("{name} removed"),
            ),
        };
        let r =
            AlertDialog::new(&mut self.ask_open, title).description(body).confirm("Remove").destructive(true).show(ui);
        if r.confirmed {
            self.hub.act("DELETE", path, done);
            self.ask = None;
        } else if r.cancelled {
            self.ask = None;
        }
    }

    fn no_engine(&self, ui: &mut Ui, t: &Theme) {
        match &self.hub.problem {
            None => {}
            Some(why) => {
                let denied = why.to_lowercase().contains("permission denied");
                let hint = if denied {
                    "Your user may not use the Docker socket. On Linux, add it to the docker group, then sign in again."
                } else {
                    "Start Docker, OrbStack, Colima or Podman. Minnow connects by itself as soon as one is up."
                };
                note(ui, t, why, hint);
            }
        }
    }
}

/// A quiet message in the middle of an empty page.
fn note(ui: &mut Ui, t: &Theme, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        let (r, _) = ui.allocate_exact_size(vec2(84.0, 64.0), Sense::hover());
        look::fish(ui.painter(), r, with_alpha(t.muted_foreground, 0.35), t.background, 0.0);
        ui.add_space(10.0);
        ui.label(RichText::new(title).font(bold(18.0)).color(t.foreground));
        ui.label(RichText::new(body).font(text(14.0)).color(t.muted_foreground));
    });
}

fn dot(p: &egui::Painter, c: egui::Pos2, t: &Theme, of: &Container) {
    match of.state.as_str() {
        "running" => {
            p.circle_filled(c, 7.5, with_alpha(t.success, 0.18));
            p.circle_filled(c, 4.5, t.success);
        }
        "paused" | "restarting" => drop(p.circle_filled(c, 4.5, t.warning)),
        _ if of.failed() => drop(p.circle_filled(c, 4.5, t.destructive)),
        _ => drop(p.circle_stroke(c, 4.0, Stroke::new(1.5, t.muted_foreground))),
    }
}

/// The start / stop button of a row.
fn round(
    ui: &mut Ui,
    r: Rect,
    t: &Theme,
    start: bool,
    strong: bool,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> Response {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let label = if start { "Start" } else { "Stop" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.circle_filled(r.center(), 16.0, t.muted);
    }
    let tone =
        if resp.hovered() { t.foreground } else { with_alpha(t.muted_foreground, if strong { 1.0 } else { 0.55 }) };
    if start {
        look::play(p, r.center(), 5.5, tone);
    } else {
        look::stop(p, r.center(), 6.0, tone);
    }
    tooltip(&resp, label);
    resp
}

/// A name, the value now and the last minute and a half. The scale never goes below `least`, so an
/// idle container draws a flat line and not its noise.
fn meter(ui: &mut Ui, t: &Theme, name: &str, now: &str, values: &[f64], least: f64, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(text(13.0)).color(t.muted_foreground));
        ui.label(RichText::new(now).font(bold(14.0)).color(t.foreground));
    });
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    look::trend(ui.painter(), r, values, HISTORY, least, color);
}

/// The newest `n` readings.
fn newest(q: &std::collections::VecDeque<f64>, n: usize) -> Vec<f64> {
    q.iter().skip(q.len().saturating_sub(n)).copied().collect()
}

/// "Exited (1) 2 minutes ago" as "exit 1, 2 minutes ago".
fn short_status(s: &str) -> String {
    match s.strip_prefix("Exited (").and_then(|r| r.split_once(") ")) {
        Some(("0", ago)) => format!("done {}", ago.to_lowercase()),
        Some((code, ago)) => format!("exit {code}, {}", ago.to_lowercase()),
        None => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_are_short() {
        assert_eq!(short_status("Exited (0) 3 hours ago"), "done 3 hours ago");
        assert_eq!(short_status("Exited (137) About a minute ago"), "exit 137, about a minute ago");
        assert_eq!(short_status("Created"), "Created");
    }

    #[test]
    fn history_is_cut_to_the_newest() {
        let q = [1.0, 2.0, 3.0].into();
        assert_eq!(newest(&q, 5), [1.0, 2.0, 3.0]);
        assert_eq!(newest(&q, 2), [2.0, 3.0]);
    }
}
