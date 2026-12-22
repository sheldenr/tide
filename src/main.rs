mod audio;
mod js_eval;
mod logo;
mod pattern;
mod theme;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui;
use egui::{Color32, FontFamily, FontId, RichText, Stroke, Vec2};

use audio::AudioEngine;
use js_eval::evaluate_strudel;
use theme::{apply_theme, Theme, THEMES};

#[derive(Clone, PartialEq)]
enum TabKind {
    Editor { code: String, path: Option<PathBuf> },
    Settings,
}

struct Tab {
    name: String,
    kind: TabKind,
}

impl Tab {
    fn editor(name: impl Into<String>, code: impl Into<String>, path: Option<PathBuf>) -> Self {
        Self {
            name: name.into(),
            kind: TabKind::Editor {
                code: code.into(),
                path,
            },
        }
    }

    fn is_settings(&self) -> bool {
        matches!(self.kind, TabKind::Settings)
    }
}

struct Settings {
    font_size: f32,
    show_line_numbers: bool,
    show_visualizer: bool,
    master_gain: f32,
    cps: f64,
    theme_idx: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            show_line_numbers: true,
            show_visualizer: true,
            master_gain: 0.8,
            cps: 0.5,
            theme_idx: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum PaletteMode {
    Commands,
    QuickOpen,
}

#[derive(Clone)]
enum PaletteAction {
    Eval,
    Stop,
    NewTab,
    CloseTab,
    OpenFile,
    OpenFolder,
    SaveFile,
    OpenSettingsTab,
    ToggleSidebar,
    ToggleConsole,
    ToggleLineNumbers,
    ToggleVisualizer,
    SwitchTab(usize),
    OpenWorkspaceFile(PathBuf),
    SetTheme(usize),
}

struct PaletteItem {
    label: String,
    shortcut: String,
    action: PaletteAction,
}

enum DialogResult {
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    SaveFile(usize, PathBuf),
}

struct WorkspaceNode {
    name: String,
    path: PathBuf,
    is_dir: bool,
    expanded: bool,
    children: Vec<WorkspaceNode>,
}

struct ConsoleEntry {
    is_error: bool,
    text: String,
}

#[derive(Clone, Copy)]
enum MenuAction {
    OpenFile,
    OpenFolder,
    ToggleExplorer,
    ToggleConsole,
    OpenSettings,
}

struct MenuItemDef {
    label: &'static str,
    mnemonic_idx: usize,
    key: egui::Key,
    action: MenuAction,
}

const MENU_ITEMS: &[MenuItemDef] = &[
    MenuItemDef {
        label: "File",
        mnemonic_idx: 0,
        key: egui::Key::F,
        action: MenuAction::OpenFile,
    },
    MenuItemDef {
        label: "Folder",
        mnemonic_idx: 1,
        key: egui::Key::O,
        action: MenuAction::OpenFolder,
    },
    MenuItemDef {
        label: "Explorer",
        mnemonic_idx: 0,
        key: egui::Key::E,
        action: MenuAction::ToggleExplorer,
    },
    MenuItemDef {
        label: "Console",
        mnemonic_idx: 0,
        key: egui::Key::C,
        action: MenuAction::ToggleConsole,
    },
    MenuItemDef {
        label: "Settings",
        mnemonic_idx: 0,
        key: egui::Key::S,
        action: MenuAction::OpenSettings,
    },
];

struct StrudelApp {
    audio: AudioEngine,
    logo_tex: egui::TextureHandle,
    tabs: Vec<Tab>,
    active_tab: usize,
    settings: Settings,
    sidebar_open: bool,
    open_editors_expanded: bool,
    folder_expanded: bool,
    console_open: bool,
    console_entries: Vec<ConsoleEntry>,
    palette_open: bool,
    palette_mode: PaletteMode,
    palette_query: String,
    palette_selected: usize,
    palette_focus_pending: bool,
    menu_nav_active: Option<usize>,
    alt_down_last_frame: bool,
    alt_used_with_other: bool,
    workspace_dir: Option<PathBuf>,
    workspace_tree: Vec<WorkspaceNode>,
    workspace_files: Vec<PathBuf>,
    dialog_tx: Sender<DialogResult>,
    dialog_rx: Receiver<DialogResult>,
    evaluated_code: Option<String>,
    status_msg: String,
    is_error: bool,
}

impl StrudelApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::default();
        configure_fonts(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, &THEMES[settings.theme_idx]);
        let logo_tex = logo::load_logo_texture(&cc.egui_ctx);
        let (dialog_tx, dialog_rx) = mpsc::channel();

        let tabs = Vec::new();

