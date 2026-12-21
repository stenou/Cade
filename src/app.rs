use crate::config::{self, Config};
use crate::input::{Action, Gamepads, Keyboard};
use crate::launcher::{self, ExitInfo, Power};
use crate::library::{self, Game, LoadMsg};
use crate::setup::{Outcome, SetupForm};
use crate::state::{self, State};
use eframe::egui::{
    self, pos2, Align, Align2, Color32, FontId, Key, Layout, RichText, Sense, Stroke, Vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(255, 196, 0);
const DIM: Color32 = Color32::from_rgb(140, 140, 160);
const WARN: Color32 = Color32::from_rgb(255, 120, 90);
const ROW_HEIGHT: f32 = 30.0;
const TOAST_TIME: Duration = Duration::from_secs(4);

fn search_id() -> egui::Id {
    egui::Id::new("cade-search")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Favorites,
    Recent,
}

const FILTERS: [Filter; 3] = [Filter::All, Filter::Favorites, Filter::Recent];

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Filter::All => "All games",
            Filter::Favorites => "★ Favorites",
            Filter::Recent => "Recently played",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuItem {
    Resume,
    Rescan,
    Setup,
    Fullscreen,
    ExitToDesktop,
    Restart,
    Shutdown,
}

impl MenuItem {
    fn label(self) -> &'static str {
        match self {
            MenuItem::Resume => "Back to games",
            MenuItem::Rescan => "Rescan games",
            MenuItem::Setup => "Set up emulator…",
            MenuItem::Fullscreen => "Toggle fullscreen",
            MenuItem::ExitToDesktop => "Exit to desktop",
            MenuItem::Restart => "Restart",
            MenuItem::Shutdown => "Shut down",
        }
    }
}

struct Running {
    key: String,
    title: String,
    pid: u32,
    rx: Receiver<ExitInfo>,
    kill_sent: bool,
}

pub struct CadeApp {
    config: Config,
    config_path: PathBuf,
    state_path: PathBuf,
    data_dir: PathBuf,
    state: State,

    games: Vec<Game>,
    /// Indices into `games` that pass the current filter/search, in display order.
    visible: Vec<usize>,
    /// Index into `visible`.
    selected: usize,
    /// Game key to select once the list is next rebuilt.
    pending_select: Option<String>,
    dirty: bool,

    filter: Filter,
    search: String,
    search_focused: bool,
    focus_search: bool,
    hide_clones: bool,

    scroll_to_selected: bool,
    list_offset: f32,
    page_rows: usize,

    loader: Option<Receiver<LoadMsg>>,
    status: Option<String>,
    /// Problems found while scanning.
    warnings: Vec<String>,
    /// Problems in the config itself (bad key names etc.).
    config_warnings: Vec<String>,
    toast: Option<(String, Instant)>,
    running: Option<Running>,
    /// Selected row when the menu is open.
    menu: Option<usize>,
    /// The setup screen, when it's showing.
    setup: Option<SetupForm>,
    /// Whether setup was already offered automatically this session.
    setup_offered: bool,
    fullscreen: bool,
    last_pointer_activity: Instant,
    /// Ignore input until then, so buttons still held from quitting a game don't act.
    input_grace_until: Option<Instant>,
    /// After a game exits, keep trying to take the foreground until then.
    refocus_until: Option<Instant>,
    last_refocus: Instant,
    hwnd: Option<isize>,
    keyboard: Keyboard,
    gamepads: Gamepads,
}

