use crate::locale::tr;
use crate::{theme::Theme, Action, Panel, Track};
use eframe::egui::{self, FontId as Font, *};

fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn label(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), typeface(size), color);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(r.left(), r.center().y - galley.size().y / 2.),
        galley,
        color,
    );
}
fn center(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32) {
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        typeface(size),
        color,
    );
}
fn typeface(size: f32) -> Font {
    if size >= 16. {
        Font::new(size, FontFamily::Name("Semibold".into()))
    } else if size >= 13. {
        Font::new(size + 0.5, FontFamily::Name("Medium".into()))
    } else {
        Font::proportional(size + 0.5)
    }
}
#[derive(Clone, Copy)]
enum Icon {
    Close,
    Down,
    Import,
    Plus,
    Minus,
    Check,
    Search,
    Arrow,
    Play,
    Pause,
    Back,
    Music,
    Shuffle,
    Loading,
}
fn draw(ui: &Ui, at: Pos2, icon: Icon, c: Color32) {
    let p = ui.painter();
    let pt = |x, y| at + vec2(x, y);
    let stroke = Stroke::new(1.65_f32, c);
    let line = |a, b| {
        p.line_segment([a, b], stroke);
    };
    match icon {
        Icon::Import => {
            line(pt(0., -6.), pt(0., 2.));
            line(pt(-3.5, -1.5), pt(0., 2.));
            line(pt(3.5, -1.5), pt(0., 2.));
            line(pt(-6., 3.), pt(-6., 6.));
            line(pt(6., 3.), pt(6., 6.));
            line(pt(-6., 6.), pt(6., 6.));
        }
        Icon::Down => {
            line(pt(-6., -2.), pt(0., 4.));
            line(pt(0., 4.), pt(6., -2.));
        }
        Icon::Close => {
            line(pt(-4., -4.), pt(4., 4.));
            line(pt(-4., 4.), pt(4., -4.))
        }
        Icon::Plus | Icon::Minus => {
            line(pt(-5., 0.), pt(5., 0.));
            if matches!(icon, Icon::Plus) {
                line(pt(0., -5.), pt(0., 5.))
            }
        }
        Icon::Check => {
            line(pt(-5., 0.), pt(-1., 4.));
            line(pt(-1., 4.), pt(6., -4.))
        }
        Icon::Back => {
            line(pt(6., 0.), pt(-6., 0.));
            line(pt(-1., -5.), pt(-6., 0.));
            line(pt(-1., 5.), pt(-6., 0.))
        }
        Icon::Search => {
            p.circle_stroke(pt(-1.5, -1.5), 5.5, stroke);
            line(pt(2.5, 2.5), pt(7., 7.))
        }
        Icon::Arrow => {
            line(pt(-6., 0.), pt(6., 0.));
            line(pt(1., -5.), pt(6., 0.));
            line(pt(1., 5.), pt(6., 0.))
        }
        Icon::Play => triangle(p, at, 1., 0.74, c),
        Icon::Pause => {
            for x in [-3., 3.] {
                p.rect_filled(Rect::from_center_size(pt(x, 0.), vec2(3., 12.)), 1, c);
            }
        }
        Icon::Loading => {
            for x in [-5., 0., 5.] {
                p.circle_filled(pt(x, 0.), 1.6, c);
            }
        }
        Icon::Shuffle => {
            for sign in [-1., 1.] {
                let y = sign * 5.;
                line(pt(3., y), pt(8., y));
                line(pt(5., y - 3.), pt(8., y));
                line(pt(5., y + 3.), pt(8., y));
                line(pt(-8., y), pt(-5., y));
            }
            line(pt(-5., 5.), pt(3., -5.));
            line(pt(-5., -5.), pt(-2.5, -2.));
            line(pt(1., 2.5), pt(3., 5.));
        }
        Icon::Music => {
            line(pt(-3., 4.), pt(-3., -5.));
            line(pt(-3., -5.), pt(6., -7.));
            line(pt(6., -7.), pt(6., 2.));
            for a in [pt(-5., 4.), pt(4., 2.)] {
                p.circle_filled(a, 2.7, c);
            }
        }
    }
}
fn button(ui: &Ui, t: Theme, r: Rect, icon: Icon, filled: bool, tip: &str) -> bool {
    let resp = ui
        .interact(r, ui.id().with((tip, r.center().x as i32)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    let hovered = resp.hovered();
    let fill = if filled {
        t.primary
    } else if hovered {
        t.hover
    } else {
        t.text.gamma_multiply(0.10)
    };
    ui.painter().rect_filled(
        r.shrink(if resp.is_pointer_button_down_on() {
            2.
        } else {
            0.
        }),
        t.radius.min(16),
        fill,
    );
    draw(ui, r.center(), icon, if filled { t.base } else { t.text });
    resp.clicked()
}
impl Panel {
    fn cover(&mut self, ui: &Ui, t: Theme, r: Rect, track: &Track) {
        self.request_cover(ui.ctx(), track);
        if let Some(id) = self.art.get(ui.ctx(), &self.runtime, &track.cover) {
            Image::new((id, r.size()))
                .corner_radius(t.radius.min(10))
                .paint_at(ui, r);
        } else {
            ui.painter().rect_filled(r, t.radius.min(10), t.hover);
            draw(ui, r.center(), Icon::Music, t.muted);
        }
    }
    fn header(&mut self, ui: &mut Ui, t: Theme) {
        let drag = ui.interact(area(4., 1., 112., 52.), ui.id().with("drag"), Sense::drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag)
        }
        Image::new((self.logo.id(), Vec2::splat(34.))).paint_at(ui, area(9., 12., 34., 34.));
        label(ui, area(46., 12., 74., 34.), "RIZE", 17., t.text);
        ui.painter().rect_filled(
            area(124., 12., 204., 34.),
            t.radius,
            t.text.gamma_multiply(0.10),
        );
        for (lib, r, name) in [
            (false, area(127., 15., 80., 28.), tr("Поиск")),
            (true, area(209., 15., 116., 28.), tr("Медиатека")),
        ] {
            let tab = ui
                .interact(r, ui.id().with(name), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if tab.clicked() {
                self.importing = false;
                self.preview.clear();
                self.import_job = None;
                self.library = lib;
                self.opened = false;
                self.focus = !lib;
                self.choosing = false;
                self.creating = false;
                self.pending = None;
                self.status.clear();
            }
            let active = self.library == lib;
            if active || tab.hovered() {
                ui.painter().rect_filled(
                    r,
                    t.radius.saturating_sub(2),
                    if active { t.primary } else { t.hover },
                );
            }
            center(ui, r, name, 13., if active { t.base } else { t.text });
        }
        if button(
            ui,
            t,
            area(340., 13., 30., 30.),
            Icon::Close,
            false,
            tr("Закрыть панель"),
        ) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close)
        }
    }
    fn import_form(&mut self, ui: &mut Ui, t: Theme) {
        label(
            ui,
            area(16., 58., 290., 34.),
            tr("Импорт плейлиста"),
            17.,
            t.text,
        );
        if button(
            ui,
            t,
            area(340., 60., 30., 30.),
            Icon::Close,
            false,
            tr("Отменить импорт"),
        ) {
            self.importing = false;
            self.preview.clear();
            self.import_job = None;
            self.status.clear();
            return;
        }
        if self.import_job.is_some() {
            center(
                ui,
                area(16., 132., 352., 54.),
                tr("Читаю плейлист…"),
                14.,
                t.text,
            );
            return;
        }
        let action = |ui: &Ui, y: f32, txt: &str, active: bool| {
            let r = area(14., y, 356., 36.);
            let resp = ui
                .interact(r, ui.id().with(txt), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(
                r,
                t.radius,
                if active {
                    t.primary
                } else {
                    t.text
                        .gamma_multiply(if resp.hovered() { 0.22 } else { 0.12 })
                },
            );
            center(ui, r, txt, 13., if active { t.base } else { t.text });
            resp.clicked()
        };
        if !self.preview.is_empty() {
            let count: usize = self.preview.iter().map(|(_, v)| v.len()).sum();
            label(
                ui,
                area(17., 95., 348., 26.),
                &format!("{} {count}", tr("Треков")),
                13.,
                t.muted,
            );
            ui.put(
                area(16., 128., 352., 34.),
                TextEdit::singleline(&mut self.preview[0].0)
                    .margin(8)
                    .char_limit(80)
                    .hint_text(tr("Название")),
            );
            for (i, item) in self.preview[0].1.iter().take(2).enumerate() {
                label(
                    ui,
                    area(18., 170. + i as f32 * 23., 344., 22.),
                    &format!("{} · {}", item.title, item.artist),
                    12.,
                    t.text,
                );
            }
            if action(ui, 228., tr("Сохранить в медиатеку"), true) {
                let mut lists = self.lists.clone();
                let name = crate::imports::merge(&mut lists, self.preview.clone());
                if self.commit(lists) {
                    self.selected = name;
                    self.opened = self.library;
                    self.importing = false;
                    self.preview.clear();
                    self.status.clear();
                    self.import_text.clear();
                }
            }
            return;
        }
        label(
            ui,
            area(16., 93., 350., 20.),
            "Spotify · Apple Music · YouTube Music",
            12.,
            t.muted,
        );
        label(
            ui,
            area(16., 113., 350., 20.),
            tr("Яндекс Музыка · Deezer · SoundCloud"),
            12.,
            t.muted,
        );
        let field = area(14., 142., 356., 40.);
        ui.painter()
            .rect_filled(field, t.radius, t.text.gamma_multiply(0.12));
        let resp = ui.put(
            field.shrink(9.),
            TextEdit::singleline(&mut self.import_text)
                .frame(false)
                .font(Font::proportional(14.))
                .hint_text(RichText::new(tr("Вставь ссылку на плейлист")).color(t.muted)),
        );
        if self.focus {
            resp.request_focus();
            self.focus = false
        }
        if action(ui, 192., tr("Загрузить плейлист"), true)
            || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            self.start_import(ui.ctx().clone())
        }
    }
    fn library_actions(&mut self, ui: &Ui, t: Theme) {
        for (x, icon, title) in [
            (14., Icon::Plus, tr("Создать")),
            (196., Icon::Import, tr("Импортировать")),
        ] {
            let rect = area(x, 58., 174., 42.);
            let resp = ui
                .interact(rect, ui.id().with(title), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(
                rect,
                t.radius,
                t.text
                    .gamma_multiply(if resp.hovered() { 0.22 } else { 0.12 }),
            );
            let title_width = ui
                .painter()
                .layout_no_wrap(title.into(), typeface(13.), t.text)
                .size()
                .x;
            draw(
                ui,
                rect.center() - vec2(title_width / 2. + 5., 0.),
                icon,
                t.primary,
            );
            center(ui, rect.translate(vec2(11., 0.)), title, 13., t.text);
            if resp.clicked() {
                self.creating = matches!(icon, Icon::Plus);
                self.importing = !self.creating;
                self.focus = true;
                self.status.clear()
            }
        }
    }
    fn library_rows(&mut self, ui: &mut Ui, t: Theme) {
        let mut selected = None;
        let lists: Vec<_> = self
            .lists
            .iter()
            .filter(|(k, v)| k.as_str() != "Избранное" || !v.is_empty())
            .map(|(k, v)| (k.clone(), v.len(), v.first().cloned()))
            .collect();
        ui.spacing_mut().item_spacing.y = 2.;
        ScrollArea::vertical()
            .id_salt("playlists")
            .show_rows(ui, 50., lists.len(), |ui, range| {
                for i in range {
                    let (name, n, first) = &lists[i];
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::click());
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, t.radius, t.text.gamma_multiply(0.1));
                    }
                    let art =
                        Rect::from_center_size(r.left_center() + vec2(24., 0.), Vec2::splat(34.));
                    if let Some(item) = first {
                        self.cover(ui, t, art, item)
                    } else {
                        ui.painter()
                            .rect_filled(art, t.radius, t.text.gamma_multiply(0.12));
                        draw(ui, art.center(), Icon::Music, t.primary);
                    }
                    label(
                        ui,
                        r.with_min_x(r.left() + 56.).with_max_x(r.right() - 74.),
                        tr(name),
                        14.,
                        t.text,
                    );
                    label(
                        ui,
                        r.with_min_x(r.right() - 64.),
                        &n.to_string(),
                        12.,
                        t.muted,
                    );
                    draw(ui, r.right_center() - vec2(17., 0.), Icon::Arrow, t.muted);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        selected = Some(name.clone())
                    }
                }
            });
        if let Some(name) = selected {
            self.selected = name;
            self.opened = true
        }
    }
    fn input(&mut self, ui: &mut Ui, t: Theme) {
        let r = area(14., 58., 356., 42.);
        ui.painter()
            .rect_filled(r, t.radius, t.text.gamma_multiply(0.10));
        if self.choosing {
            label(
                ui,
                area(28., 58., 292., 42.),
                if self.pending.is_some() {
                    tr("Добавить в плейлист")
                } else {
                    tr("Выбрать плейлист")
                },
                14.,
                t.text,
            );
            if button(
                ui,
                t,
                area(334., 64., 30., 30.),
                Icon::Close,
                false,
                tr("Отмена"),
            ) {
                self.choosing = false;
                self.pending = None
            }
            return;
        }
        if self.library && !self.creating {
            draw(ui, pos2(35., 79.), Icon::Back, t.primary);
            label(
                ui,
                area(56., 58., 267., 42.),
                tr(&self.selected),
                14.,
                t.text,
            );
            let rows = &self.lists[&self.selected];
            if rows.len() > 1
                && button(
                    ui,
                    t,
                    area(334., 64., 30., 30.),
                    Icon::Shuffle,
                    false,
                    tr("Перемешать и включить"),
                )
            {
                use rand::seq::SliceRandom;
                let mut queue = rows.clone();
                queue.shuffle(&mut rand::rng());
                let _ = self.commands.send(Action::Queue(queue, 0));
            }
            if ui
                .interact(r.with_max_x(328.), ui.id().with("back"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.opened = false;
            }
            return;
        }
        draw(
            ui,
            pos2(35., 79.),
            if self.creating {
                Icon::Music
            } else {
                Icon::Search
            },
            t.muted,
        );
        let hint = if self.creating {
            tr("Название плейлиста")
        } else {
            tr("Трек или исполнитель")
        };
        let value = if self.creating {
            &mut self.new_name
        } else {
            &mut self.query
        };
        let edit = ui.put(
            area(54., 65., 268., 28.),
            TextEdit::singleline(value)
                .font(Font::proportional(14.))
                .id_salt(hint)
                .frame(false)
                .margin(Margin::symmetric(0, 5))
                .char_limit(if self.creating { 26 } else { 160 })
                .hint_text(RichText::new(hint).color(t.muted)),
        );
        if self.focus {
            self.focus = false;
            edit.request_focus()
        }
        let go = if self.creating {
            button(
                ui,
                t,
                area(334., 64., 30., 30.),
                Icon::Check,
                true,
                tr("Создать"),
            )
        } else {
            button(
                ui,
                t,
                area(334., 64., 30., 30.),
                Icon::Arrow,
                true,
                tr("Найти"),
            )
        };
        if go || (edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
            if self.creating {
                let name = self.new_name.trim().to_owned();
                if !name.is_empty() {
                    let mut next = self.lists.clone();
                    next.entry(name.clone()).or_default();
                    if self.commit(next) {
                        self.selected = name;
                        self.opened = self.library;
                        self.creating = false;
                        self.new_name.clear();
                        if let Some(track) = self.pending.take() {
                            self.change(track, false)
                        }
                    }
                }
            } else {
                self.find(ui.ctx().clone(), false)
            }
        } else if edit.changed() && !self.creating {
            self.find(ui.ctx().clone(), true);
        }
    }
    fn picker(&mut self, ui: &mut Ui, t: Theme) {
        let mut choice = None;
        ScrollArea::vertical().id_salt("lists").show(ui, |ui| {
            for name in self.lists.keys() {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, t.radius, t.surface);
                }
                label(ui, r.shrink2(vec2(12., 0.)), tr(name), 14., t.text);
                if *name == self.selected {
                    draw(ui, r.right_center() - vec2(20., 0.), Icon::Check, t.primary)
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    choice = Some(name.clone())
                }
            }
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
            ui.painter().rect_filled(r, t.radius, t.surface);
            center(ui, r, tr("+  Новый плейлист"), 13., t.primary);
            if resp.clicked() {
                self.choosing = false;
                self.creating = true;
                self.focus = true
            }
        });
        if let Some(name) = choice {
            self.selected = name;
            self.opened = self.library;
            self.choosing = false;
            if let Some(track) = self.pending.take() {
                self.change(track, false)
            }
        }
    }
    fn rows(&mut self, ui: &mut Ui, t: Theme) {
        if self.choosing {
            self.picker(ui, t);
            return;
        }
        let len = if self.library {
            self.lists[&self.selected].len()
        } else {
            self.results.len()
        };
        if len == 0 {
            if self.searching && !self.library {
                center(ui, ui.max_rect(), tr("Поиск…"), 13., t.muted)
            } else if self.library {
                center(ui, ui.max_rect(), tr("Пока нет треков"), 13., t.muted)
            }
            return;
        }
        ui.spacing_mut().item_spacing.y = 2.;
        ScrollArea::vertical()
            .id_salt((
                self.library,
                &self.selected,
                self.results.first().map(|t| &t.id),
            ))
            .show_rows(ui, 58., len, |ui, range| {
                for i in range {
                    let track = if self.library {
                        &self.lists[&self.selected][i]
                    } else {
                        &self.results[i]
                    }
                    .clone();
                    ui.push_id(i, |ui| {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
                        let row = ui
                            .interact(
                                r.with_max_x(r.right() - 42.),
                                ui.id().with("play"),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        let current = self.state.track.as_ref().is_some_and(|v| v.id == track.id);
                        if row.hovered() || current {
                            ui.painter()
                                .rect_filled(r, t.radius, t.text.gamma_multiply(0.12));
                        }
                        let cover =
                            Rect::from_center_size(r.left_center() + vec2(27., 0.), vec2(44., 44.));
                        self.cover(ui, t, cover, &track);
                        if row.hovered() || current {
                            ui.painter().rect_filled(
                                cover,
                                t.radius.min(10),
                                t.base.gamma_multiply(0.64),
                            );
                            draw(
                                ui,
                                cover.center(),
                                if current && self.state.loading {
                                    Icon::Loading
                                } else if current && !self.state.paused {
                                    Icon::Pause
                                } else {
                                    Icon::Play
                                },
                                t.text,
                            );
                        }
                        let text = area(r.left() + 60., r.top() + 7., r.width() - 111., 22.);
                        label(
                            ui,
                            text,
                            &track.title,
                            14.,
                            if current { t.primary } else { t.text },
                        );
                        let artist = text.translate(vec2(0., 21.));
                        label(
                            ui,
                            artist.with_max_x(artist.right() - 56.),
                            &track.artist,
                            12.,
                            t.muted,
                        );
                        if track.duration > 0 {
                            label(
                                ui,
                                artist.with_min_x(artist.right() - 48.),
                                &format!("{}:{:02}", track.duration / 60, track.duration % 60),
                                12.,
                                t.muted,
                            )
                        }
                        if row.clicked() {
                            let cmd = if current {
                                Action::Toggle
                            } else {
                                let queue = if self.library {
                                    &self.lists[&self.selected]
                                } else {
                                    &self.results
                                };
                                Action::Queue(queue.clone(), i)
                            };
                            let _ = self.commands.send(cmd);
                        }
                        row.on_hover_text(&track.title);
                        let saved = self.lists[&self.selected].iter().any(|v| v.id == track.id);
                        let icon = if self.library {
                            Icon::Minus
                        } else if saved {
                            Icon::Check
                        } else {
                            Icon::Plus
                        };
                        let tip = if self.library {
                            tr("Убрать из плейлиста")
                        } else {
                            tr("Добавить в плейлист")
                        };
                        if button(
                            ui,
                            t,
                            Rect::from_center_size(
                                r.right_center() - vec2(20., 0.),
                                vec2(28., 28.),
                            ),
                            icon,
                            false,
                            tip,
                        ) {
                            if self.library {
                                self.change(track, true)
                            } else {
                                self.pending = Some(track);
                                self.choosing = true
                            }
                        }
                    });
                    if self.library && self.lists[&self.selected].len() != len {
                        break;
                    }
                }
            });
    }
}

