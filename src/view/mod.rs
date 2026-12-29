// SPDX-License-Identifier: GPL-3.0-only

//! The window: sidebar, current page, quit footer, side panel and dialog.

use cosmic_gpui::*;
use gpui::{Context, Div, ElementId, Render, SharedString, Window, div, prelude::*, px, rgba};
use std::rc::Rc;

use crate::{
    app::{ContextPage, Monitor, NavPage},
    config::AppTheme,
    fl,
    info::{ProcessCategory, ProcessItem},
};

mod dashboard;
mod pages;

/// A button that calls a [`Monitor`] method.
fn action(
    cx: &mut Context<Monitor>,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Monitor, &mut Context<Monitor>) + 'static,
) -> Button {
    Button::new(id, label).on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
}

/// What a click on a table's rows and headers does.
#[derive(Clone, Copy, PartialEq)]
enum Interaction {
    /// Rows can be selected and headers sort.
    Full,
    /// A list for reading only.
    None,
}

/// A table of processes or applications. `height` of `None` fills the space it is given.
fn process_table(
    this: &Monitor,
    cx: &mut Context<Monitor>,
    id: impl Into<ElementId>,
    categories: Vec<ProcessCategory>,
    items: Rc<Vec<ProcessItem>>,
    // The column the items are ordered by, and whether that order is reversed.
    (sort_category, reversed): (ProcessCategory, bool),
    interaction: Interaction,
) -> Table {
    let columns = categories.iter().map(ProcessCategory::column).collect();
    let sort = Sort {
        column: categories
            .iter()
            .position(|&c| c == sort_category)
            .unwrap_or(usize::MAX),
        descending: sort_category.largest_first() != reversed,
    };
    let icons: Vec<_> = items.iter().map(|item| this.icon_path(item)).collect();
    let selected = items
        .iter()
        .position(|item| this.selected.is_some() && item.as_selected() == this.selected);

    let cells = items.clone();
    let shown = categories.clone();
    let table = Table::new(id, columns, items.len(), sort, move |row, column| {
        cells[row].text(shown[column]).to_string().into()
    })
    .icon(move |row| icons[row].clone());
    if interaction == Interaction::None {
        return table;
    }

    let monitor = cx.entity().downgrade();
    let on_sort = monitor.clone();
    table
        .selected(selected)
        .on_select(move |row, _, cx| {
            let selected = items[row].as_selected();
            monitor
                .update(cx, |this, cx| this.select(selected, cx))
                .ok();
        })
        .on_sort(move |sort, _, cx| {
            let category = categories[sort.column];
            on_sort
                .update(cx, |this, cx| this.sort_by(category, cx))
                .ok();
        })
}

/// The height that shows `rows` rows of a table without scrolling.
fn table_height(rows: usize) -> gpui::Pixels {
    px((rows as f32 + 1.0) * ROW_HEIGHT + 1.0)
}

fn sidebar(this: &Monitor, cx: &mut Context<Monitor>) -> Vec<gpui::AnyElement> {
    let mut entries: Vec<gpui::AnyElement> = NavPage::all()
        .iter()
        .enumerate()
        .map(|(i, &page)| {
            NavItem::new(("page", i), page.title())
                .active(this.page == page)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
                .into_any_element()
        })
        .collect();
    entries.push(div().flex_1().into_any_element());
    for (id, label, page) in [
        ("settings", fl!("menu-settings"), ContextPage::Settings),
        ("about", fl!("menu-about"), ContextPage::About),
    ] {
        entries.push(
            NavItem::new(id, label)
                .active(this.context_page == Some(page))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_context(page, cx)))
                .into_any_element(),
        );
    }
    entries
}

/// The bar offering to quit the selected item.
fn footer(this: &Monitor, cx: &mut Context<Monitor>) -> Option<Div> {
    let (item, quit) = this.quit_request(false)?;
    let (_, force_quit) = this.quit_request(true)?;
    let icon = this.icon_path(&item);
    Some(
        card(cx)
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .children(icon.map(|path| gpui::img(path).size(px(24.0))))
            .child(body(item.name.clone()).flex_1().min_w_0().truncate())
            .child(body(item.text(ProcessCategory::PID).to_string()))
            .child(
                action(cx, "force-quit", fl!("force-quit"), move |this, cx| {
                    this.dialog = Some(force_quit.clone());
                    cx.notify();
                })
                .kind(ButtonKind::Destructive),
            )
            .child(action(cx, "quit", fl!("quit"), move |this, cx| {
                this.dialog = Some(quit.clone());
                cx.notify();
            })),
    )
}