impl CadeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        config_path: PathBuf,
        data_dir: PathBuf,
    ) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let state_path = data_dir.join("state.json");
        let state = State::load(&state_path);
        let loader = library::spawn_loader(config.clone(), data_dir.clone(), cc.egui_ctx.clone());

        let mut app = Self {
            pending_select: state.last_selected.clone(),
            hide_clones: config.hide_clones,
            fullscreen: config.fullscreen,
            config,
            config_path,
            state_path,
            data_dir,
            state,
            games: Vec::new(),
            visible: Vec::new(),
            selected: 0,
            dirty: true,
            filter: Filter::All,
            search: String::new(),
            search_focused: false,
            focus_search: false,
            scroll_to_selected: true,
            list_offset: 0.0,
            page_rows: 10,
            loader: Some(loader),
            status: None,
            warnings: Vec::new(),
            config_warnings: Vec::new(),
            toast: None,
            running: None,
            menu: None,
            setup: None,
            setup_offered: false,
            last_pointer_activity: Instant::now(),
            input_grace_until: None,
            refocus_until: None,
            last_refocus: Instant::now(),
            hwnd: None,
            keyboard: Keyboard::new(&Default::default(), &mut Vec::new()),
            gamepads: Gamepads::new(),
        };
        app.apply_config(&cc.egui_ctx);
        app
    }

    /// Applies the parts of the config that live outside the game list.
    fn apply_config(&mut self, ctx: &egui::Context) {
        apply_style(ctx, &self.config);
        let mut w = Vec::new();
        self.keyboard = Keyboard::new(&self.config.keys, &mut w);
        self.gamepads
            .configure(&self.config.gamepad, &self.config.kill_combo, &mut w);
        self.config_warnings = w;
        self.hide_clones = self.config.hide_clones;
        if self.config.fullscreen != self.fullscreen {
            self.fullscreen = self.config.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
    }

    fn selected_game(&self) -> Option<&Game> {
        self.visible.get(self.selected).map(|&i| &self.games[i])
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn save_state(&mut self) {
        self.state.last_selected = self.selected_game().map(|g| g.key.clone());
        if let Err(e) = self.state.save(&self.state_path) {
            self.show_toast(format!("Couldn't save state: {e:#}"));
        }
    }

    fn matches(&self, g: &Game, needle: &str) -> bool {
        let in_filter = match self.filter {
            Filter::All => true,
            Filter::Favorites => self.state.favorites.contains(&g.key),
            Filter::Recent => self
                .state
                .stats
                .get(&g.key)
                .is_some_and(|s| s.play_count > 0),
        };
        in_filter
            && (!self.hide_clones || g.clone_of.is_none())
            && (needle.is_empty()
                || g.sort_title.contains(needle)
                || g.id.to_lowercase().contains(needle)
                || g.manufacturer
                    .as_ref()
                    .is_some_and(|m| m.to_lowercase().contains(needle))
                || g.category
                    .as_ref()
                    .is_some_and(|c| c.to_lowercase().contains(needle)))
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let keep = self
            .pending_select
            .take()
            .or_else(|| self.selected_game().map(|g| g.key.clone()));
        let needle = self.search.trim().to_lowercase();
        let mut visible: Vec<usize> = (0..self.games.len())
            .filter(|&i| self.matches(&self.games[i], &needle))
            .collect();
        if self.filter == Filter::Recent {
            let last = |i: &usize| {
                self.state
                    .stats
                    .get(&self.games[*i].key)
                    .map_or(0, |s| s.last_played)
            };
            visible.sort_by_key(|i| std::cmp::Reverse(last(i)));
        }
        self.visible = visible;
        self.selected = keep
            .and_then(|k| self.visible.iter().position(|&i| self.games[i].key == k))
            .unwrap_or(0);
        self.scroll_to_selected = true;
    }

    fn move_selection(&mut self, delta: isize, wrap: bool) {
        let len = self.visible.len() as isize;
        if len == 0 {
            return;
        }
        let next = self.selected as isize + delta;
        self.selected = if wrap {
            next.rem_euclid(len)
        } else {
            next.clamp(0, len - 1)
        } as usize;
        self.scroll_to_selected = true;
    }

    fn set_filter(&mut self, step: isize) {
        let i = FILTERS.iter().position(|&f| f == self.filter).unwrap_or(0) as isize;
        self.filter = FILTERS[(i + step).rem_euclid(FILTERS.len() as isize) as usize];
        self.dirty = true;
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        match config::load_or_create(&self.config_path) {
            Ok((config, _)) => {
                self.config = config;
                self.apply_config(ctx);
                self.dirty = true;
            }
            Err(e) => {
                self.show_toast(format!("Config error, keeping the old one: {e:#}"));
            }
        }
        self.pending_select = self.selected_game().map(|g| g.key.clone());
        self.warnings.clear();
        self.loader = Some(library::spawn_loader(
            self.config.clone(),
            self.data_dir.clone(),
            ctx.clone(),
        ));
    }

    fn open_setup(&mut self) {
        self.menu = None;
        self.setup = Some(SetupForm::new(&self.config));
    }

    fn launch_selected(&mut self, ctx: &egui::Context) {
        let Some(game) = self.selected_game().cloned() else {
            if self.games.is_empty() && self.loader.is_none() {
                self.open_setup();
            }
            return;
        };
        let Some(emu) = self.config.emulators.get(game.emulator) else {
            self.show_toast("Emulator config changed; rescan from the menu");
            return;
        };
        match launcher::launch(emu, &game, ctx.clone()) {
            Ok(l) => {
                self.running = Some(Running {
                    key: game.key,
                    title: game.title,
                    pid: l.pid,
                    rx: l.rx,
                    kill_sent: false,
                });
                self.gamepads.drain();
                if self.config.minimize_on_launch {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Err(e) => self.show_toast(format!("{e:#}")),
        }
    }

    fn toggle_favorite(&mut self) {
        let Some(game) = self.selected_game() else {
            return;
        };
        let (key, title) = (game.key.clone(), game.title.clone());
        let now_fav = self.state.toggle_favorite(&key);
        self.show_toast(if now_fav {
            format!("Added {title} to favorites")
        } else {
            format!("Removed {title} from favorites")
        });
        if self.filter == Filter::Favorites {
            self.dirty = true;
        }
        self.save_state();
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    // ---- menu ----

    fn menu_items(&self) -> Vec<MenuItem> {
        let mut items = vec![
            MenuItem::Resume,
            MenuItem::Rescan,
            MenuItem::Setup,
            MenuItem::Fullscreen,
        ];
        if self.config.allow_exit {
            items.push(MenuItem::ExitToDesktop);
        }
        if self.config.power_menu {
            items.extend([MenuItem::Restart, MenuItem::Shutdown]);
        }
        items
    }

    fn activate_menu_item(&mut self, ctx: &egui::Context) {
        let items = self.menu_items();
        let Some(&item) = self.menu.and_then(|i| items.get(i)) else {
            return;
        };
        self.menu = None;
        match item {
            MenuItem::Resume => {}
            MenuItem::Rescan => self.rescan(ctx),
            MenuItem::Setup => self.open_setup(),
            MenuItem::Fullscreen => self.toggle_fullscreen(ctx),
            MenuItem::ExitToDesktop => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            MenuItem::Restart | MenuItem::Shutdown => {
                self.save_state();
                let p = if item == MenuItem::Restart {
                    Power::Restart
                } else {
                    Power::Shutdown
                };
                match launcher::power(p) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => self.show_toast(format!("{e:#}")),
                }
            }
        }
    }

    // ---- polling ----

    fn poll_loader(&mut self) {
        let Some(rx) = &self.loader else {
            return;
        };
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(LoadMsg::Status(s)) => self.status = Some(s),
                Ok(LoadMsg::Warning(w)) => self.warnings.push(w),
                Ok(LoadMsg::Games(games)) => {
                    if self.pending_select.is_none() {
                        self.pending_select = self.selected_game().map(|g| g.key.clone());
                    }
                    self.games = games;
                    self.visible.clear();
                    self.dirty = true;
                }
                Ok(LoadMsg::Finished) | Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if finished {
            self.loader = None;
            self.status = None;
            // Nothing to show yet: walk the user through pointing Cade at their emulator.
            if self.games.is_empty() && !self.setup_offered {
                self.setup_offered = true;
                self.open_setup();
            }
        }
    }

    fn poll_running(&mut self, ctx: &egui::Context) {
        let Some(running) = &mut self.running else {
            return;
        };
        let info = match running.rx.try_recv() {
            Ok(info) => Some(info),
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => {
                let hold = Duration::from_secs_f32(self.config.kill_hold_secs.max(0.0));
                if !running.kill_sent && self.gamepads.kill_combo_held(hold) {
                    running.kill_sent = true;
                    let (pid, title) = (running.pid, running.title.clone());
                    if let Err(e) = launcher::kill(pid) {
                        self.show_toast(format!("Couldn't force-quit {title}: {e:#}"));
                    }
                }
                return;
            }
        };
        let running = self.running.take().unwrap();
        if self.config.minimize_on_launch {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.refocus_until = Some(Instant::now() + Duration::from_secs(2));
        self.refocus();
        self.gamepads.drain();
        self.input_grace_until = Some(Instant::now() + Duration::from_millis(500));
        if let Some(info) = info {
            self.state.record_play(&running.key, info.elapsed.as_secs());
            match info.status {
                Ok(_) if running.kill_sent => {
                    self.show_toast(format!("Force-quit {}", running.title));
                }
                Ok(s) if !s.success() => {
                    self.show_toast(format!("{} exited with {s}", running.title));
                }
                Err(e) => self.show_toast(format!("Lost track of {}: {e}", running.title)),
                Ok(_) => {}
            }
        }
        if self.filter == Filter::Recent {
            self.dirty = true;
        }
        self.save_state();
    }

    /// Takes the foreground back after a game. The emulator's window can take a
    /// moment to go away (longer when leaving fullscreen), so this is retried
    /// each frame until it sticks or `refocus_until` passes.
    fn refocus(&mut self) {
        let (Some(hwnd), Some(until)) = (self.hwnd, self.refocus_until) else {
            return;
        };
        if Instant::now() > until || crate::platform::is_foreground(hwnd) {
            self.refocus_until = None;
            return;
        }
        if self.last_refocus.elapsed() >= Duration::from_millis(250) {
            self.last_refocus = Instant::now();
            crate::platform::force_foreground(hwnd);
        }
    }

    // ---- input ----

    fn collect_actions(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut actions = Vec::new();
        let typing = self.search_focused;
        self.keyboard.poll(ctx, typing, &mut actions);
        if typing && ctx.input(|i| i.key_pressed(Key::Escape)) {
            actions.push(Action::Back);
        }
        self.gamepads.poll(&mut actions);
        actions
    }

    fn handle_action(&mut self, a: Action, ctx: &egui::Context) {
        if let Some(sel) = self.menu {
            let n = self.menu_items().len();
            match a {
                Action::Up => self.menu = Some((sel + n - 1) % n),
                Action::Down => self.menu = Some((sel + 1) % n),
                Action::Launch => self.activate_menu_item(ctx),
                Action::Back | Action::Menu => self.menu = None,
                _ => {}
            }
            return;
        }
        let page = self.page_rows.saturating_sub(1).max(1) as isize;
        match a {
            Action::Up => self.move_selection(-1, true),
            Action::Down => self.move_selection(1, true),
            Action::PageUp => self.move_selection(-page, false),
            Action::PageDown => self.move_selection(page, false),
            Action::Home => self.move_selection(isize::MIN / 2, false),
            Action::End => self.move_selection(isize::MAX / 2, false),
            Action::Launch => self.launch_selected(ctx),
            Action::Back => {
                if self.search_focused || !self.search.is_empty() {
                    self.search.clear();
                    self.dirty = true;
                    ctx.memory_mut(|m| m.surrender_focus(search_id()));
                } else {
                    self.menu = Some(0);
                }
            }
            Action::Menu => self.menu = Some(0),
            Action::Favorite => self.toggle_favorite(),
            Action::NextFilter => self.set_filter(1),
            Action::PrevFilter => self.set_filter(-1),
            Action::Search => self.focus_search = true,
            Action::Rescan => self.rescan(ctx),
            Action::ToggleClones => {
                self.hide_clones = !self.hide_clones;
                self.dirty = true;
                self.show_toast(if self.hide_clones {
                    "Clones hidden"
                } else {
                    "Clones shown"
                });
            }
            Action::ToggleFullscreen => self.toggle_fullscreen(ctx),
        }
    }

    /// Only the search box may hold keyboard focus. Otherwise Tab would move
    /// focus onto buttons, and Space/Enter would then click them.
    fn restrict_focus(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                if id != search_id() {
                    m.surrender_focus(id);
                }
            }
        });
    }

    fn update_cursor(&mut self, ctx: &egui::Context) {
        let active = ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down());
        if active {
            self.last_pointer_activity = Instant::now();
        }
        let hide_after = self.config.hide_cursor_secs;
        if !self.fullscreen || hide_after <= 0.0 {
            return;
        }
        let idle = self.last_pointer_activity.elapsed().as_secs_f32();
        if idle >= hide_after {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            ctx.request_repaint_after(Duration::from_secs_f32(hide_after - idle + 0.05));
        }
    }

    // ---- drawing ----

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CADE").size(28.0).strong().color(ACCENT));
                    ui.add_space(16.0);
                    for f in FILTERS {
                        if ui
                            .selectable_label(self.filter == f, RichText::new(f.label()).size(16.0))
                            .clicked()
                        {
                            self.filter = f;
                            self.dirty = true;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let count = self.visible.len();
                        ui.label(
                            RichText::new(format!(
                                "{count} game{}",
                                if count == 1 { "" } else { "s" }
                            ))
                            .color(DIM),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .id(search_id())
                                .hint_text("Search  ( / )")
                                .desired_width(240.0),
                        );
                        if self.focus_search {
                            resp.request_focus();
                            self.focus_search = false;
                        }
                        if resp.changed() {
                            self.dirty = true;
                        }
                        self.search_focused = resp.has_focus();
                    });
                });
            });
    }

    fn bottom_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("hints")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(16.0, 8.0)),
            )
            .show(ctx, |ui| {
                for w in self.config_warnings.iter().chain(&self.warnings) {
                    ui.label(RichText::new(format!("⚠ {w}")).color(WARN));
                }
                ui.horizontal(|ui| {
                    if let Some(s) = &self.status {
                        ui.spinner();
                        ui.label(s);
                        ui.separator();
                    }
                    ui.label(
                        RichText::new(
                            "Up/Down Move   Left/Right Page   Enter/A Play   F/Y Favorite   \
                             Tab/RB Filter   / Search   C Clones   Esc/B Menu",
                        )
                        .color(DIM),
                    );
                });
            });
    }

    fn game_list(&mut self, ctx: &egui::Context) {
        let width = (ctx.screen_rect().width() * 0.42).max(280.0);
        egui::SidePanel::left("list")
            .resizable(false)
            .exact_width(width)
            .show(ctx, |ui| {
                if self.visible.is_empty() {
                    ui.add_space(24.0);
                    if self.games.is_empty() && self.loader.is_none() {
                        ui.heading("No games found");
                        ui.add_space(8.0);
                        if ui
                            .button(RichText::new("Set up emulator…").size(16.0))
                            .clicked()
                        {
                            self.open_setup();
                        }
                        ui.label(RichText::new("or press Enter").color(DIM));
                    } else if self.loader.is_some() && self.games.is_empty() {
                        ui.spinner();
                    } else {
                        ui.label(RichText::new("Nothing matches.").color(DIM));
                    }
                    return;
                }

                ui.spacing_mut().item_spacing.y = 0.0;
                let view_h = ui.available_height();
                self.page_rows = ((view_h / ROW_HEIGHT) as usize).max(1);

                let mut area = egui::ScrollArea::vertical().auto_shrink([false; 2]);
                if self.scroll_to_selected {
                    self.scroll_to_selected = false;
                    let top = self.selected as f32 * ROW_HEIGHT;
                    let bottom = top + ROW_HEIGHT;
                    if top < self.list_offset {
                        area = area.vertical_scroll_offset(top);
                    } else if bottom > self.list_offset + view_h {
                        area = area.vertical_scroll_offset(bottom - view_h);
                    }
                }

                let mut clicked = None;
                let mut activated = None;
                let out = area.show_rows(ui, ROW_HEIGHT, self.visible.len(), |ui, rows| {
                    for row in rows {
                        let g = &self.games[self.visible[row]];
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), ROW_HEIGHT),
                            Sense::click(),
                        );
                        let selected = row == self.selected;
                        let painter = ui.painter();
                        if selected {
                            painter.rect_filled(rect.shrink2(Vec2::new(4.0, 1.0)), 4.0, ACCENT);
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect.shrink2(Vec2::new(4.0, 1.0)),
                                4.0,
                                Color32::from_white_alpha(12),
                            );
                        }
                        let text_color = if selected {
                            Color32::BLACK
                        } else if g.clone_of.is_some() {
                            DIM
                        } else {
                            Color32::from_gray(230)
                        };
                        let cy = rect.center().y;
                        if self.state.favorites.contains(&g.key) {
                            painter.text(
                                pos2(rect.left() + 12.0, cy),
                                Align2::LEFT_CENTER,
                                "★",
                                FontId::proportional(15.0),
                                if selected { Color32::BLACK } else { ACCENT },
                            );
                        }
                        let year_w = if let Some(year) = &g.year {
                            painter.text(
                                pos2(rect.right() - 12.0, cy),
                                Align2::RIGHT_CENTER,
                                year,
                                FontId::proportional(14.0),
                                if selected { Color32::BLACK } else { DIM },
                            );
                            52.0
                        } else {
                            12.0
                        };
                        let mut title_rect = rect;
                        title_rect.set_left(rect.left() + 32.0);
                        title_rect.set_right(rect.right() - year_w);
                        ui.painter_at(title_rect).text(
                            pos2(title_rect.left(), cy),
                            Align2::LEFT_CENTER,
                            &g.title,
                            FontId::proportional(16.0),
                            text_color,
                        );
                        if resp.double_clicked() {
                            activated = Some(row);
                        } else if resp.clicked() {
                            clicked = Some(row);
                        }
                    }
                });
                self.list_offset = out.state.offset.y;

                if let Some(row) = clicked.or(activated) {
                    self.selected = row;
                }
                if activated.is_some() {
                    self.launch_selected(ctx);
                }
            });
    }

    fn details(&self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(g) = self.selected_game() else {
                return;
            };
            let avail = ui.available_size();
            let image_size = Vec2::new(avail.x, (avail.y - 210.0).max(120.0));

            ui.allocate_ui_with_layout(image_size, Layout::top_down(Align::Center), |ui| {
                ui.set_min_size(image_size);
                match &g.snap {
                    Some(snap) => {
                        ui.add(
                            egui::Image::new(format!("file://{}", snap.display()))
                                .fit_to_exact_size(image_size)
                                .maintain_aspect_ratio(true)
                                .texture_options(egui::TextureOptions::NEAREST)
                                .rounding(6.0),
                        );
                    }
                    None => {
                        let (rect, _) = ui.allocate_exact_size(image_size, Sense::hover());
                        ui.painter().rect(
                            rect.shrink(8.0),
                            8.0,
                            Color32::from_rgb(22, 22, 34),
                            Stroke::new(1.0_f32, Color32::from_rgb(50, 50, 70)),
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "NO SNAPSHOT",
                            FontId::monospace(22.0),
                            Color32::from_rgb(70, 70, 95),
                        );
                    }
                }
            });

            ui.add_space(12.0);
            ui.label(RichText::new(&g.title).size(26.0).strong().color(ACCENT));
            let byline: Vec<&str> = [g.year.as_deref(), g.manufacturer.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            if !byline.is_empty() {
                ui.label(RichText::new(byline.join("  ·  ")).size(17.0));
            }
            ui.add_space(8.0);

            let stats = self.state.stats.get(&g.key);
            egui::Grid::new("details")
                .num_columns(2)
                .spacing([24.0, 4.0])
                .show(ui, |ui| {
                    let mut row = |k: &str, v: RichText| {
                        ui.label(RichText::new(k).color(DIM));
                        ui.label(v);
                        ui.end_row();
                    };
                    if let Some(cat) = &g.category {
                        row("Genre", cat.into());
                    }
                    match g.status.as_deref() {
                        Some("imperfect") => {
                            row("Emulation", RichText::new("Imperfect").color(WARN))
                        }
                        Some("preliminary") => {
                            row("Emulation", RichText::new("Not working").color(WARN))
                        }
                        _ => {}
                    }
                    let emu = self
                        .config
                        .emulators
                        .get(g.emulator)
                        .map_or("?", |e| e.name.as_str());
                    row("Emulator", emu.into());
                    row("ROM", g.id.as_str().into());
                    if let Some(parent) = &g.clone_of {
                        row("Clone of", parent.as_str().into());
                    }
                    match stats.filter(|s| s.play_count > 0) {
                        Some(s) => {
                            row(
                                "Played",
                                format!(
                                    "{} time{}, {}",
                                    s.play_count,
                                    if s.play_count == 1 { "" } else { "s" },
                                    fmt_duration(s.seconds_played)
                                )
                                .into(),
                            );
                            row("Last played", fmt_ago(s.last_played).into());
                        }
                        None => row("Played", "Never".into()),
                    }
                });
        });
    }

    fn running_screen(&self, ctx: &egui::Context, title: &str) {
        let combo = (!self.config.kill_combo.is_empty() && self.gamepads.connected())
            .then(|| self.config.kill_combo.join(" + "));
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.38);
                ui.label(RichText::new("NOW PLAYING").size(18.0).color(DIM));
                ui.label(RichText::new(title).size(34.0).strong().color(ACCENT));
                ui.add_space(8.0);
                ui.label(RichText::new("Exit the emulator to come back.").color(DIM));
                if let Some(combo) = combo {
                    ui.label(
                        RichText::new(format!("Stuck? Hold {combo} to force-quit.")).color(DIM),
                    );
                }
            });
        });
    }

    fn draw_menu(&mut self, ctx: &egui::Context) {
        let Some(sel) = self.menu else {
            return;
        };
        let items = self.menu_items();
        let mut clicked = None;
        let mut hovered = None;
        let mouse_moved = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
        egui::Window::new("menu")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("MENU").size(20.0).strong().color(ACCENT));
                });
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for (i, item) in items.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(320.0, 40.0), Sense::click());
                    let selected = i == sel;
                    if selected {
                        ui.painter().rect_filled(rect, 6.0, ACCENT);
                    }
                    if resp.hovered() && mouse_moved {
                        hovered = Some(i);
                    }
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        item.label(),
                        FontId::proportional(18.0),
                        if selected {
                            Color32::BLACK
                        } else {
                            Color32::from_gray(230)
                        },
                    );
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Enter/A select  ·  Esc/B close")
                            .size(13.0)
                            .color(DIM),
                    );
                });
            });
        if let Some(i) = clicked {
            self.menu = Some(i);
            self.activate_menu_item(ctx);
        } else if let Some(i) = hovered {
            self.menu = Some(i);
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = &self.toast else {
            return;
        };
        let left = TOAST_TIME.saturating_sub(at.elapsed());
        if left.is_zero() {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::new("toast"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -64.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(RichText::new(msg.as_str()).size(16.0));
                });
            });
        ctx.request_repaint_after(left);
    }

    /// The setup screen takes over the window. Keyboard focus moves freely here
    /// (it's a form), and frontend key bindings are off so typing works.
    fn setup_screen(&mut self, ctx: &egui::Context) {
        let Some(form) = self.setup.as_mut() else {
            return;
        };
        // Esc in a text box just leaves the box; Esc otherwise closes setup.
        let was_typing = ctx.memory(|m| m.focused().is_some());
        let outcome = form.show(ctx, &self.config_path);
        let escape = !was_typing && ctx.input(|i| i.key_pressed(Key::Escape));
        match outcome {
            Outcome::Save => match form.apply(&self.config_path) {
                Ok(notes) => {
                    self.setup = None;
                    self.show_toast(notes.join("  ·  "));
                    self.rescan(ctx);
                }
                Err(e) => form.set_error(format!("{e:#}")),
            },
            Outcome::Cancel => self.setup = None,
            Outcome::Nothing if escape => self.setup = None,
            Outcome::Nothing => {}
        }
        self.gamepads.drain();
        self.draw_toast(ctx);
    }
}