        Self {
            audio: AudioEngine::new(),
            logo_tex,
            tabs,
            active_tab: 0,
            settings,
            sidebar_open: true,
            open_editors_expanded: true,
            folder_expanded: true,
            console_open: false,
            console_entries: Vec::new(),
            palette_open: false,
            palette_mode: PaletteMode::Commands,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus_pending: false,
            menu_nav_active: None,
            alt_down_last_frame: false,
            alt_used_with_other: false,
            workspace_dir: None,
            workspace_tree: Vec::new(),
            workspace_files: Vec::new(),
            dialog_tx,
            dialog_rx,
            evaluated_code: None,
            status_msg: "Ready — Choose a file to start".to_string(),
            is_error: false,
        }
    }

    fn theme(&self) -> Theme {
        THEMES[self.settings.theme_idx]
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
    }

    fn run_menu_action(&mut self, ctx: &egui::Context, action: MenuAction) {
        match action {
            MenuAction::OpenFile => self.spawn_open_file_dialog(ctx),
            MenuAction::OpenFolder => self.spawn_open_folder_dialog(ctx),
            MenuAction::ToggleExplorer => self.sidebar_open = !self.sidebar_open,
            MenuAction::ToggleConsole => self.console_open = !self.console_open,
            MenuAction::OpenSettings => self.open_settings_tab(),
        }
    }

    fn new_tab(&mut self) {
        let idx = self.tabs.len() + 1;
        self.tabs.push(Tab::editor(
            format!("untitled-{}.strudel", idx),
            "s(\"bd sd hh cp\")\n",
            None,
        ));
        self.active_tab = self.tabs.len() - 1;
    }

    fn open_settings_tab(&mut self) {
        if let Some(idx) = self.tabs.iter().position(|t| t.is_settings()) {
            self.active_tab = idx;
        } else {
            self.tabs.push(Tab {
                name: "Settings".to_string(),
                kind: TabKind::Settings,
            });
            self.active_tab = self.tabs.len() - 1;
        }
    }

    fn open_file_from_path(&mut self, path: PathBuf) {
        if let Some(idx) = self.tabs.iter().position(|t| match &t.kind {
            TabKind::Editor { path: Some(p), .. } => p == &path,
            _ => false,
        }) {
            self.active_tab = idx;
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(code) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file.strudel")
                    .to_string();
                self.tabs.push(Tab::editor(name.clone(), code, Some(path)));
                self.active_tab = self.tabs.len() - 1;
                self.status_msg = format!("Opened {}", name);
                self.is_error = false;
            }
            Err(e) => {
                self.status_msg = format!("Open failed: {}", e);
                self.is_error = true;
            }
        }
    }

    fn spawn_open_file_dialog(&self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        let start_dir = self.workspace_dir.clone();
        thread::spawn(move || {
            if let Some(path) = pick_file_dialog(start_dir.as_deref()) {
                let _ = tx.send(DialogResult::OpenFile(path));
                ctx.request_repaint();
            }
        });
    }

    fn spawn_open_folder_dialog(&self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        let start_dir = self.workspace_dir.clone();
        thread::spawn(move || {
            if let Some(dir) = pick_folder_dialog(start_dir.as_deref()) {
                let _ = tx.send(DialogResult::OpenFolder(dir));
                ctx.request_repaint();
            }
        });
    }

    fn save_active_tab(&mut self, ctx: &egui::Context) {
        let idx = self.active_tab;
        let Some(tab) = self.tabs.get(idx) else {
            return;
        };
        if let TabKind::Editor { code, path } = &tab.kind {
            let tab_name = tab.name.clone();
            if let Some(p) = path {
                match std::fs::write(p, code) {
                    Ok(()) => {
                        self.status_msg = format!("Saved {}", tab_name);
                        self.is_error = false;
                    }
                    Err(e) => {
                        self.status_msg = format!("Save failed: {}", e);
                        self.is_error = true;
                    }
                }
            } else {
                let tx = self.dialog_tx.clone();
                let ctx = ctx.clone();
                let default_name = tab_name;
                let start_dir = self.workspace_dir.clone();
                thread::spawn(move || {
                    if let Some(p) = save_file_dialog(start_dir.as_deref(), &default_name) {
                        let _ = tx.send(DialogResult::SaveFile(idx, p));
                        ctx.request_repaint();
                    }
                });
            }
        }
    }

    fn process_dialog_results(&mut self) {
        while let Ok(res) = self.dialog_rx.try_recv() {
            match res {
                DialogResult::OpenFile(path) => self.open_file_from_path(path),
                DialogResult::OpenFolder(dir) => {
                    self.workspace_tree = scan_workspace_tree(&dir, 0);
                    self.workspace_files = collect_tree_files(&self.workspace_tree);
                    let folder_name = dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("folder")
                        .to_string();
                    let samples_dir = if folder_name.eq_ignore_ascii_case("samples") {
                        Some(dir.clone())
                    } else if dir.join("samples").is_dir() {
                        Some(dir.join("samples"))
                    } else {
                        None
                    };
                    let mut loaded_count = 0usize;
                    if let Some(sdir) = samples_dir {
                        if let Ok(mut st) = self.audio.state.lock() {
                            loaded_count = audio::load_samples_into(&mut st.sample_bank, &sdir);
                        }
                    }
                    self.workspace_dir = Some(dir);
                    self.sidebar_open = true;
                    self.status_msg = if loaded_count > 0 {
                        format!(
                            "Opened {} ({} files, {} samples)",
                            folder_name,
                            self.workspace_files.len(),
                            loaded_count
                        )
                    } else {
                        format!(
                            "Opened folder {} ({} files)",
                            folder_name,
                            self.workspace_files.len()
                        )
                    };
                    self.is_error = false;
                }
                DialogResult::SaveFile(idx, path) => {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor { code, path: tab_path } = &mut tab.kind {
                            match std::fs::write(&path, code.as_str()) {
                                Ok(()) => {
                                    tab.name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("untitled.strudel")
                                        .to_string();
                                    *tab_path = Some(path);
                                    self.status_msg = format!("Saved {}", tab.name);
                                    self.is_error = false;
                                }
                                Err(e) => {
                                    self.status_msg = format!("Save failed: {}", e);
                                    self.is_error = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn open_palette(&mut self, mode: PaletteMode) {
        self.palette_open = true;
        self.palette_mode = mode;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_focus_pending = true;
    }

    fn build_palette_items(&self) -> Vec<PaletteItem> {
        if self.palette_mode == PaletteMode::QuickOpen {
            let mut items = Vec::new();
            for (i, tab) in self.tabs.iter().enumerate() {
                items.push(PaletteItem {
                    label: tab.name.clone(),
                    shortcut: "open tab".to_string(),
                    action: PaletteAction::SwitchTab(i),
                });
            }
            for path in &self.workspace_files {
                let rel = self
                    .workspace_dir
                    .as_ref()
                    .and_then(|d| path.strip_prefix(d).ok())
                    .unwrap_or(path);
                items.push(PaletteItem {
                    label: rel.to_string_lossy().to_string(),
                    shortcut: "file".to_string(),
                    action: PaletteAction::OpenWorkspaceFile(path.clone()),
                });
            }
            return items;
        }

        let mut items = vec![
            PaletteItem {
                label: "Pattern: Evaluate & Play".to_string(),
                shortcut: "Ctrl+Enter".to_string(),
                action: PaletteAction::Eval,
            },
            PaletteItem {
                label: "Pattern: Stop Playback".to_string(),
                shortcut: "Ctrl+.".to_string(),
                action: PaletteAction::Stop,
            },
            PaletteItem {
                label: "File: Open File...".to_string(),
                shortcut: "Ctrl+O".to_string(),
                action: PaletteAction::OpenFile,
            },
            PaletteItem {
                label: "File: Open Folder...".to_string(),
                shortcut: "Ctrl+Shift+O".to_string(),
                action: PaletteAction::OpenFolder,
            },
            PaletteItem {
                label: "File: Save".to_string(),
                shortcut: "Ctrl+S".to_string(),
                action: PaletteAction::SaveFile,
            },
            PaletteItem {
                label: "File: New Tab".to_string(),
                shortcut: "Ctrl+N".to_string(),
                action: PaletteAction::NewTab,
            },
            PaletteItem {
                label: "File: Close Current Tab".to_string(),
                shortcut: "Ctrl+W".to_string(),
                action: PaletteAction::CloseTab,
            },
            PaletteItem {
                label: "Preferences: Open Settings".to_string(),
                shortcut: "Ctrl+,".to_string(),
                action: PaletteAction::OpenSettingsTab,
            },
            PaletteItem {
                label: "View: Toggle Explorer".to_string(),
                shortcut: "Ctrl+B".to_string(),
                action: PaletteAction::ToggleSidebar,
            },
            PaletteItem {
                label: "View: Toggle Console".to_string(),
                shortcut: "Ctrl+J".to_string(),
                action: PaletteAction::ToggleConsole,
            },
            PaletteItem {
                label: "View: Toggle Line Numbers".to_string(),
                shortcut: String::new(),
                action: PaletteAction::ToggleLineNumbers,
            },
            PaletteItem {
                label: "View: Toggle Waveform".to_string(),
                shortcut: String::new(),
                action: PaletteAction::ToggleVisualizer,
            },
        ];

        for (i, tab) in self.tabs.iter().enumerate() {
            items.push(PaletteItem {
                label: format!("Tab: Switch to {}", tab.name),
                shortcut: String::new(),
                action: PaletteAction::SwitchTab(i),
            });
        }

        for (i, theme) in THEMES.iter().enumerate() {
            let active_mark = if i == self.settings.theme_idx {
                "active".to_string()
            } else {
                String::new()
            };
            items.push(PaletteItem {
                label: format!("Theme: {}", theme.name),
                shortcut: active_mark,
                action: PaletteAction::SetTheme(i),
            });
        }

        items
    }

    fn run_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        self.palette_open = false;
        match action {
            PaletteAction::Eval => self.evaluate(),
            PaletteAction::Stop => self.stop(),
            PaletteAction::NewTab => self.new_tab(),
            PaletteAction::CloseTab => self.close_tab(self.active_tab),
            PaletteAction::OpenFile => self.spawn_open_file_dialog(ctx),
            PaletteAction::OpenFolder => self.spawn_open_folder_dialog(ctx),
            PaletteAction::SaveFile => self.save_active_tab(ctx),
            PaletteAction::OpenSettingsTab => self.open_settings_tab(),
            PaletteAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            PaletteAction::ToggleConsole => self.console_open = !self.console_open,
            PaletteAction::ToggleLineNumbers => {
                self.settings.show_line_numbers = !self.settings.show_line_numbers
            }
            PaletteAction::ToggleVisualizer => {
                self.settings.show_visualizer = !self.settings.show_visualizer
            }
            PaletteAction::SwitchTab(i) => {
                if i < self.tabs.len() {
                    self.active_tab = i;
                }
            }
            PaletteAction::OpenWorkspaceFile(path) => self.open_file_from_path(path),
            PaletteAction::SetTheme(i) => {
                if i < THEMES.len() {
                    self.settings.theme_idx = i;
                    apply_theme(ctx, &THEMES[i]);
                    self.status_msg = format!("Theme: {}", THEMES[i].name);
                    self.is_error = false;
                }
            }
        }
    }

    fn evaluate(&mut self) {
        let code_opt = self.tabs.get(self.active_tab).and_then(|t| match &t.kind {
            TabKind::Editor { code, .. } => Some(code.clone()),
            TabKind::Settings => None,
        });
        let Some(code) = code_opt else {
            return;
        };
        match evaluate_strudel(&code) {
            Ok(prog) => {
                if let Some(cps) = prog.cps {
                    self.settings.cps = cps;
                }
                if let Ok(mut st) = self.audio.state.lock() {
                    let base_dir = self
                        .tabs
                        .get(self.active_tab)
                        .and_then(|t| match &t.kind {
                            TabKind::Editor { path: Some(p), .. } => p.parent().map(Path::to_path_buf),
                            _ => None,
                        })
                        .or_else(|| self.workspace_dir.clone());
                    for raw_dir in &prog.sample_dirs {
                        let p = Path::new(raw_dir);
                        let resolved = if p.is_absolute() {
                            p.to_path_buf()
                        } else if let Some(ref b) = base_dir {
                            b.join(p)
                        } else {
                            p.to_path_buf()
                        };
                        if resolved.is_dir() {
                            audio::load_samples_into(&mut st.sample_bank, &resolved);
                        }
                    }
                    st.pattern = prog.pattern;
                    st.cps = self.settings.cps;
                    st.master_gain = self.settings.master_gain;
                    st.playing = true;
                }
                for line in prog.logs {
                    self.push_console(false, line);
                }
                self.evaluated_code = Some(code);
                self.status_msg = format!("Playing {}", self.tabs[self.active_tab].name);
                self.is_error = false;
            }
            Err(e) => {
                let err_text = e.to_string();
                self.push_console(true, err_text.clone());
                self.status_msg = single_line_preview(&err_text, 78);
                self.is_error = true;
            }
        }
    }

    fn push_console(&mut self, is_error: bool, text: String) {
        self.console_entries.push(ConsoleEntry { is_error, text });
        if self.console_entries.len() > 100 {
            let drop_n = self.console_entries.len() - 100;
            self.console_entries.drain(0..drop_n);
        }
    }

    fn stop(&mut self) {
        if let Ok(mut st) = self.audio.state.lock() {
            st.playing = false;
        }
        self.evaluated_code = None;
        self.status_msg = "Stopped".to_string();
        self.is_error = false;
    }
}

impl eframe::App for StrudelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_dialog_results();

        // Work around egui 0.29 TextEdit matching Ctrl+Z before Ctrl+Shift+Z so Ctrl+Shift+Z triggers redo.
        ctx.input_mut(|i| rewrite_ctrl_shift_z_events(&mut i.events));

        // Global shortcuts
        let eval_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter));
        let stop_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Period));
        let new_tab_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::N));
        let open_file_pressed =
            ctx.input(|i| i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::O));
        let open_folder_pressed =
            ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::O));
        let (palette_pressed, quick_open_pressed) = read_palette_shortcuts(ctx);
        let save_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S));
        let sidebar_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::B));
        let console_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::J));
        let settings_pressed = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Comma));
        let close_tab_pressed =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::W));
        let prev_tab_pressed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab)
        });
        let next_tab_pressed =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab));

        // Alt menu navigation: direct Alt+<letter> or Alt tap to focus & navigate menu bar
        let (alt_down, other_input_while_alt) = ctx.input(|i| {
            let alt = i.modifiers.alt;
            let other = i.pointer.any_pressed()
                || i.events.iter().any(|ev| {
                    matches!(ev, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_))
                });
            (alt, other)
        });
        if !self.alt_down_last_frame && alt_down {
            self.alt_used_with_other = false;
        }
        if alt_down && other_input_while_alt {
            self.alt_used_with_other = true;
        }
        let mut alt_menu_action: Option<MenuAction> = None;
        if !self.palette_open {
            for item in MENU_ITEMS {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, item.key)) {
                    alt_menu_action = Some(item.action);
                    self.alt_used_with_other = true;
                    self.menu_nav_active = None;
                    break;
                }
            }
        }
        if self.alt_down_last_frame && !alt_down && !self.alt_used_with_other && !self.palette_open
        {
            self.menu_nav_active = if self.menu_nav_active.is_some() {
                None
            } else {
                Some(0)
            };
        }
        self.alt_down_last_frame = alt_down;

        if let Some(action) = alt_menu_action {
            self.run_menu_action(ctx, action);
        }

        if let Some(idx) = self.menu_nav_active {
            if self.palette_open
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.menu_nav_active = None;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
            {
                self.menu_nav_active = Some(if idx == 0 {
                    MENU_ITEMS.len() - 1
                } else {
                    idx - 1
                });
            } else if ctx
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
            {
                self.menu_nav_active = Some((idx + 1) % MENU_ITEMS.len());
            } else if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
            }) {
                self.menu_nav_active = None;
                self.run_menu_action(ctx, MENU_ITEMS[idx].action);
            } else {
                let mut hit = None;
                for item in MENU_ITEMS {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, item.key)) {
                        hit = Some(item.action);
                        break;
                    }
                }
                if let Some(action) = hit {
                    self.menu_nav_active = None;
                    self.run_menu_action(ctx, action);
                }
            }
        }

        if palette_pressed {
            self.menu_nav_active = None;
            if self.palette_open && self.palette_mode == PaletteMode::Commands {
                self.palette_open = false;
            } else {
                self.open_palette(PaletteMode::Commands);
            }
        }
        if quick_open_pressed {
            self.menu_nav_active = None;
            if self.palette_open && self.palette_mode == PaletteMode::QuickOpen {
                self.palette_open = false;
            } else {
                self.open_palette(PaletteMode::QuickOpen);
            }
        }
        if open_file_pressed {
            self.spawn_open_file_dialog(ctx);
        }
        if open_folder_pressed {
            self.spawn_open_folder_dialog(ctx);
        }
        if save_pressed {
            self.save_active_tab(ctx);
        }
        if sidebar_pressed {
            self.sidebar_open = !self.sidebar_open;
        }
        if console_pressed {
            self.console_open = !self.console_open;
        }
        if settings_pressed {
            self.open_settings_tab();
        }
        if eval_pressed && !self.palette_open {
            self.evaluate();
        }
        if stop_pressed {
            self.stop();
        }
        if new_tab_pressed {
            self.new_tab();
        }
        if close_tab_pressed && !self.palette_open {
            self.close_tab(self.active_tab);
        }
        if !self.palette_open && self.tabs.len() > 1 {
            if prev_tab_pressed {
                self.active_tab = if self.active_tab == 0 {
                    self.tabs.len() - 1
                } else {
                    self.active_tab - 1
                };
            } else if next_tab_pressed {
                self.active_tab = (self.active_tab + 1) % self.tabs.len();
            }
        }

        let t = self.theme();

        let (playing, current_cycle, active_spans, scope, backend_name) = {
            let st = self.audio.state.lock().unwrap();
            (
                st.playing,
                st.current_cycle,
                st.active_spans.clone(),
                st.scope_samples.clone(),
                st.backend_name.clone(),
            )
        };

        if playing {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }

        handle_window_resize(ctx);

        // Custom Title Bar (VS Code Dark Modern style, solid, extends to top of window)
        egui::TopBottomPanel::top("title_bar")
            .frame(
                egui::Frame::none()
                    .fill(t.bg_dark)
                    .inner_margin(egui::Margin::symmetric(0.0, 0.0))
                    .stroke(Stroke::new(1.0, t.border)),
            )
            .show(ctx, |ui| {
                ui.set_height(35.0);
                let title_rect = ui.max_rect();

                // Drag & double-click maximize on the title bar area (excluding right-side window controls)
                let controls_w = 132.0;
                let drag_rect = egui::Rect::from_min_max(
                    title_rect.left_top(),
                    egui::pos2(
                        (title_rect.right() - controls_w).max(title_rect.left()),
                        title_rect.bottom(),
                    ),
                );
                let drag_resp = ui.interact(
                    drag_rect,
                    ui.id().with("title_drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                }

                // Centered search / command pill (VS Code style)
                let pill_w = (title_rect.width() * 0.34).clamp(180.0, 360.0);
                let pill_rect = egui::Rect::from_center_size(
                    title_rect.center(),
                    Vec2::new(pill_w, 22.0),
                );
                if title_rect.width() > 540.0 {
                    let pill_resp = ui
                        .interact(
                            pill_rect,
                            ui.id().with("title_search_pill"),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let pill_bg = if pill_resp.hovered() {
                        t.bg_hover
                    } else {
                        t.bg_editor
                    };
                    ui.painter().rect(
                        pill_rect,
                        4.0,
                        pill_bg,
                        Stroke::new(1.0, t.border),
                    );
                    let pill_label = self
                        .workspace_dir
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("tide");
                    ui.painter().text(
                        pill_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{}  (Ctrl+P)", pill_label),
                        FontId::proportional(11.5),
                        t.text_muted,
                    );
                    if pill_resp.clicked() {
                        self.open_palette(PaletteMode::Commands);
                    }
                }

                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    ui.add(egui::Image::new(&self.logo_tex).fit_to_exact_size(Vec2::splat(15.0)));
                    ui.add_space(8.0);

                    // Minimal top menu items like VS Code (Alt / Alt+<letter> navigable)
                    let show_mnemonics = alt_down || self.menu_nav_active.is_some();
                    let mut clicked_menu_action: Option<MenuAction> = None;
                    let mut hovered_any_menu = false;
                    for (idx, item) in MENU_ITEMS.iter().enumerate() {
                        let is_selected = self.menu_nav_active == Some(idx);
                        let resp = menu_item_button(ui, item, is_selected, show_mnemonics, &t);
                        if resp.hovered() {
                            hovered_any_menu = true;
                        }
                        if resp.clicked() {
                            clicked_menu_action = Some(item.action);
                        }
                        ui.add_space(2.0);
                    }
                    if let Some(action) = clicked_menu_action {
                        self.menu_nav_active = None;
                        self.run_menu_action(ctx, action);
                    } else if self.menu_nav_active.is_some()
                        && !hovered_any_menu
                        && ctx.input(|i| i.pointer.any_pressed())
                    {
                        self.menu_nav_active = None;
                    }

                    // VS Code-style minimal window controls on the top right (painted vectors)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

                        for (kind, is_close, action) in [
                            (0u8, true, WindowAction::Close),
                            (1u8, false, WindowAction::Maximize),
                            (2u8, false, WindowAction::Minimize),
                        ] {
                            let (rect, resp) = ui
                                .allocate_exact_size(Vec2::new(44.0, 35.0), egui::Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                let bg = if is_close { t.accent_red } else { t.bg_hover };
                                ui.painter().rect_filled(rect, 0.0, bg);
                            }
                            let fg = if resp.hovered() && is_close {
                                Color32::WHITE
                            } else if resp.hovered() {
                                t.text_primary
                            } else {
                                t.text_muted
                            };
                            let c = rect.center();
                            let stroke = Stroke::new(1.2, fg);
                            match kind {
                                0 => {
                                    // Close X
                                    ui.painter().line_segment(
                                        [c + Vec2::new(-4.5, -4.5), c + Vec2::new(4.5, 4.5)],
                                        stroke,
                                    );
                                    ui.painter().line_segment(
                                        [c + Vec2::new(4.5, -4.5), c + Vec2::new(-4.5, 4.5)],
                                        stroke,
                                    );
                                }
                                1 => {
                                    // Maximize / Restore square
                                    let r = egui::Rect::from_center_size(c, Vec2::splat(9.0));
                                    ui.painter().rect_stroke(r, 0.0, stroke);
                                    if is_max {
                                        let r2 = r.translate(Vec2::new(2.0, -2.0));
                                        ui.painter().line_segment([r2.left_top(), r2.right_top()], stroke);
                                        ui.painter().line_segment([r2.right_top(), r2.right_bottom()], stroke);
                                    }
                                }
                                _ => {
                                    // Minimize -
                                    ui.painter().line_segment(
                                        [c + Vec2::new(-4.5, 0.0), c + Vec2::new(4.5, 0.0)],
                                        stroke,
                                    );
                                }
                            }
                            if resp.clicked() {
                                match action {
                                    WindowAction::Close => {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                    WindowAction::Minimize => {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                                    }
                                    WindowAction::Maximize => {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                                    }
                                }
                            }
                        }
                    });
                });
            });

        // Top Tab Bar (VS Code flat sharp tabs with top accent bar)
        egui::TopBottomPanel::top("tab_bar")
            .frame(
                egui::Frame::none()
                    .fill(t.bg_dark)
                    .inner_margin(egui::Margin::symmetric(0.0, 0.0))
                    .stroke(Stroke::new(1.0, t.border)),
            )
            .show(ctx, |ui| {
                ui.set_height(36.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mut close_idx: Option<usize> = None;
                    for (i, tab) in self.tabs.iter().enumerate() {
                        let is_active = i == self.active_tab;
                        let bg = if is_active { t.bg_editor } else { t.bg_dark };
                        let fg = if is_active { t.text_primary } else { t.text_muted };

                        let tab_resp = egui::Frame::none()
                            .fill(bg)
                            .stroke(Stroke::new(1.0, t.border))
                            .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(&tab.name).size(12.5).color(fg),
                                            )
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.active_tab = i;
                                    }
                                    ui.add_space(6.0);
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("x").size(11.5).color(t.text_muted),
                                            )
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        close_idx = Some(i);
                                    }
                                });
                            })
                            .response;
                        if is_active {
                            let top_line = egui::Rect::from_min_max(
                                tab_resp.rect.left_top(),
                                egui::pos2(tab_resp.rect.right(), tab_resp.rect.top() + 2.0),
                            );
                            ui.painter().rect_filled(top_line, 0.0, t.accent_blue);
                        }
                    }

                    if let Some(idx) = close_idx {
                        self.close_tab(idx);
                    }

                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("+").size(15.0).color(t.text_muted))
                                .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.new_tab();
                    }

                    let has_editor = self
                        .tabs
                        .get(self.active_tab)
                        .is_some_and(|tab| matches!(tab.kind, TabKind::Editor { .. }));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        let (btn_rect, btn_resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::click());
                        let btn_resp = btn_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if btn_resp.hovered() {
                            ui.painter().rect_filled(btn_rect, 4.0, t.bg_hover);
                        }
                        let c = btn_rect.center();
                        if playing {
                            let sq = egui::Rect::from_center_size(c, Vec2::splat(9.0));
                            ui.painter().rect_filled(sq, 1.5, t.accent_red);
                            if btn_resp.on_hover_text("Stop (Ctrl+.)").clicked() {
                                self.stop();
                            }
                        } else {
                            let icon_color = if has_editor {
                                t.accent_green
                            } else {
                                t.text_muted
                            };
                            let pts = vec![
                                c + Vec2::new(-3.5, -5.0),
                                c + Vec2::new(5.0, 0.0),
                                c + Vec2::new(-3.5, 5.0),
                            ];
                            ui.painter().add(egui::Shape::convex_polygon(
                                pts,
                                icon_color,
                                Stroke::NONE,
                            ));
                            if btn_resp.on_hover_text("Run (Ctrl+Enter)").clicked() {
                                self.evaluate();
                            }
                        }
                    });
                });
            });

        // Bottom Status Bar (solid, single-line, never expands)
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(t.bg_dark)
                    .inner_margin(egui::Margin::symmetric(14.0, 4.0))
                    .stroke(Stroke::new(1.0, t.border)),
            )
            .show(ctx, |ui| {
                ui.set_height(26.0);
                ui.horizontal_centered(|ui| {
                    let dot_color = if playing { t.accent_green } else { t.text_muted };
                    let (dot_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 3.5, dot_color);
                    ui.add_space(6.0);

                    let err_count = self.console_entries.iter().filter(|e| e.is_error).count();
                    let console_lbl = if err_count > 0 {
                        format!("Console ({} err)", err_count)
                    } else {
                        "Console".to_string()
                    };
                    let console_color = if err_count > 0 {
                        t.accent_red
                    } else if self.console_open {
                        t.accent_blue
                    } else {
                        t.text_muted
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(console_lbl).size(11.5).color(console_color),
                            )
                            .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.console_open = !self.console_open;
                    }

                    ui.add_space(10.0);
                    let msg_color = if self.is_error {
                        t.accent_red
                    } else {
                        t.text_muted
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.status_msg).size(11.5).color(msg_color),
                        )
                        .truncate(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("Strudel").size(11.5).color(t.text_muted));
                        ui.add_space(16.0);
                        ui.label(RichText::new(t.name).size(11.5).color(t.text_muted));
                        ui.add_space(16.0);
                        let bpm = self.settings.cps * 240.0;
                        ui.label(
                            RichText::new(format!("CPS {:.2} ({:.0} BPM)", self.settings.cps, bpm))
                                .size(11.5)
                                .color(t.text_muted),
                        );
                        if playing {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(format!("cycle {:.1}", current_cycle))
                                    .size(11.5)
                                    .color(t.accent_blue),
                            );
                        }
                    });
                });
            });

        // Compact, capped-height Console Drawer (cannot grow big or cover everything)
        if self.console_open {
            egui::TopBottomPanel::bottom("console_panel")
                .resizable(true)
                .default_height(130.0)
                .min_height(64.0)
                .max_height(190.0)
                .frame(
                    egui::Frame::none()
                        .fill(t.bg_dark)
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                        .stroke(Stroke::new(1.0, t.border)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("CONSOLE")
                                .size(11.0)
                                .strong()
                                .color(t.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("x").size(12.0).color(t.text_muted),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.console_open = false;
                            }
                            ui.add_space(10.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Clear").size(11.5).color(t.text_muted),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.console_entries.clear();
                                self.is_error = false;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::both()
                        .auto_shrink([false; 2])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if self.console_entries.is_empty() {
                                ui.label(
                                    RichText::new("No output")
                                        .size(12.0)
                                        .color(t.text_muted),
                                );
                            }
                            for entry in &self.console_entries {
                                let col = if entry.is_error {
                                    t.accent_red
                                } else {
                                    t.text_primary
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.text)
                                            .font(FontId::new(12.0, FontFamily::Monospace))
                                            .color(col),
                                    )
                                    .extend(),
                                );
                                ui.add_space(2.0);
                            }
                        });
                });
        }

        // Left Explorer Sidebar (no icon rail on far left, solid VS Code style, painted > / v chevrons)
        if self.sidebar_open {
            egui::SidePanel::left("file_sidebar")
                .default_width(235.0)
                .width_range(170.0..=340.0)
                .frame(
                    egui::Frame::none()
                        .fill(t.bg_dark)
                        .inner_margin(egui::Margin::symmetric(12.0, 12.0))
                        .stroke(Stroke::new(1.0, t.border)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("EXPLORER")
                                .size(11.0)
                                .strong()
                                .color(t.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Open").size(11.5).color(t.text_muted),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.spawn_open_folder_dialog(ctx);
                            }
                            ui.add_space(8.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("+").size(14.5).color(t.text_muted),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.new_tab();
                            }
                        });
                    });

                    ui.add_space(10.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if section_header(
                            ui,
                            "OPEN EDITORS",
                            self.open_editors_expanded,
                            &t,
                        ) {
                            self.open_editors_expanded = !self.open_editors_expanded;
                        }

                        if self.open_editors_expanded {
                            ui.add_space(4.0);
                            if !self.tabs.iter().any(|tab| !tab.is_settings()) {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("No open editors")
                                                .size(12.0)
                                                .color(t.text_muted),
                                        );
                                    });
                            } else {
                                let mut switch_to: Option<usize> = None;
                                for (i, tab) in self.tabs.iter().enumerate() {
                                    if tab.is_settings() {
                                        continue;
                                    }
                                    let is_active = i == self.active_tab;
                                    let row_bg = if is_active {
                                        t.bg_hover
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let fg = if is_active {
                                        t.text_primary
                                    } else {
                                        t.text_muted
                                    };
                                    let resp = egui::Frame::none()
                                        .fill(row_bg)
                                        .rounding(3.0)
                                        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.add_space(12.0);
                                                if is_active && playing {
                                                    let (dot_r, _) = ui.allocate_exact_size(
                                                        Vec2::splat(8.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().circle_filled(
                                                        dot_r.center(),
                                                        3.0,
                                                        t.accent_green,
                                                    );
                                                    ui.add_space(4.0);
                                                }
                                                ui.label(
                                                    RichText::new(&tab.name).size(12.5).color(fg),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        switch_to = Some(i);
                                    }
                                    ui.add_space(1.0);
                                }
                                if let Some(i) = switch_to {
                                    self.active_tab = i;
                                }
                            }
                        }

                        ui.add_space(10.0);

                        let folder_title = self
                            .workspace_dir
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_uppercase())
                            .unwrap_or_else(|| "FOLDER".to_string());

                        if section_header(ui, &folder_title, self.folder_expanded, &t) {
                            self.folder_expanded = !self.folder_expanded;
                        }

                        if self.folder_expanded {
                            ui.add_space(4.0);
                            if self.workspace_dir.is_some() {
                                if self.workspace_tree.is_empty() {
                                    ui.label(
                                        RichText::new("Empty folder")
                                            .size(12.0)
                                            .color(t.text_muted),
                                    );
                                } else {
                                    let active_path =
                                        self.tabs.get(self.active_tab).and_then(|tab| {
                                            match &tab.kind {
                                                TabKind::Editor { path, .. } => path.clone(),
                                                TabKind::Settings => None,
                                            }
                                        });
                                    let mut open_path: Option<PathBuf> = None;
                                    render_workspace_tree(
                                        ui,
                                        &mut self.workspace_tree,
                                        0,
                                        &t,
                                        active_path.as_deref(),
                                        &mut open_path,
                                    );
                                    if let Some(p) = open_path {
                                        self.open_file_from_path(p);
                                    }
                                }
                            } else {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                                    .show(ui, |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Open Folder...")
                                                        .size(12.5)
                                                        .color(t.accent_blue),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.spawn_open_folder_dialog(ctx);
                                        }
                                    });
                            }
                        }
                    });
                });
        }

        // Central Editor Area
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(t.bg_editor)
                    .inner_margin(egui::Margin::symmetric(0.0, 0.0)),
            )
            .show(ctx, |ui| {
                // Subtle breadcrumb bar
                egui::Frame::none()
                    .fill(t.bg_editor)
                    .inner_margin(egui::Margin::symmetric(18.0, 9.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let breadcrumb = self
                                .tabs
                                .get(self.active_tab)
                                .map(|tab| format!("tide / {}", tab.name))
                                .unwrap_or_else(|| "tide".to_string());
                            ui.label(
                                RichText::new(breadcrumb)
                                    .size(12.0)
                                    .color(t.text_muted),
                            );

                            if self.settings.show_visualizer && playing {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(120.0, 16.0),
                                            egui::Sense::hover(),
                                        );
                                        let painter = ui.painter_at(rect);
                                        let mid_y = rect.center().y;
                                        let step = rect.width() / scope.len().max(1) as f32;
                                        let points: Vec<egui::Pos2> = scope
                                            .iter()
                                            .enumerate()
                                            .map(|(i, &s)| {
                                                egui::pos2(
                                                    rect.left() + i as f32 * step,
                                                    mid_y - s.clamp(-1.0, 1.0) * (rect.height() * 0.45),
                                                )
                                            })
                                            .collect();
                                        if points.len() > 1 {
                                            painter.add(egui::Shape::line(
                                                points,
                                                Stroke::new(1.2, t.accent_blue),
                                            ));
                                        }
                                    },
                                );
                            }
                        });
                    });

                if self.tabs.is_empty() {
                    let avail = ui.available_size();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(((avail.y - 250.0) * 0.42).max(24.0));
                                ui.add(
                                    egui::Image::new(&self.logo_tex)
                                        .fit_to_exact_size(Vec2::splat(44.0)),
                                );
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new("Choose a file to start")
                                        .size(15.0)
                                        .color(t.text_primary),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "Open a Strudel file, open a folder, or create a new tab",
                                    )
                                    .size(12.5)
                                    .color(t.text_muted),
                                );
                                ui.add_space(20.0);

                                let mut action_choice: Option<u8> = None;
                                for (idx, label, shortcut) in [
                                    (0u8, "Open File...", "Ctrl+O"),
                                    (1u8, "Open Folder...", "Ctrl+Shift+O"),
                                    (2u8, "New File", "Ctrl+N"),
                                    (3u8, "Command Palette", "Ctrl+P"),
                                ] {
                                    let resp = egui::Frame::none()
                                        .fill(Color32::TRANSPARENT)
                                        .rounding(4.0)
                                        .inner_margin(egui::Margin::symmetric(14.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.set_width(240.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(label)
                                                        .size(12.5)
                                                        .color(t.accent_blue),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(shortcut)
                                                                .font(FontId::new(
                                                                    11.5,
                                                                    FontFamily::Monospace,
                                                                ))
                                                                .color(t.text_muted),
                                                        );
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.hovered() {
                                        ui.painter().rect_stroke(
                                            resp.rect,
                                            4.0,
                                            Stroke::new(1.0, t.border),
                                        );
                                    }
                                    if resp.clicked() {
                                        action_choice = Some(idx);
                                    }
                                    ui.add_space(2.0);
                                }
                                match action_choice {
                                    Some(0) => self.spawn_open_file_dialog(ctx),
                                    Some(1) => self.spawn_open_folder_dialog(ctx),
                                    Some(2) => self.new_tab(),
                                    Some(3) => self.open_palette(PaletteMode::Commands),
                                    _ => {}
                                }
                            });
                        });
                } else if self.tabs[self.active_tab].is_settings() {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            egui::Frame::none()
                                .inner_margin(egui::Margin::symmetric(32.0, 22.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(540.0);
                                    ui.label(
                                        RichText::new("Settings")
                                            .size(18.0)
                                            .strong()
                                            .color(t.text_primary),
                                    );
                                    ui.add_space(16.0);

                                    ui.label(RichText::new("Audio").strong().color(t.text_primary));
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Master Gain").color(t.text_muted));
                                        ui.add_space(8.0);
                                        if ui
                                            .add(egui::Slider::new(
                                                &mut self.settings.master_gain,
                                                0.0..=1.2,
                                            ))
                                            .changed()
                                        {
                                            if let Ok(mut st) = self.audio.state.lock() {
                                                st.master_gain = self.settings.master_gain;
                                            }
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Tempo (CPS)").color(t.text_muted));
                                        ui.add_space(8.0);
                                        if ui
                                            .add(egui::Slider::new(
                                                &mut self.settings.cps,
                                                0.1..=2.0,
                                            ))
                                            .changed()
                                        {
                                            if let Ok(mut st) = self.audio.state.lock() {
                                                st.cps = self.settings.cps;
                                            }
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!("Backend: {}", backend_name))
                                            .size(11.5)
                                            .color(t.text_muted),
                                    );

                                    ui.add_space(16.0);
                                    ui.separator();
                                    ui.add_space(12.0);

                                    ui.label(
                                        RichText::new("Appearance")
                                            .strong()
                                            .color(t.text_primary),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Theme").color(t.text_muted));
                                        ui.add_space(8.0);
                                        let mut selected = self.settings.theme_idx;
                                        egui::ComboBox::from_id_salt("theme_picker")
                                            .selected_text(THEMES[selected].name)
                                            .show_ui(ui, |ui| {
                                                for (i, theme) in THEMES.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut selected,
                                                        i,
                                                        theme.name,
                                                    );
                                                }
                                            });
                                        if selected != self.settings.theme_idx {
                                            self.settings.theme_idx = selected;
                                            apply_theme(ctx, &THEMES[selected]);
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Font Size").color(t.text_muted));
                                        ui.add_space(8.0);
                                        ui.add(egui::Slider::new(
                                            &mut self.settings.font_size,
                                            11.0..=22.0,
                                        ));
                                    });
                                    ui.add_space(4.0);
                                    ui.checkbox(
                                        &mut self.settings.show_line_numbers,
                                        "Show line numbers",
                                    );
                                    ui.checkbox(
                                        &mut self.settings.show_visualizer,
                                        "Show waveform",
                                    );

                                    ui.add_space(16.0);
                                    ui.separator();
                                    ui.add_space(12.0);

                                    ui.label(
                                        RichText::new("Shortcuts").strong().color(t.text_primary),
                                    );
                                    ui.add_space(6.0);
                                    for (key, desc) in [
                                        ("Ctrl+Enter", "Evaluate & Play"),
                                        ("Ctrl+.", "Stop Playback"),
                                        ("Ctrl+O", "Open File"),
                                        ("Ctrl+Shift+O", "Open Folder"),
                                        ("Ctrl+P", "Command Palette"),
                                        ("Ctrl+Shift+P", "Quick Open"),
                                        ("Ctrl+S", "Save File"),
                                        ("Ctrl+N", "New Tab"),
                                        ("Ctrl+W", "Close Tab"),
                                        ("Ctrl+Tab", "Next Tab"),
                                        ("Ctrl+Shift+Tab", "Previous Tab"),
                                        ("Ctrl+Z", "Undo"),
                                        ("Ctrl+Shift+Z", "Redo"),
                                        ("Ctrl+/", "Toggle Comment"),
                                        ("Alt / Alt+F..S", "Menu Navigation"),
                                        ("Ctrl+,", "Open Settings"),
                                        ("Ctrl+B", "Toggle Explorer"),
                                        ("Ctrl+J", "Toggle Console"),
                                    ] {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("{:<24}", key))
                                                    .font(FontId::new(12.0, FontFamily::Monospace))
                                                    .color(t.accent_blue),
                                            );
                                            ui.label(
                                                RichText::new(desc).size(12.0).color(t.text_muted),
                                            );
                                        });
                                        ui.add_space(2.0);
                                    }
                                });
                        });
                } else {
                    egui::ScrollArea::both()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            let font_size = self.settings.font_size;
                            let code_lines = match &self.tabs[self.active_tab].kind {
                                TabKind::Editor { code, .. } => code.lines().count().max(1),
                                TabKind::Settings => 1,
                            };
                            egui::Frame::none()
                                .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        if self.settings.show_line_numbers {
                                            let mut nums = String::new();
                                            for i in 1..=code_lines {
                                                nums.push_str(&format!("{:>3}\n", i));
                                            }
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(nums)
                                                        .font(FontId::new(
                                                            font_size,
                                                            FontFamily::Monospace,
                                                        ))
                                                        .color(t.text_muted),
                                                )
                                                .selectable(false),
                                            );
                                            ui.add_space(12.0);
                                        }

                                        let mut layouter =
                                            |ui: &egui::Ui, string: &str, _wrap_width: f32| {
                                                let mut job =
                                                    highlight_strudel(string, font_size, &t);
                                                job.wrap.max_width = f32::INFINITY;
                                                ui.fonts(|f| f.layout_job(job))
                                            };

                                        if let TabKind::Editor { code, .. } =
                                            &mut self.tabs[self.active_tab].kind
                                        {
                                            let editor_id =
                                                ui.make_persistent_id("strudel_code_editor");
                                            if !self.palette_open {
                                                handle_toggle_comment_shortcut(
                                                    ui,
                                                    editor_id,
                                                    code,
                                                );
                                            }

                                            let avail = ui.available_size();
                                            let output = egui::TextEdit::multiline(code)
                                                .id(editor_id)
                                                .font(FontId::new(font_size, FontFamily::Monospace))
                                                .frame(false)
                                                .code_editor()
                                                .desired_width(avail.x)
                                                .min_size(avail)
                                                .layouter(&mut layouter)
                                                .show(ui);

                                            if playing
                                                && self.evaluated_code.as_deref()
                                                    == Some(code.as_str())
                                            {
                                                let painter =
                                                    ui.painter_at(output.text_clip_rect);
                                                let offset = output.galley_pos.to_vec2();
                                                for &(b_start, b_end) in &active_spans {
                                                    if b_end <= code.len() && b_start < b_end {
                                                        let c0 = code[..b_start].chars().count();
                                                        let c1 = code[..b_end].chars().count();
                                                        let r0 = output.galley.pos_from_cursor(
                                                            &output.galley.from_ccursor(
                                                                egui::text::CCursor::new(c0),
                                                            ),
                                                        );
                                                        let r1 = output.galley.pos_from_cursor(
                                                            &output.galley.from_ccursor(
                                                                egui::text::CCursor::new(c1),
                                                            ),
                                                        );
                                                        let box_rect = egui::Rect::from_min_max(
                                                            r0.min + offset,
                                                            r1.max + offset,
                                                        )
                                                        .expand2(Vec2::new(2.5, 1.0));
                                                        painter.rect_stroke(
                                                            box_rect,
                                                            1.0,
                                                            Stroke::new(1.2, Color32::WHITE),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    });
                                });
                        });
                }
            });

        // Command Palette (Zed style)
        if self.palette_open {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.palette_open = false;
            } else {
                let items = self.build_palette_items();
                let query = self.palette_query.trim().to_lowercase();
                let filtered: Vec<&PaletteItem> = items
                    .iter()
                    .filter(|item| {
                        query.is_empty() || item.label.to_lowercase().contains(&query)
                    })
                    .collect();

                if self.palette_selected >= filtered.len() {
                    self.palette_selected = filtered.len().saturating_sub(1);
                }

                if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !filtered.is_empty() {
                    self.palette_selected = (self.palette_selected + 1) % filtered.len();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !filtered.is_empty() {
                    self.palette_selected = if self.palette_selected == 0 {
                        filtered.len() - 1
                    } else {
                        self.palette_selected - 1
                    };
                }

                let mut trigger_action: Option<PaletteAction> = None;
                if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(item) = filtered.get(self.palette_selected) {
                        trigger_action = Some(item.action.clone());
                    }
                }

                egui::Window::new("command_palette")
                    .title_bar(false)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 82.0))
                    .fixed_size(Vec2::new(500.0, 340.0))
                    .frame(
                        egui::Frame::none()
                            .fill(t.bg_dark)
                            .stroke(Stroke::new(1.0, t.border))
                            .inner_margin(egui::Margin::same(14.0))
                            .rounding(6.0),
                    )
                    .show(ctx, |ui| {
                        let hint = match self.palette_mode {
                            PaletteMode::Commands => "Type a command or theme...",
                            PaletteMode::QuickOpen => "Go to file or tab...",
                        };
                        let resp = ui.add_sized(
                            Vec2::new(ui.available_width(), 30.0),
                            egui::TextEdit::singleline(&mut self.palette_query)
                                .hint_text(hint)
                                .font(FontId::new(13.0, FontFamily::Monospace)),
                        );
                        if self.palette_focus_pending {
                            resp.request_focus();
                            self.palette_focus_pending = false;
                        }
                        if resp.changed() {
                            self.palette_selected = 0;
                        }

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);

                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                if filtered.is_empty() {
                                    ui.label(
                                        RichText::new("No matching commands")
                                            .size(12.0)
                                            .color(t.text_muted),
                                    );
                                }
                                for (idx, item) in filtered.iter().enumerate() {
                                    let is_sel = idx == self.palette_selected;
                                    let row_bg = if is_sel { t.bg_hover } else { Color32::TRANSPARENT };
                                    let row_resp = egui::Frame::none()
                                        .fill(row_bg)
                                        .rounding(4.0)
                                        .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let lbl_color = if is_sel {
                                                    t.text_primary
                                                } else {
                                                    t.text_muted
                                                };
                                                ui.label(
                                                    RichText::new(&item.label)
                                                        .size(12.5)
                                                        .color(lbl_color),
                                                );
                                                if !item.shortcut.is_empty() {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(&item.shortcut)
                                                                    .size(11.0)
                                                                    .color(t.accent_blue),
                                                            );
                                                        },
                                                    );
                                                }
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if row_resp.hovered() {
                                        self.palette_selected = idx;
                                    }
                                    if row_resp.clicked() {
                                        trigger_action = Some(item.action.clone());
                                    }
                                    ui.add_space(2.0);
                                }
                            });
                    });

                if let Some(action) = trigger_action {
                    self.run_palette_action(ctx, action);
                }
            }
        }

        // Crisp 1px outer window border for the borderless window
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("window_border"),
        ))
        .rect_stroke(ctx.screen_rect(), 0.0, Stroke::new(1.0, t.border));
    }
}

