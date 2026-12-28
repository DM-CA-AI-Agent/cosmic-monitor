// SPDX-License-Identifier: GPL-3.0-only

//! Application state and everything that changes it.

use cosmic_config::CosmicConfigEntry;
use cosmic_gpui::{CosmicTheme, TextInput, TextInputEvent};
use gpui::{AsyncApp, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Window, prelude::*};
use itertools::Itertools;
use regex::{Regex, RegexBuilder};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use sysinfo::Pid;
use tokio::sync::mpsc;

use crate::{
    config::{AppTheme, Config},
    fl,
    graph::{HISTORY_SECONDS, ProcGraphKind},
    info::{self, GpuId, GraphItem, ProcessCategory, ProcessItem, Update},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NavPage {
    Dashboard,
    Applications,
    Processes,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
}

impl NavPage {
    pub fn all() -> &'static [Self] {
        &[
            Self::Dashboard,
            Self::Applications,
            Self::Processes,
            Self::Cpu,
            Self::Memory,
            Self::Gpu,
            Self::Disk,
            Self::Network,
        ]
    }

    pub fn title(&self) -> String {
        match self {
            Self::Dashboard => fl!("dashboard"),
            Self::Applications => fl!("applications"),
            Self::Processes => fl!("processes"),
            Self::Cpu => fl!("cpu"),
            Self::Memory => fl!("memory"),
            Self::Gpu => fl!("gpu"),
            Self::Disk => fl!("disk"),
            Self::Network => fl!("network"),
        }
    }
}

/// The panel open beside the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextPage {
    About,
    Settings,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SelectedItem {
    App(String),
    Process(Pid),
}

/// A quit request waiting for confirmation.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub name: String,
    /// The processes of an application, or the single process to quit.
    pub processes: Rc<Vec<ProcessItem>>,
    pub app: bool,
    pub force: bool,
}

pub struct Monitor {
    pub config: Config,
    config_handler: Option<cosmic_config::Config>,
    pub page: NavPage,
    pub context_page: Option<ContextPage>,
    pub apps: Vec<ProcessItem>,
    pub processes: Vec<ProcessItem>,
    /// The rows of the Applications or Processes page: searched and sorted.
    pub visible: Rc<Vec<ProcessItem>>,
    /// The sort column, and whether its natural order is reversed.
    pub sort: (ProcessCategory, bool),
    pub app_search: Entity<TextInput>,
    pub process_search: Entity<TextInput>,
    pub selected: Option<SelectedItem>,
    pub dialog: Option<Dialog>,
    pub cpu_graph: ProcGraphKind,
    pub gpu_graphs: HashMap<GpuId, ProcGraphKind>,
    pub gpu_id: Option<GpuId>,
    pub history: VecDeque<GraphItem>,
    pub snapshot: Option<GraphItem>,
    icons: RefCell<HashMap<String, Option<PathBuf>>>,
    pub focus: FocusHandle,
    /// Set on a page change, so the next frame moves the keyboard focus.
    refocus: bool,
}

impl Monitor {
    pub fn new(
        config_handler: Option<cosmic_config::Config>,
        config: Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = |cx: &mut Context<Self>| {
            let input =
                cx.new(|cx| TextInput::new(fl!("search-processes"), cx).keep_text_on_escape());
            cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| {
                this.update_visible(cx);
                cx.notify();
            })
            .detach();
            input
        };
        let app_search = search(cx);
        let process_search = search(cx);