impl eframe::App for Panel {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
}
impl Panel {
    pub(super) fn draw(&mut self, ctx: &Context) {
        self.poll(ctx);
        let t = self.shell.current(ctx);
        let size = Vec2::from(crate::WINDOW);
        if (ctx.content_rect().size() - size).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.controls.expanded {
                self.controls.expanded = false;
            } else if self.importing {
                self.importing = false;
                self.preview.clear();
                self.import_job = None;
                self.status.clear()
            } else if self.creating || self.choosing {
                self.creating = false;
                self.choosing = false;
                self.pending = None
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(t.bg)
                    .corner_radius(t.radius)
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                if self.controls.expanded {
                    if let Some(track) = self.state.track.clone() {
                        self.expanded_player(ui, t, &track);
                        return;
                    }
                }
                self.header(ui, t);
                let mut bottom = crate::WINDOW[1] - 14.;
                if let Some(track) = self.state.track.clone().filter(|_| !self.importing) {
                    self.transport(ui, t, &track, bottom - 60.);
                    bottom -= 68.;
                }
                let status = if self.state.error.is_empty() || self.importing {
                    &self.status
                } else {
                    tr(&self.state.error)
                };
                if !status.is_empty() {
                    bottom -= 30.;
                    label(
                        ui,
                        area(17., bottom + 4., 350., 26.),
                        tr(status),
                        12.,
                        t.text,
                    );
                }
                if self.importing {
                    self.import_form(ui, t);
                    return;
                }
                let home = self.library && !self.opened && !self.creating && !self.choosing;
                if home {
                    self.library_actions(ui, t)
                } else {
                    self.input(ui, t)
                }
                if self.creating {
                    return;
                }
                // Keep a dedicated strip for the volume flyout to the right of row actions.
                let list_width = if self.state.track.is_some() {
                    326.
                } else {
                    356.
                };
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(area(14., 109., list_width, bottom - 109.))
                        .layout(Layout::top_down(Align::Min)),
                );
                child.set_clip_rect(child.max_rect());
                // Reserve a gutter. The scrollbar must never overlay a row action.
                let scroll = &mut child.spacing_mut().scroll;
                scroll.floating = false;
                scroll.bar_width = 4.;
                scroll.bar_inner_margin = 6.;
                scroll.bar_outer_margin = 1.;
                scroll.handle_min_length = 24.;
                if home {
                    self.library_rows(&mut child, t)
                } else {
                    self.rows(&mut child, t)
                }
            });
    }
}