fn highlight_strudel(text: &str, font_size: f32, t: &Theme) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font_id = FontId::new(font_size, FontFamily::Monospace);

    let type_color = if t.is_dark {
        Color32::from_rgb(78, 201, 176)
    } else {
        Color32::from_rgb(38, 127, 153)
    };

    let control_keywords = [
        "function", "const", "let", "var", "return", "if", "else", "for", "while",
        "export", "import", "from", "new", "typeof", "true", "false", "null", "undefined",
        "type", "interface", "class", "extends", "implements",
    ];
    let type_keywords = [
        "number", "string", "boolean", "void", "any", "unknown", "never", "object", "symbol",
    ];
    let strudel_keywords = [
        "stack", "cat", "slowcat", "seq", "fastcat", "sequence", "arrange", "timeCat",
        "s", "sound", "note", "n", "pure", "silence", "samples", "register", "slider",
        "setcps", "setCps", "setcpm", "setCpm", "setbpm", "setBpm", "hush", "all",
        "sine", "cosine", "saw", "tri", "triangle", "square", "rand", "irand", "perlin",
        "choose", "wchoose", "run", "scan", "scale", "chord", "voicing",
        "fast", "slow", "rev", "gain", "pan", "lpf", "hpf", "cutoff", "attack", "decay",
        "release", "cpm", "cps", "fmap", "innerJoin", "outerJoin", "join", "restart",
        "speed", "mask", "struct", "range", "rangex", "segment", "jux", "every",
        "sometimes", "often", "rarely", "degradeBy", "superimpose", "layer", "off",
    ];

    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Line comment
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            job.append(
                &text[start..i],
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: t.text_muted,
                    ..Default::default()
                },
            );
            continue;
        }

        // Block comment
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            }
            job.append(
                &text[start..i],
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: t.text_muted,
                    ..Default::default()
                },
            );
            continue;
        }

        // String literal
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < bytes.len() {
                i += 1;
            }
            job.append(
                &text[start..i],
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: t.accent_green,
                    ..Default::default()
                },
            );
            continue;
        }

        // Identifier / keyword / type hint
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$') {
                i += 1;
            }
            let word = &text[start..i];
            let mut look = i;
            while look < bytes.len() && bytes[look] == b' ' {
                look += 1;
            }
            let is_call = look < bytes.len() && bytes[look] == b'(';
            let is_method = start > 0 && bytes[start - 1] == b'.';
            let is_pascal = word.chars().next().is_some_and(|c| c.is_ascii_uppercase());

            let color = if control_keywords.contains(&word) {
                t.accent_purple
            } else if type_keywords.contains(&word) || is_pascal {
                type_color
            } else if strudel_keywords.contains(&word) || is_call || is_method {
                t.accent_blue
            } else {
                t.text_primary
            };
            job.append(
                word,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color,
                    ..Default::default()
                },
            );
            continue;
        }

        // Number
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            job.append(
                &text[start..i],
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: t.accent_orange,
                    ..Default::default()
                },
            );
            continue;
        }

        // Single char (UTF-8 safe)
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        job.append(
            &text[i..i + ch_len],
            0.0,
            egui::TextFormat {
                font_id: font_id.clone(),
                color: t.text_primary,
                ..Default::default()
            },
        );
        i += ch_len;
    }

    job
}