        let mut updates = info::worker();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            while let Some(update) = updates.recv().await {
                if this.update(cx, |this, cx| this.apply(update, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        if let Some(handler) = &config_handler {
            Self::watch_config(handler, cx);
        }

        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        Self {
            config,
            config_handler,
            page: NavPage::Dashboard,
            context_page: None,
            apps: Vec::new(),
            processes: Vec::new(),
            visible: Rc::default(),
            sort: (ProcessCategory::default(), false),
            app_search,
            process_search,
            selected: None,
            dialog: None,
            cpu_graph: ProcGraphKind::default(),
            gpu_graphs: HashMap::new(),
            gpu_id: None,
            history: VecDeque::new(),
            snapshot: None,
            icons: RefCell::default(),
            focus,
            refocus: false,
        }
    }

    /// Picks up settings changed by another instance or by hand.
    fn watch_config(handler: &cosmic_config::Config, cx: &mut Context<Self>) {
        let (sender, mut configs) = mpsc::unbounded_channel();
        let watcher = handler.watch(move |handler, _| {
            let config = Config::get_entry(handler).unwrap_or_else(|(errors, config)| {
                log::debug!("errors loading config: {errors:?}");
                config
            });
            sender.send(config).ok();
        });
        match watcher {
            Ok(watcher) => cx
                .spawn(async move |this, cx: &mut AsyncApp| {
                    let _watcher = watcher;
                    while let Some(config) = configs.recv().await {
                        let applied = this.update(cx, |this, cx| {
                            if config != this.config {
                                CosmicTheme::set_mode(config.app_theme.mode(), cx);
                                this.config = config;
                                cx.notify();
                            }
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                })
                .detach(),
            Err(error) => log::warn!("not following config changes: {error}"),
        }
    }

    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Graph(item) => {
                self.history.push_back(item);
                let now = Instant::now();
                let keep = Duration::from_secs_f32(HISTORY_SECONDS);
                self.history
                    .retain(|x| now.saturating_duration_since(x.time) < keep);
            }
            Update::Snapshot(snapshot, apps, processes) => {
                self.snapshot = Some(snapshot);
                self.apps = apps;
                self.processes = processes;
                self.update_visible(cx);
            }
        }
        cx.notify();
    }

    pub fn search(&self) -> &Entity<TextInput> {
        if self.page == NavPage::Applications {
            &self.app_search
        } else {
            &self.process_search
        }
    }

    fn update_visible(&mut self, cx: &mut Context<Self>) {
        let (sort, reversed) = self.sort;
        let order = |a: &ProcessItem, b: &ProcessItem| {
            if reversed {
                b.compare(a, sort)
            } else {
                a.compare(b, sort)
            }
        };
        // Both lists stay sorted: the dashboard takes the top of each.
        self.apps.sort_by(order);
        self.processes.sort_by(order);

        let regex = search_regex(self.search().read(cx).text());
        let list = if self.page == NavPage::Applications {
            &self.apps
        } else {
            &self.processes
        };
        self.visible = Rc::new(
            list.iter()
                .filter(|item| regex.as_ref().is_none_or(|regex| item.matches(regex)))
                .cloned()
                .collect(),
        );
    }

    /// The first `count` items by `category`, skipping those without a value for it.
    pub fn top(
        &self,
        apps: bool,
        category: ProcessCategory,
        reversed: bool,
        count: usize,
    ) -> Vec<ProcessItem> {
        let list = if apps { &self.apps } else { &self.processes };
        list.iter()
            .filter(|x| !x.text(category).is_empty())
            .k_smallest_by(count, |a, b| {
                if reversed {
                    b.compare(a, category)
                } else {
                    a.compare(b, category)
                }
            })
            .cloned()
            .collect()
    }

    pub fn icon_path(&self, item: &ProcessItem) -> Option<PathBuf> {
        let name = item.icon_name();
        self.icons
            .borrow_mut()
            .entry(name.to_string())
            .or_insert_with(|| {
                if Path::new(name).is_absolute() {
                    Some(PathBuf::from(name))
                } else {
                    freedesktop_icons::lookup(name)
                        .with_theme("Cosmic")
                        .with_size(24)
                        .with_cache()
                        .find()
                }
            })
            .clone()
    }

    pub fn navigate(&mut self, page: NavPage, cx: &mut Context<Self>) {
        self.page = page;
        self.selected = None;
        self.refocus = true;
        self.update_visible(cx);
        cx.notify();
    }

    pub fn sort_by(&mut self, category: ProcessCategory, cx: &mut Context<Self>) {
        self.sort = if self.sort.0 == category {
            (category, !self.sort.1)
        } else {
            (category, false)
        };
        self.update_visible(cx);
        cx.notify();
    }

    pub fn see_all(&mut self, apps: bool, cx: &mut Context<Self>) {
        let page = if apps {
            NavPage::Applications
        } else {
            NavPage::Processes
        };
        self.navigate(page, cx);
    }

    pub fn show_gpu(&mut self, id: GpuId, cx: &mut Context<Self>) {
        self.gpu_id = Some(id);
        self.navigate(NavPage::Gpu, cx);
    }

    pub fn select(&mut self, selected: Option<SelectedItem>, cx: &mut Context<Self>) {
        self.selected = selected;
        cx.notify();
    }

    pub fn toggle_context(&mut self, page: ContextPage, cx: &mut Context<Self>) {
        self.context_page = (self.context_page != Some(page)).then_some(page);
        cx.notify();
    }

    pub fn set_app_theme(&mut self, app_theme: AppTheme, cx: &mut Context<Self>) {
        match &self.config_handler {
            Some(handler) => {
                if let Err(err) = self.config.set_app_theme(handler, app_theme) {
                    log::warn!("failed to save the theme setting: {err}");
                }
            }
            None => log::warn!("failed to save the theme setting: no config handler"),
        }
        self.config.app_theme = app_theme;
        CosmicTheme::set_mode(app_theme.mode(), cx);
        cx.notify();
    }

    /// The selected item and a request to quit it, if it is still running.
    pub fn quit_request(&self, force: bool) -> Option<(ProcessItem, Dialog)> {
        match self.selected.as_ref()? {
            SelectedItem::App(app_id) => {
                let in_app = |x: &&ProcessItem| x.app.as_ref().is_some_and(|app| &app.id == app_id);
                let item = self.apps.iter().find(in_app)?.clone();
                let dialog = Dialog {
                    name: item.name.clone(),
                    processes: Rc::new(self.processes.iter().filter(in_app).cloned().collect()),
                    app: true,
                    force,
                };
                Some((item, dialog))
            }
            SelectedItem::Process(pid) => {
                let item = self.processes.iter().find(|x| x.pid == Some(*pid))?.clone();
                let dialog = Dialog {
                    name: item.name.clone(),
                    processes: Rc::new(vec![item.clone()]),
                    app: false,
                    force,
                };
                Some((item, dialog))
            }
        }
    }

    pub fn confirm_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            signal(&dialog);
        }
        cx.notify();
    }

    /// Table pages start with the search box focused, ready to type into.
    pub fn apply_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.refocus) {
            return;
        }
        if matches!(self.page, NavPage::Applications | NavPage::Processes) {
            window.focus(&self.search().focus_handle(cx), cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    /// Escape closes one thing at a time, and then returns to the dashboard.
    pub fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" {
            return;
        }
        cx.stop_propagation();
        if self.dialog.take().is_none()
            && self.context_page.take().is_none()
            && self.selected.take().is_none()
        {
            let search = self.search().clone();
            let searching = matches!(self.page, NavPage::Applications | NavPage::Processes)
                && !search.read(cx).text().is_empty();
            if searching {
                search.update(cx, |search, cx| search.clear(cx));
            } else if self.page != NavPage::Dashboard {
                self.navigate(NavPage::Dashboard, cx);
            }
        }
        cx.notify();
    }
}