fn context_panel(this: &Monitor, cx: &mut Context<Monitor>) -> Option<Div> {
    let content = match this.context_page? {
        ContextPage::Settings => {
            let themes = [
                ("system", fl!("match-desktop"), AppTheme::System),
                ("dark", fl!("dark"), AppTheme::Dark),
                ("light", fl!("light"), AppTheme::Light),
            ];
            let buttons: Vec<_> = themes
                .into_iter()
                .map(|(id, label, theme)| {
                    action(cx, id, label, move |this, cx| this.set_app_theme(theme, cx))
                        .selected(this.config.app_theme == theme)
                })
                .collect();
            card(cx)
                .child(title4(fl!("settings")))
                .child(heading(fl!("appearance")))
                .child(body(fl!("theme")))
                .children(buttons)
        }
        ContextPage::About => {
            let link = |cx: &mut Context<Monitor>, id, label: String, url: &'static str| {
                action(cx, id, label, move |_, _| {
                    if let Err(err) = open::that_detached(url) {
                        log::warn!("failed to open {url:?}: {err}");
                    }
                })
                .kind(ButtonKind::Text)
            };
            card(cx)
                .child(title4(fl!("app-name")))
                .child(caption(env!("CARGO_PKG_VERSION")))
                .child(body(fl!("comment")))
                .child(body("System76"))
                .child(link(
                    cx,
                    "repository",
                    fl!("repository"),
                    "https://github.com/pop-os/cosmic-monitor",
                ))
                .child(link(
                    cx,
                    "support",
                    fl!("support"),
                    "https://github.com/pop-os/cosmic-monitor/issues",
                ))
                .child(link(
                    cx,
                    "license",
                    "GPL-3.0-only".to_string(),
                    "https://spdx.org/licenses/GPL-3.0-only",
                ))
        }
    };
    Some(content.w(px(260.0)).flex_shrink_0())
}

fn dialog(this: &Monitor, cx: &mut Context<Monitor>) -> Option<Div> {
    let dialog = this.dialog.as_ref()?;
    let name = dialog.name.as_str();
    let (title, text) = match (dialog.app, dialog.force) {
        (true, true) => (
            fl!("force-quit-app-title", name = name),
            fl!("force-quit-app-body"),
        ),
        (true, false) => (fl!("quit-app-title", name = name), fl!("quit-app-body")),
        (false, true) => (fl!("force-quit-title"), fl!("force-quit-body", name = name)),
        (false, false) => (fl!("quit-title"), fl!("quit-body", name = name)),
    };
    let confirm = if dialog.force {
        fl!("force-quit")
    } else {
        fl!("quit")
    };

    let processes = dialog.app.then(|| {
        let categories = vec![
            ProcessCategory::App,
            ProcessCategory::Name,
            ProcessCategory::PID,
        ];
        let height = table_height(dialog.processes.len().min(8));
        let items = dialog.processes.clone();
        div().h(height).child(process_table(
            this,
            cx,
            "dialog-processes",
            categories,
            items,
            (ProcessCategory::Name, false),
            Interaction::None,
        ))
    });

    let panel = card(cx)
        .w(px(520.0))
        .child(title4(title))
        .child(body(text))
        .children(processes)
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(action(cx, "cancel", fl!("cancel"), |this, cx| {
                    this.dialog = None;
                    cx.notify();
                }))
                .child(
                    action(cx, "confirm", confirm, Monitor::confirm_dialog)
                        .kind(ButtonKind::Destructive),
                ),
        );

    Some(
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(panel),
    )
}

impl Render for Monitor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_focus(window, cx);
        let size = window.viewport_size();
        let page = match self.page {
            NavPage::Dashboard => dashboard::view(self, size, cx),
            NavPage::Applications | NavPage::Processes => pages::table(self, cx),
            page => pages::resource(self, page, size, cx),
        };

        let mut header = div().flex().flex_col().flex_shrink_0();
        if self.page != NavPage::Dashboard {
            header = header.child(
                div().flex().child(
                    action(
                        cx,
                        "back",
                        format!("‹ {}", fl!("dashboard")),
                        |this, cx| this.navigate(NavPage::Dashboard, cx),
                    )
                    .kind(ButtonKind::Text),
                ),
            );
            header = header.child(title3(self.page.title()));
        }

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .child(header)
            .child(page)
            .children(footer(self, cx));
        let content = div()
            .flex()
            .size_full()
            .gap_3()
            .child(main)
            .children(context_panel(self, cx));

        let sidebar = sidebar(self, cx);
        let dialog = dialog(self, cx);
        div()
            .track_focus(&self.focus)
            // Capture, so that Escape follows one order even while the search box
            // has the focus.
            .capture_key_down(cx.listener(Self::key_down))
            .size_full()
            .relative()
            .child(app_shell(sidebar, content, cx))
            .children(dialog)
    }
}