#[derive(Clone, Copy)]
enum WindowAction {
    Close,
    Minimize,
    Maximize,
}

fn handle_window_resize(ctx: &egui::Context) {
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_max {
        return;
    }

    let screen = ctx.screen_rect();
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let Some(pos) = pointer_pos else {
        return;
    };

    let margin = 5.0;
    let left = pos.x - screen.left() <= margin;
    let right = screen.right() - pos.x <= margin;
    let top = pos.y - screen.top() <= margin;
    let bottom = screen.bottom() - pos.y <= margin;

    let dir = match (left, right, top, bottom) {
        (true, false, true, false) => Some(egui::ResizeDirection::NorthWest),
        (false, true, true, false) => Some(egui::ResizeDirection::NorthEast),
        (true, false, false, true) => Some(egui::ResizeDirection::SouthWest),
        (false, true, false, true) => Some(egui::ResizeDirection::SouthEast),
        (true, false, false, false) => Some(egui::ResizeDirection::West),
        (false, true, false, false) => Some(egui::ResizeDirection::East),
        (false, false, true, false) => Some(egui::ResizeDirection::North),
        (false, false, false, true) => Some(egui::ResizeDirection::South),
        _ => None,
    };

    if let Some(d) = dir {
        let cursor = match d {
            egui::ResizeDirection::North | egui::ResizeDirection::South => {
                egui::CursorIcon::ResizeVertical
            }
            egui::ResizeDirection::East | egui::ResizeDirection::West => {
                egui::CursorIcon::ResizeHorizontal
            }
            egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                egui::CursorIcon::ResizeNwSe
            }
            egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                egui::CursorIcon::ResizeNeSw
            }
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn is_kde_desktop() -> bool {
    std::env::var("KDE_FULL_SESSION").is_ok()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.to_uppercase().contains("KDE"))
            .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn pick_file_dialog(_start_dir: Option<&Path>) -> Option<PathBuf> {
    let out = Command::new("osascript")
        .args(["-e", "POSIX path of (choose file with prompt \"Open Pattern File\")"])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn pick_file_dialog(start_dir: Option<&Path>) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let init = start_dir
        .map(|d| d.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let ps = format!(
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; if ('{init}' -ne '') {{ $d.InitialDirectory = '{init}' }}; if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn pick_file_dialog(start_dir: Option<&Path>) -> Option<PathBuf> {
    if is_kde_desktop() {
        let dir_arg = start_dir
            .map(|d| d.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string());
        if let Ok(out) = Command::new("kdialog")
            .args(["--getopenfilename", &dir_arg])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(PathBuf::from(s));
                }
            }
            return None;
        }
    }
    let mut cmd = Command::new("zenity");
    cmd.args(["--file-selection", "--title=Open Pattern File"]);
    if let Some(dir) = start_dir {
        cmd.arg(format!("--filename={}/", dir.display()));
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        return None;
    }
    let dir_arg = start_dir
        .map(|d| d.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());
    if let Ok(out) = Command::new("kdialog")
        .args(["--getopenfilename", &dir_arg])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn pick_folder_dialog(_start_dir: Option<&Path>) -> Option<PathBuf> {
    let out = Command::new("osascript")
        .args(["-e", "POSIX path of (choose folder with prompt \"Open Folder\")"])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn pick_folder_dialog(start_dir: Option<&Path>) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let init = start_dir
        .map(|d| d.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let ps = format!(
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; if ('{init}' -ne '') {{ $d.SelectedPath = '{init}' }}; if ($d.ShowDialog() -eq 'OK') {{ $d.SelectedPath }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn pick_folder_dialog(start_dir: Option<&Path>) -> Option<PathBuf> {
    // Prefer kdialog for folder picking when available because it shows a dedicated directory tree.
    let dir_arg = start_dir
        .map(|d| d.to_string_lossy().to_string())
        .unwrap_or_else(|| {
            std::env::var("HOME").unwrap_or_else(|_| ".".to_string())
        });
    if let Ok(out) = Command::new("kdialog")
        .args(["--getexistingdirectory", &dir_arg])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        return None;
    }
    let mut cmd = Command::new("zenity");
    cmd.args([
        "--file-selection",
        "--directory",
        "--title=Open Folder",
    ]);
    if let Some(dir) = start_dir {
        cmd.arg(format!("--filename={}/", dir.display()));
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn save_file_dialog(_start_dir: Option<&Path>, default_name: &str) -> Option<PathBuf> {
    let escaped = default_name.replace('"', "\\\"");
    let script = format!("POSIX path of (choose file name with prompt \"Save Pattern File\" default name \"{escaped}\")");
    let out = Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn save_file_dialog(start_dir: Option<&Path>, default_name: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let init = start_dir
        .map(|d| d.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let name = default_name.replace('\'', "''");
    let ps = format!(
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; $d.FileName = '{name}'; if ('{init}' -ne '') {{ $d.InitialDirectory = '{init}' }}; if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn save_file_dialog(start_dir: Option<&Path>, default_name: &str) -> Option<PathBuf> {
    let target = match start_dir {
        Some(dir) => dir.join(default_name),
        None => PathBuf::from(default_name),
    };
    if is_kde_desktop() {
        if let Ok(out) = Command::new("kdialog")
            .args(["--getsavefilename", &target.to_string_lossy()])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(PathBuf::from(s));
                }
            }
            return None;
        }
    }
    let mut cmd = Command::new("zenity");
    cmd.args([
        "--file-selection",
        "--save",
        "--confirm-overwrite",
        "--title=Save Pattern File",
    ]);
    cmd.arg(format!("--filename={}", target.display()));
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        return None;
    }
    if let Ok(out) = Command::new("kdialog")
        .args(["--getsavefilename", &target.to_string_lossy()])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

fn scan_workspace_tree(dir: &Path, depth: usize) -> Vec<WorkspaceNode> {
    if depth > 4 {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            let children = scan_workspace_tree(&path, depth + 1);
            dirs.push(WorkspaceNode {
                name,
                path,
                is_dir: true,
                expanded: false,
                children,
            });
        } else {
            files.push(WorkspaceNode {
                name,
                path,
                is_dir: false,
                expanded: false,
                children: Vec::new(),
            });
        }
    }
    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs.extend(files);
    dirs
}

fn collect_tree_files(nodes: &[WorkspaceNode]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for node in nodes {
        if node.is_dir {
            out.extend(collect_tree_files(&node.children));
        } else {
            out.push(node.path.clone());
        }
    }
    out
}

fn paint_chevron(ui: &egui::Ui, rect: egui::Rect, expanded: bool, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.4, color);
    if expanded {
        // Down chevron 'v'
        ui.painter()
            .line_segment([c + Vec2::new(-3.5, -1.5), c + Vec2::new(0.0, 2.0)], stroke);
        ui.painter()
            .line_segment([c + Vec2::new(0.0, 2.0), c + Vec2::new(3.5, -1.5)], stroke);
    } else {
        // Right chevron '>'
        ui.painter()
            .line_segment([c + Vec2::new(-1.5, -3.5), c + Vec2::new(2.0, 0.0)], stroke);
        ui.painter()
            .line_segment([c + Vec2::new(2.0, 0.0), c + Vec2::new(-1.5, 3.5)], stroke);
    }
}

fn section_header(ui: &mut egui::Ui, title: &str, expanded: bool, t: &Theme) -> bool {
    let resp = egui::Frame::none()
        .fill(Color32::TRANSPARENT)
        .inner_margin(egui::Margin::symmetric(2.0, 3.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (chev_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                paint_chevron(ui, chev_rect, expanded, t.text_muted);
                ui.add_space(4.0);
                ui.label(RichText::new(title).size(11.0).strong().color(t.text_muted));
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.clicked()
}

fn single_line_preview(s: &str, max_chars: usize) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(s)
        .replace('\t', " ");
    if line.chars().count() > max_chars {
        let truncated: String = line.chars().take(max_chars).collect();
        format!("{}...", truncated)
    } else {
        line
    }
}

fn render_workspace_tree(
    ui: &mut egui::Ui,
    nodes: &mut [WorkspaceNode],
    depth: usize,
    t: &Theme,
    active_path: Option<&Path>,
    open_path: &mut Option<PathBuf>,
) {
    let indent = depth as f32 * 14.0;
    for node in nodes.iter_mut() {
        if node.is_dir {
            let resp = egui::Frame::none()
                .fill(Color32::TRANSPARENT)
                .rounding(3.0)
                .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if indent > 0.0 {
                            ui.add_space(indent);
                        }
                        let (chev_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                        paint_chevron(ui, chev_rect, node.expanded, t.text_muted);
                        ui.add_space(5.0);
                        ui.label(RichText::new(&node.name).size(12.5).color(t.text_muted));
                    });
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                node.expanded = !node.expanded;
            }
            ui.add_space(1.0);
            if node.expanded {
                render_workspace_tree(
                    ui,
                    &mut node.children,
                    depth + 1,
                    t,
                    active_path,
                    open_path,
                );
            }
        } else {
            let is_open_active = active_path.is_some_and(|p| p == node.path);
            let row_bg = if is_open_active {
                t.bg_hover
            } else {
                Color32::TRANSPARENT
            };
            let fg = if is_open_active {
                t.text_primary
            } else {
                t.text_muted
            };
            let resp = egui::Frame::none()
                .fill(row_bg)
                .rounding(3.0)
                .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if indent > 0.0 {
                            ui.add_space(indent);
                        }
                        ui.add_space(17.0);
                        ui.label(RichText::new(&node.name).size(12.5).color(fg));
                    });
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                *open_path = Some(node.path.clone());
            }
            ui.add_space(1.0);
        }
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback_paths: &[(&str, &str)] = &[
        (
            "dejavu_mono",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
        (
            "dejavu_mono_alt",
            "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        ),
        (
            "noto_mono",
            "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        ),
        (
            "noto_mono_vf",
            "/usr/share/fonts/google-noto-vf/NotoSansMono[wght].ttf",
        ),
        (
            "liberation_mono",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ),
        (
            "adwaita_mono",
            "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-Regular.ttf",
        ),
        (
            "noto_symbols2",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        ),
        ("symbola", "/usr/share/fonts/gdouros-symbola/Symbola.ttf"),
        (
            "macos_courier",
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
        ),
        ("win_consolas", "C:\\Windows\\Fonts\\consola.ttf"),
    ];
    for &(name, path) in fallback_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes));
            if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                family.push(name.to_owned());
            }
            if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                family.push(name.to_owned());
            }
        }
    }
    ctx.set_fonts(fonts);
}

fn menu_item_button(
    ui: &mut egui::Ui,
    item: &MenuItemDef,
    selected: bool,
    show_mnemonic: bool,
    t: &Theme,
) -> egui::Response {
    let font_id = FontId::proportional(12.0);
    let fg = if selected {
        t.text_primary
    } else {
        t.text_muted
    };
    let mut job = egui::text::LayoutJob::default();
    if show_mnemonic && item.mnemonic_idx < item.label.len() {
        let ch_len = item.label[item.mnemonic_idx..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        let prefix = &item.label[..item.mnemonic_idx];
        let mnemonic = &item.label[item.mnemonic_idx..item.mnemonic_idx + ch_len];
        let suffix = &item.label[item.mnemonic_idx + ch_len..];
        if !prefix.is_empty() {
            job.append(
                prefix,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: fg,
                    ..Default::default()
                },
            );
        }
        job.append(
            mnemonic,
            0.0,
            egui::TextFormat {
                font_id: font_id.clone(),
                color: fg,
                underline: Stroke::new(1.0, fg),
                ..Default::default()
            },
        );
        if !suffix.is_empty() {
            job.append(
                suffix,
                0.0,
                egui::TextFormat {
                    font_id,
                    color: fg,
                    ..Default::default()
                },
            );
        }
    } else {
        job.append(
            item.label,
            0.0,
            egui::TextFormat {
                font_id,
                color: fg,
                ..Default::default()
            },
        );
    }

    let bg = if selected {
        t.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    egui::Frame::none()
        .fill(bg)
        .rounding(3.0)
        .inner_margin(egui::Margin::symmetric(6.0, 3.0))
        .show(ui, |ui| {
            ui.add(egui::Label::new(job).selectable(false));
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_icon(std::sync::Arc::new(logo::window_icon()))
            .with_inner_size([960.0, 620.0])
            .with_min_inner_size([560.0, 360.0])
            .with_title("tide"),
        ..Default::default()
    };

    eframe::run_native(
        "tide",
        options,
        Box::new(|cc| Ok(Box::new(StrudelApp::new(cc)))),
    )
}

/// Reads palette shortcuts, returning `(command_palette_pressed, quick_open_pressed)`.
fn read_palette_shortcuts(ctx: &egui::Context) -> (bool, bool) {
    let quick_open = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::P)
    });
    let palette = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::P));
    (palette, quick_open)
}