fn search_regex(search: &str) -> Option<Regex> {
    if search.is_empty() {
        return None;
    }
    RegexBuilder::new(&regex::escape(search))
        .case_insensitive(true)
        .build()
        .ok()
}

/// The process ids a signal may be sent to. Zero and negative ids address whole
/// process groups, so they are never passed to `kill`.
fn signal_target(pid: Pid) -> Option<libc::pid_t> {
    libc::pid_t::try_from(pid.as_u32()).ok().filter(|&p| p > 0)
}

fn signal(dialog: &Dialog) {
    #[cfg(unix)]
    for pid in dialog.processes.iter().filter_map(|x| x.pid) {
        let Some(pid) = signal_target(pid) else {
            continue;
        };
        let sig = if dialog.force {
            libc::SIGKILL
        } else {
            libc::SIGTERM
        };
        // SAFETY: `kill` takes no pointers, and `pid` names a single process.
        if unsafe { libc::kill(pid, sig) } != 0 {
            log::warn!("failed to quit {pid}: {}", std::io::Error::last_os_error());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_never_addresses_a_process_group() {
        assert_eq!(signal_target(Pid::from_u32(42)), Some(42));
        assert_eq!(signal_target(Pid::from_u32(0)), None);
        assert_eq!(signal_target(Pid::from_u32(u32::MAX)), None);
    }

    #[test]
    fn search_text_is_literal_and_ignores_case() {
        let regex = search_regex("a.b").unwrap();
        assert!(regex.is_match("A.B"));
        assert!(!regex.is_match("aXb"));
        assert!(search_regex("").is_none());
    }
}