impl eframe::App for CadeApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.hwnd.is_none() {
            self.hwnd = crate::platform::native_handle(frame);
        }
        self.poll_loader();
        self.poll_running(ctx);

        if let Some(running) = &self.running {
            let title = running.title.clone();
            self.running_screen(ctx, &title);
            self.draw_toast(ctx);
            // Keep polling for the exit and the gamepad kill combo.
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }

        if self.setup.is_some() {
            self.setup_screen(ctx);
            return;
        }

        if self.refocus_until.is_some() {
            self.refocus();
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.restrict_focus(ctx);
        self.rebuild_visible();
        let actions = self.collect_actions(ctx);
        let in_grace = self.input_grace_until.is_some_and(|t| Instant::now() < t);
        if in_grace {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            self.input_grace_until = None;
            for a in actions {
                self.handle_action(a, ctx);
                self.rebuild_visible();
            }
        }

        self.top_bar(ctx);
        self.bottom_bar(ctx);
        self.game_list(ctx);
        self.details(ctx);
        self.draw_menu(ctx);
        self.draw_toast(ctx);
        self.update_cursor(ctx);

        if self.gamepads.connected() {
            // Gamepad events don't wake egui, so keep polling while one is plugged in.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl Drop for CadeApp {
    fn drop(&mut self) {
        self.save_state();
    }
}

fn apply_style(ctx: &egui::Context, config: &Config) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(14, 14, 22);
    v.window_fill = Color32::from_rgb(26, 26, 40);
    v.extreme_bg_color = Color32::from_rgb(8, 8, 14);
    v.selection.bg_fill = ACCENT.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    // Always dark, whatever the OS theme is.
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.set_zoom_factor(config.ui_scale.clamp(0.5, 4.0));
}

fn fmt_duration(secs: u64) -> String {
    match secs {
        0..=59 => "under a minute".into(),
        60..=3599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, (secs % 3600) / 60),
    }
}

fn fmt_ago(ts: u64) -> String {
    let d = state::now_unix().saturating_sub(ts);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", d / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(fmt_duration(5), "under a minute");
        assert_eq!(fmt_duration(125), "2m");
        assert_eq!(fmt_duration(3 * 3600 + 7 * 60), "3h 7m");
    }
}