#[derive(Default)]
pub(super) struct Controls {
    expanded: bool,
    synced_at: f64,
    hover_until: f64,
    scrolling: f32,
    level: Option<u8>,
    before_mute: u8,
    sent: f64,
}

impl Controls {
    pub fn new(expanded: bool) -> Self {
        Self {
            expanded,
            ..Self::default()
        }
    }
    pub fn sync(&mut self, ctx: &Context, state: &crate::media::State) {
        self.synced_at = ctx.input(|i| i.time);
        if state.track.is_none() {
            self.expanded = false;
        }
    }
}

// Round the three corners without rounding the straight edges of the glyph.
fn triangle(p: &Painter, at: Pos2, dir: f32, k: f32, color: Color32) {
    let pts = [vec2(-7., -10.), vec2(10.5, 0.), vec2(-7., 10.)];
    let mut path = Vec::new();
    for i in 0..3 {
        let v = pts[i];
        let start = v + (pts[(i + 2) % 3] - v) * 0.19;
        let end = v + (pts[(i + 1) % 3] - v) * 0.19;
        for j in 0..=5 {
            let a = j as f32 / 5.;
            let pt = start * (1. - a).powi(2) + v * (2. * a * (1. - a)) + end * a * a;
            path.push(at + vec2(pt.x * dir, pt.y) * k);
        }
    }
    p.add(Shape::convex_polygon(path, color, Stroke::NONE));
}
fn heart(p: &Painter, at: Pos2, filled: bool, k: f32) {
    let mut points = vec![];
    for side in [1., -1.] {
        for i in 0..32 {
            let t = if side > 0. {
                i as f32 / 32.
            } else {
                1. - i as f32 / 32.
            };
            let u = 1. - t;
            let pt = vec2(0., -4.) * u.powi(3)
                + vec2(7. * side, -13.) * (3. * u * u * t)
                + vec2(16. * side, -2.) * (3. * u * t * t)
                + vec2(0., 8.5) * t.powi(3);
            points.push(at + pt * k);
        }
    }
    if filled {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(at, Color32::WHITE);
        for &pt in &points {
            mesh.colored_vertex(pt, Color32::WHITE);
        }
        for i in 0..64 {
            mesh.add_triangle(0, i + 1, (i + 1) % 64 + 1)
        }
        p.add(Shape::mesh(mesh));
    }
    p.add(Shape::closed_line(
        points,
        Stroke::new(if filled { 1_f32 } else { 1.65 }, Color32::WHITE),
    ));
}
fn speaker(p: &Painter, at: Pos2, volume: u8) {
    let ink = Color32::WHITE;
    let point = |x, y| at + vec2(x, y);
    p.rect_filled(Rect::from_center_size(point(-6., 0.), vec2(5., 7.)), 1, ink);
    p.add(Shape::convex_polygon(
        vec![
            point(-5., -3.),
            point(0., -7.),
            point(0., 7.),
            point(-5., 3.),
        ],
        ink,
        Stroke::NONE,
    ));
    if volume == 0 {
        for s in [-1., 1.] {
            p.line_segment(
                [point(3., -2.5 * s), point(8., 2.5 * s)],
                Stroke::new(1.6_f32, ink),
            );
        }
    } else {
        for radius in [5., 8.5] {
            if volume < 50 && radius > 6. {
                continue;
            }
            let arc = (0..=12)
                .map(|i| {
                    let a = (i as f32 - 6.) * 0.125;
                    point(radius * a.cos(), radius * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.6_f32, ink)));
        }
    }
}
impl Panel {
    fn volume(&mut self, ui: &Ui, at: Pos2) {
        let now = ui.input(|i| i.time);
        let level = self.controls.level.or(self.state.volume).unwrap_or(100);
        let response = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(36.)),
                ui.id().with("volume"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        speaker(ui.painter(), at, level);
        let zone = area(at.x - 17., at.y - 132., 34., 151.);
        let over = ui.input(|i| i.pointer.hover_pos().is_some_and(|p| zone.contains(p)));
        let mut requested = None;
        if response.clicked() {
            if level > 0 {
                self.controls.before_mute = level;
                requested = Some(0)
            } else {
                requested = Some(if self.controls.before_mute == 0 {
                    100
                } else {
                    self.controls.before_mute
                })
            }
        }
        if response.hovered() || (over && now < self.controls.hover_until) {
            self.controls.hover_until = now + 0.32;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(330));
        }
        let drag_id = ui.id().with("volume-track");
        let open = now < self.controls.hover_until || ui.ctx().is_being_dragged(drag_id);
        let fade = ui
            .ctx()
            .animate_bool_with_time(drag_id.with("fade"), open, 0.12);
        if fade > 0. {
            let r = area(at.x - 15., at.y - 132., 30., 112.);
            let drag = ui
                .interact(r, drag_id, Sense::click_and_drag())
                .on_hover_and_drag_cursor(CursorIcon::PointingHand);
            if drag.dragged() {
                self.controls.hover_until = now + 0.32;
            }
            let top = r.top() + 12.;
            let bottom = r.bottom() - 12.;
            if let Some(pt) = drag.interact_pointer_pos() {
                requested =
                    Some((((bottom - pt.y) / (bottom - top)).clamp(0., 1.) * 100.).round() as u8);
            }
            if over {
                let scroll = ui.input_mut(|i| {
                    let delta = i.raw_scroll_delta.y;
                    i.smooth_scroll_delta = Vec2::ZERO;
                    delta
                });
                if scroll != 0. {
                    self.controls.scrolling += scroll / 8.;
                    let steps = self.controls.scrolling.trunc();
                    self.controls.scrolling -= steps;
                    if steps != 0. {
                        requested = Some((level as f32 + steps).clamp(0., 100.) as u8)
                    }
                }
            }
            let p = ui.painter();
            let x = at.x;
            let v = requested.unwrap_or(level);
            let y = bottom - (bottom - top) * v as f32 / 100.;
            let white = Color32::WHITE.gamma_multiply(fade);
            p.rect_filled(
                r.shrink2(vec2(4., 0.)),
                11,
                Color32::from_black_alpha((172. * fade) as u8),
            );
            p.rect_filled(
                area(x - 2., top, 4., bottom - top),
                2,
                Color32::from_white_alpha((60. * fade) as u8),
            );
            if y < bottom {
                p.rect_filled(area(x - 2., y, 4., bottom - y), 2, white);
            }
            p.circle_filled(pos2(x, y), if drag.dragged() { 5.5 } else { 4.5 }, white);
        }
        if let Some(value) = requested {
            self.controls.level = Some(value)
        }
        if let Some(value) = self.controls.level {
            if now - self.controls.sent > 0.045 {
                let _ = self.commands.send(Action::Volume(value));
                self.controls.sent = now;
                self.controls.level = None;
                self.state.volume = Some(value);
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(46))
            }
        }
    }
    fn expanded_player(&mut self, ui: &Ui, t: Theme, track: &Track) {
        let p = ui.painter();
        let bounds = ui.max_rect();
        if let Some(id) = self.art.blur(&track.cover) {
            Image::new((id, bounds.size()))
                .tint(Color32::from_white_alpha(144))
                .corner_radius(t.radius)
                .paint_at(ui, bounds);
        }
        p.rect_filled(bounds, t.radius, Color32::from_black_alpha(132));
        let ink = Theme {
            text: Color32::WHITE,
            hover: Color32::from_white_alpha(46),
            ..t
        };
        if button(
            ui,
            ink,
            area(14., 13., 32., 32.),
            Icon::Down,
            false,
            tr("Свернуть плеер"),
        ) {
            self.controls.expanded = false;
            ui.ctx().request_repaint();
        }
        if button(
            ui,
            ink,
            area(338., 13., 32., 32.),
            Icon::Close,
            false,
            tr("Закрыть панель"),
        ) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        let drag = ui.interact(
            area(50., 0., 284., 225.),
            ui.id().with("drag-art"),
            Sense::drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let cover = area(92., 18., 200., 200.);
        if let Some(id) = self.art.large(ui.ctx(), &self.runtime, &track.cover) {
            Image::new((id, cover.size()))
                .corner_radius(t.radius.min(18))
                .paint_at(ui, cover);
        } else {
            self.cover(ui, ink, cover, track);
        }
        let detail = if self.state.loading {
            tr("Загрузка…")
        } else if !self.state.error.is_empty() {
            tr(&self.state.error)
        } else {
            &track.artist
        };
        for (text, y, size, color) in [
            (track.title.as_str(), 241., 19., Color32::WHITE),
            (detail, 265., 13., Color32::from_white_alpha(195)),
        ] {
            let mut job =
                egui::text::LayoutJob::simple_singleline(text.into(), typeface(size), color);
            job.wrap.max_width = 282.;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = p.layout_job(job);
            let r = Rect::from_center_size(pos2(192., y), galley.size());
            if galley.elided {
                ui.interact(r, ui.id().with(y as i32), Sense::hover())
                    .on_hover_text(text);
            }
            p.galley(r.min, galley, color);
        }
        self.timeline(ui, track);
        self.transport_buttons(ui, track, 343., true);
    }

    fn timeline(&mut self, ui: &Ui, track: &Track) {
        let duration = track.duration;
        if duration == 0 {
            return;
        }
        let active = !self.state.loading && self.state.error.is_empty();
        let playing = active && !self.state.paused;
        let now = ui.input(|i| i.time);
        let elapsed = if playing {
            now - self.controls.synced_at
        } else {
            0.
        };
        let mut seconds =
            (self.state.position_us as f64 / 1e6 + elapsed).clamp(0., duration as f64);
        let r = area(63., 286., 258., 24.);
        let mut hover = false;
        if active {
            let (hovered, preview, commit) = seek_input(ui, r, &track.id);
            hover = hovered;
            if let Some(ratio) = preview {
                seconds = ratio * duration as f64;
                if commit {
                    let _ = self.commands.send(Action::Position((seconds * 1e6) as i64));
                }
            }
        }
        if playing && seconds < duration as f64 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        let p = ui.painter();
        let x = r.left() + r.width() * (seconds / duration as f64) as f32;
        let line = r.shrink2(vec2(0., 10.));
        p.rect_filled(line, 2, Color32::from_white_alpha(65));
        p.rect_filled(line.with_max_x(x), 2, Color32::WHITE);
        if active {
            p.circle_filled(
                pos2(x, r.center().y),
                if hover { 6. } else { 4. },
                Color32::WHITE,
            );
        }
        for (x, time) in [(12., seconds as u64), (326., duration)] {
            if x == 326. && now < self.controls.hover_until {
                continue;
            }
            center(
                ui,
                area(x, r.top(), 46., r.height()),
                &format!("{}:{:02}", time / 60, time % 60),
                11.,
                Color32::from_white_alpha(215),
            );
        }
    }
    fn transport(&mut self, ui: &Ui, t: Theme, track: &Track, y: f32) {
        let rect = area(14., y, 356., 60.);
        let p = ui.painter();
        let white = Color32::WHITE;
        let secondary = Color32::from_white_alpha(202);
        let radius = t.radius.min(22);
        p.rect_filled(rect, radius, Color32::from_black_alpha(170));
        if let Some(id) = self.art.blur(&track.cover) {
            Image::new((id, rect.size()))
                .uv(area(0., 0.25, 1., 0.50))
                .tint(Color32::from_white_alpha(160))
                .corner_radius(radius)
                .paint_at(ui, rect);
        }
        p.rect_filled(rect, radius, Color32::from_black_alpha(103));
        self.cover(ui, t, area(22., y + 9., 42., 42.), track);
        let text = area(73., y + 9., 109., 42.);
        label(ui, text.with_max_y(y + 31.), &track.title, 13., white);
        label(
            ui,
            text.with_min_y(y + 30.),
            if self.state.loading {
                tr("Загрузка…")
            } else {
                &track.artist
            },
            12.,
            secondary,
        );
        if ui
            .interact(
                area(19., y + 4., 163., 52.),
                ui.id().with("open-player"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{} · {}\n{}",
                track.artist,
                track.title,
                tr("Развернуть плеер")
            ))
            .clicked()
        {
            self.controls.expanded = true;
            ui.ctx().request_repaint();
        }
        self.transport_buttons(ui, track, y + 30., false);
    }

    fn transport_buttons(&mut self, ui: &Ui, track: &Track, middle: f32, expanded: bool) {
        let p = ui.painter();
        let white = Color32::WHITE;
        let [previous, toggle, next, like, volume] = if expanded {
            [132., 192., 252., 40., 344.]
        } else {
            [201., 239., 277., 315., 352.]
        };
        self.volume(ui, pos2(volume, middle));
        for (x, cmd, tip, enabled, dir) in [
            (
                previous,
                Action::Previous,
                tr("Предыдущий"),
                self.state.previous,
                -1.,
            ),
            (
                toggle,
                Action::Toggle,
                if self.state.paused {
                    tr("Воспроизвести")
                } else {
                    tr("Пауза")
                },
                !self.state.loading,
                0.,
            ),
            (next, Action::Next, tr("Следующий"), self.state.next, 1.),
        ] {
            let at = pos2(x, middle);
            let mut scale = 0.87;
            if enabled {
                let resp = ui
                    .interact(
                        Rect::from_center_size(at, vec2(35., 38.)),
                        ui.id().with(("transport", x as i32)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(tip);
                if resp.clicked() {
                    let _ = self.commands.send(cmd);
                }
                if resp.is_pointer_button_down_on() {
                    scale = 0.78
                } else if resp.hovered() {
                    scale = 0.99
                }
            }
            if expanded {
                scale *= 1.28;
            }
            let c = if enabled {
                white
            } else {
                Color32::from_white_alpha(85)
            };
            if dir != 0. {
                triangle(p, at - vec2(1.8 * dir, 0.), dir, scale, c);
                p.rect_filled(
                    Rect::from_center_size(at + vec2(8. * dir * scale, 0.), vec2(3.4, 18.) * scale),
                    2,
                    c,
                );
            } else if self.state.loading {
                for dx in [-7., 0., 7.] {
                    p.circle_filled(at + vec2(dx, 0.), 2., white);
                }
            } else if self.state.paused {
                triangle(p, at, 1., 1.28 * scale, c)
            } else {
                for dx in [-5.4, 5.4] {
                    p.rect_filled(
                        Rect::from_center_size(at + vec2(dx * scale, 0.), vec2(6.5, 22.) * scale),
                        2,
                        c,
                    );
                }
            }
        }
        let liked = self.lists["Избранное"].iter().any(|v| v.id == track.id);
        let at = pos2(like, middle);
        let resp = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(34.)),
                ui.id().with("like"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if liked {
                tr("Убрать из избранного")
            } else {
                tr("В избранное")
            });
        heart(p, at, liked, if resp.hovered() { 1.03 } else { 0.9 });
        if resp.clicked() {
            let mut lists = self.lists.clone();
            let fav = lists.get_mut("Избранное").unwrap();
            if liked {
                fav.retain(|v| v.id != track.id)
            } else {
                fav.push(track.clone())
            }
            self.commit(lists);
        }
    }
}

// Each seek reopens the decoder. Preview while dragging and commit on release.
fn seek_input(ui: &Ui, r: Rect, id: &str) -> (bool, Option<f64>, bool) {
    let response = ui
        .interact(r, ui.id().with(("seek", id)), Sense::click_and_drag())
        .on_hover_and_drag_cursor(CursorIcon::PointingHand);
    let ratio = response
        .interact_pointer_pos()
        .map(|pos| ((pos.x - r.left()) / r.width()).clamp(0., 1.) as f64);
    (
        response.hovered() || response.dragged(),
        ratio,
        response.clicked() || response.drag_stopped(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_only_on_release() {
        let ctx = Context::default();
        let frame = |x: f32, pressed: Option<bool>| {
            let pos = pos2(x, 25.);
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let (_, ratio, commit) = seek_input(ui, area(10., 10., 200., 30.), "track");
                        result = Some((ratio, commit));
                    });
                },
            );
            result.unwrap()
        };
        frame(20., None);
        frame(20., Some(true));
        assert_eq!(frame(110., None), (Some(0.5), false));
        assert_eq!(frame(230., Some(false)), (Some(1.), true));
        frame(60., Some(true));
        assert_eq!(frame(60., Some(false)), (Some(0.25), true));
    }
}