/// Applies `Ctrl+/` line-comment toggling to a focused `TextEdit` and records an undo/redo step.
fn handle_toggle_comment_shortcut(ui: &egui::Ui, editor_id: egui::Id, code: &mut String) {
    if !ui.memory(|m| m.has_focus(editor_id))
        || !ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Slash))
    {
        return;
    }
    let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
    let old_range = state.cursor.char_range().unwrap_or_default();
    let old_code = code.clone();
    let new_range = toggle_line_comments(code, old_range);
    if *code != old_code {
        let now = ui.ctx().input(|i| i.time);
        let mut undoer = state.undoer();
        undoer.add_undo(&(old_range, old_code));
        let new_state = (new_range, code.clone());
        undoer.feed_state(now, &new_state);
        undoer.add_undo(&new_state);
        state.set_undoer(undoer);
    }
    state.cursor.set_char_range(Some(new_range));
    state.store(ui.ctx(), editor_id);
}

/// Rewrites `Ctrl+Shift+Z` key presses to `Ctrl+Y` so `egui::TextEdit` performs redo instead of undo.
fn rewrite_ctrl_shift_z_events(events: &mut [egui::Event]) {
    for ev in events {
        if let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = ev
        {
            if *key == egui::Key::Z
                && (modifiers.ctrl || modifiers.command)
                && modifiers.shift
                && !modifiers.alt
            {
                *key = egui::Key::Y;
                modifiers.shift = false;
                modifiers.command = true;
            }
        }
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn char_pos_to_line_col(lines: &[&str], char_idx: usize) -> (usize, usize) {
    let mut offset = 0usize;
    for (i, line) in lines.iter().enumerate() {
        let line_chars = line.chars().count();
        if char_idx <= offset + line_chars {
            return (i, char_idx - offset);
        }
        offset += line_chars + 1;
    }
    let last = lines.len().saturating_sub(1);
    (last, lines.get(last).map(|l| l.chars().count()).unwrap_or(0))
}

fn line_col_to_char_pos(lines: &[String], line_idx: usize, col_chars: usize) -> usize {
    let mut offset = 0usize;
    for (i, line) in lines.iter().enumerate() {
        let line_chars = line.chars().count();
        if i == line_idx {
            return offset + col_chars.min(line_chars);
        }
        offset += line_chars + 1;
    }
    offset
}

/// Toggles `//` line comments across the lines covered by `range`, returning the adjusted cursor range.
fn toggle_line_comments(
    code: &mut String,
    range: egui::text::CCursorRange,
) -> egui::text::CCursorRange {
    let raw_lines: Vec<&str> = code.split('\n').collect();
    let total_chars = code.chars().count();
    let p_idx = range.primary.index.min(total_chars);
    let s_idx = range.secondary.index.min(total_chars);

    let (p_line, p_col) = char_pos_to_line_col(&raw_lines, p_idx);
    let (s_line, s_col) = char_pos_to_line_col(&raw_lines, s_idx);

    let (min_idx, max_idx) = if p_idx <= s_idx {
        (p_idx, s_idx)
    } else {
        (s_idx, p_idx)
    };
    let (start_line, _) = char_pos_to_line_col(&raw_lines, min_idx);
    let (mut end_line, end_col) = char_pos_to_line_col(&raw_lines, max_idx);
    if max_idx > min_idx && end_col == 0 && end_line > start_line {
        end_line -= 1;
    }

    fn line_body(line: &str) -> &str {
        line.strip_suffix('\r').unwrap_or(line)
    }
    let has_non_blank = (start_line..=end_line).any(|i| !line_body(raw_lines[i]).trim().is_empty());
    let should_uncomment = has_non_blank
        && (start_line..=end_line)
            .filter(|&i| !line_body(raw_lines[i]).trim().is_empty())
            .all(|i| line_body(raw_lines[i]).trim_start().starts_with("//"));

    let min_indent_chars = if !should_uncomment && has_non_blank {
        (start_line..=end_line)
            .filter(|&i| !line_body(raw_lines[i]).trim().is_empty())
            .map(|i| {
                line_body(raw_lines[i])
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .count()
            })
            .min()
            .unwrap_or(0)
    } else {
        0
    };

    let mut new_lines: Vec<String> = Vec::with_capacity(raw_lines.len());
    let mut line_edits: Vec<(usize, isize)> = vec![(0, 0); raw_lines.len()];

    for (i, &raw) in raw_lines.iter().enumerate() {
        if i < start_line || i > end_line {
            new_lines.push(raw.to_string());
            continue;
        }
        let body = line_body(raw);
        let cr = if raw.ends_with('\r') { "\r" } else { "" };

        if should_uncomment {
            if body.trim().is_empty() {
                new_lines.push(raw.to_string());
                continue;
            }
            let ws_bytes = body.len() - body.trim_start().len();
            let ws_chars = body[..ws_bytes].chars().count();
            let after_ws = &body[ws_bytes..];
            let remove_bytes = if after_ws.starts_with("// ") {
                3
            } else if after_ws.starts_with("//") {
                2
            } else {
                0
            };
            new_lines.push(format!(
                "{}{}{}",
                &body[..ws_bytes],
                &after_ws[remove_bytes..],
                cr
            ));
            line_edits[i] = (ws_chars, -(remove_bytes as isize));
        } else if has_non_blank && body.trim().is_empty() {
            new_lines.push(raw.to_string());
        } else {
            let insert_col = if has_non_blank {
                min_indent_chars
            } else {
                body.chars().count()
            };
            let insert_byte = char_to_byte_idx(body, insert_col);
            new_lines.push(format!(
                "{}// {}{}",
                &body[..insert_byte],
                &body[insert_byte..],
                cr
            ));
            line_edits[i] = (insert_col, 3);
        }
    }

    let adjust_col = |line_idx: usize, col: usize| -> usize {
        let (edit_col, delta) = line_edits[line_idx];
        let adjusted = if delta > 0 {
            if col >= edit_col {
                col + delta as usize
            } else {
                col
            }
        } else if delta < 0 {
            let removed = (-delta) as usize;
            if col <= edit_col {
                col
            } else {
                col.saturating_sub(removed).max(edit_col)
            }
        } else {
            col
        };
        let max_col = line_body(&new_lines[line_idx]).chars().count();
        adjusted.min(max_col)
    };

    let new_p_col = adjust_col(p_line, p_col);
    let new_s_col = adjust_col(s_line, s_col);

    *code = new_lines.join("\n");

    let new_p_idx = line_col_to_char_pos(&new_lines, p_line, new_p_col);
    let new_s_idx = line_col_to_char_pos(&new_lines, s_line, new_s_col);

    egui::text::CCursorRange {
        primary: egui::text::CCursor {
            index: new_p_idx,
            prefer_next_row: range.primary.prefer_next_row,
        },
        secondary: egui::text::CCursor {
            index: new_s_idx,
            prefer_next_row: range.secondary.prefer_next_row,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::{CCursor, CCursorRange};

    #[test]
    fn toggle_comments_single_line_round_trip() {
        let mut code = "  s(\"bd sd\")\nnote(\"c4\")".to_string();
        let range = CCursorRange::one(CCursor::new(5));
        let range = toggle_line_comments(&mut code, range);
        assert_eq!(code, "  // s(\"bd sd\")\nnote(\"c4\")");
        assert_eq!(range.primary.index, 8);

        let range = toggle_line_comments(&mut code, range);
        assert_eq!(code, "  s(\"bd sd\")\nnote(\"c4\")");
        assert_eq!(range.primary.index, 5);
    }

    #[test]
    fn toggle_comments_multiline_with_blank_line_and_trailing_newline_selection() {
        let mut code = "stack(\n  s(\"bd\"),\n\n    note(\"c4\")\n)\n".to_string();
        // Select from start of line 1 ("  s(\"bd\"),") down to start of line 4 (")")
        let start = "stack(\n".chars().count();
        let end = "stack(\n  s(\"bd\"),\n\n    note(\"c4\")\n".chars().count();
        let range = CCursorRange::two(CCursor::new(start), CCursor::new(end));

        let range = toggle_line_comments(&mut code, range);
        assert_eq!(
            code,
            "stack(\n  // s(\"bd\"),\n\n  //   note(\"c4\")\n)\n"
        );
        // Selection starts at col 0 of line 1 (before the 2-space indent), so it stays at `start`.
        assert_eq!(range.secondary.index, start);

        let range = toggle_line_comments(&mut code, range);
        assert_eq!(code, "stack(\n  s(\"bd\"),\n\n    note(\"c4\")\n)\n");
        assert_eq!(range.secondary.index, start);
        assert_eq!(range.primary.index, end);
    }

    #[test]
    fn toggle_comments_uncomments_without_space_and_empty_line() {
        let mut code = "//s(\"bd\")".to_string();
        let range = CCursorRange::one(CCursor::new(4));
        let range = toggle_line_comments(&mut code, range);
        assert_eq!(code, "s(\"bd\")");
        assert_eq!(range.primary.index, 2);

        let mut empty = String::new();
        let empty_range = toggle_line_comments(&mut empty, CCursorRange::one(CCursor::new(0)));
        assert_eq!(empty, "// ");
        assert_eq!(empty_range.primary.index, 3);
    }

    #[test]
    fn ctrl_shift_z_rewrites_to_redo_in_text_edit() {
        let ctx = egui::Context::default();
        let editor_id = egui::Id::new("test_editor");
        let mut code = "one".to_string();

        let run_frame = |ctx: &egui::Context, code: &mut String, events: Vec<egui::Event>, time: f64| {
            let mut input = egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            input.modifiers = input
                .events
                .iter()
                .find_map(|e| match e {
                    egui::Event::Key { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .unwrap_or_default();
            let _ = ctx.run(input, |ctx| {
                ctx.input_mut(|i| rewrite_ctrl_shift_z_events(&mut i.events));
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = egui::TextEdit::multiline(code).id(editor_id).show(ui).response;
                    resp.request_focus();
                });
            });
        };

        // Frame 1: focus & seed undoer with "one"
        run_frame(&ctx, &mut code, vec![], 0.0);
        // Frame 2: type "!" after stable_time so undoer records both
        run_frame(&ctx, &mut code, vec![egui::Event::Text("!".into())], 2.0);
        assert_eq!(code, "one!");
        // Frame 3: wait > stable_time so "one!" stabilizes
        run_frame(&ctx, &mut code, vec![], 4.0);
        // Frame 4: Ctrl+Z -> undo back to "one"
        let ctrl_z = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        };
        run_frame(&ctx, &mut code, vec![ctrl_z], 4.5);
        assert_eq!(code, "one");
        // Frame 5: Ctrl+Shift+Z -> redo back to "one!"
        let ctrl_shift_z = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        };
        run_frame(&ctx, &mut code, vec![ctrl_shift_z], 5.0);
        assert_eq!(code, "one!");
    }

    #[test]
    fn ctrl_slash_integrates_with_undo_and_redo() {
        let ctx = egui::Context::default();
        let editor_id = egui::Id::new("test_comment_editor");
        let mut code = "s(\"bd\")".to_string();

        let run_frame = |ctx: &egui::Context, code: &mut String, events: Vec<egui::Event>, time: f64| {
            let mut input = egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            input.modifiers = input
                .events
                .iter()
                .find_map(|e| match e {
                    egui::Event::Key { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .unwrap_or_default();
            let _ = ctx.run(input, |ctx| {
                ctx.input_mut(|i| rewrite_ctrl_shift_z_events(&mut i.events));
                egui::CentralPanel::default().show(ctx, |ui| {
                    handle_toggle_comment_shortcut(ui, editor_id, code);
                    let resp = egui::TextEdit::multiline(code).id(editor_id).show(ui).response;
                    resp.request_focus();
                });
            });
        };

        // Focus & seed
        run_frame(&ctx, &mut code, vec![], 0.0);
        // Ctrl+/ comments
        let ctrl_slash = egui::Event::Key {
            key: egui::Key::Slash,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        };
        run_frame(&ctx, &mut code, vec![ctrl_slash], 0.5);
        assert_eq!(code, "// s(\"bd\")");

        // Ctrl+Z undoes
        let ctrl_z = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        };
        run_frame(&ctx, &mut code, vec![ctrl_z], 1.0);
        assert_eq!(code, "s(\"bd\")");

        // Ctrl+Shift+Z redoes
        let ctrl_shift_z = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        };
        run_frame(&ctx, &mut code, vec![ctrl_shift_z], 1.5);
        assert_eq!(code, "// s(\"bd\")");
    }

    #[test]
    fn palette_shortcut_is_ctrl_p_and_not_ctrl_k() {
        let ctx = egui::Context::default();
        let press = |key: egui::Key, modifiers: egui::Modifiers| -> (bool, bool) {
            let mut result = (false, false);
            let input = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                result = read_palette_shortcuts(ctx);
            });
            result
        };

        assert_eq!(press(egui::Key::P, egui::Modifiers::CTRL), (true, false));
        assert_eq!(
            press(egui::Key::P, egui::Modifiers::CTRL | egui::Modifiers::SHIFT),
            (false, true)
        );
        assert_eq!(press(egui::Key::K, egui::Modifiers::CTRL), (false, false));
    }
}
