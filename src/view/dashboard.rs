// SPDX-License-Identifier: GPL-3.0-only

//! One card per resource, next to the busiest applications and processes.

use cosmic_gpui::*;
use gpui::{AnyElement, Context, Pixels, SharedString, Size, div, prelude::*, px};
use humansize::{BINARY, DECIMAL, format_size};
use std::rc::Rc;

use super::{Interaction, action, process_table, table_height};
use crate::{
    app::{Monitor, NavPage},
    fl,
    graph::{GraphKind, ProcGraphKind, graph},
    info::{GpuId, GpuState, GraphItem, ProcessCategory},
};

const CARD_WIDTH: f32 = 440.0;
const LISTS_WIDTH: f32 = 640.0;
const GRAPH_HEIGHT: f32 = 160.0;

struct Card {
    graph: GraphKind<'static>,
    title: String,
    subtitle: String,
    lines: Vec<String>,
    /// The column whose busiest process is named on the card.
    category: Option<ProcessCategory>,
    open: Open,
}

#[derive(Clone, Copy)]
enum Open {
    Page(NavPage),
    Gpu(GpuId),
}

pub fn view(this: &Monitor, size: Size<Pixels>, cx: &mut Context<Monitor>) -> AnyElement {
    let Some(item) = &this.snapshot else {
        return div().into_any_element();
    };

    let cards: Vec<_> = cards(this, item)
        .into_iter()
        .enumerate()
        .map(|(i, card)| resource_card(this, i, card, cx))
        .collect();

    // Sidebar and padding take about 240px of the window.
    let side_by_side = f32::from(size.width) - 240.0 > LISTS_WIDTH + CARD_WIDTH;
    let rows = if side_by_side {
        (((f32::from(size.height) - 260.0) / (2.0 * ROW_HEIGHT)) as usize).clamp(5, 50)
    } else {
        5
    };
    let lists = div()
        .flex()
        .flex_col()
        .gap_3()
        .children([true, false].map(|apps| top_list(this, apps, rows, cx)));
    let cards = div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap_3()
        .children(cards);

    let layout = if side_by_side {
        div()
            .flex()
            .items_start()
            .gap_3()
            .child(lists.w(px(LISTS_WIDTH)).flex_shrink_0())
            .child(cards.flex_1().min_w_0())
    } else {
        div().flex().flex_col().gap_3().child(cards).child(lists)
    };
    scroll("dashboard", layout).into_any_element()
}

fn top_list(this: &Monitor, apps: bool, count: usize, cx: &mut Context<Monitor>) -> gpui::Div {
    let (sort, reversed) = this.sort;
    let items = Rc::new(this.top(apps, sort, reversed, count));
    let (title, more, id) = if apps {
        (fl!("applications"), fl!("see-all-applications"), "top-apps")
    } else {
        (fl!("processes"), fl!("see-all-processes"), "top-processes")
    };
    let height = table_height(items.len());
    card(cx)
        .child(title4(title))
        .child(div().h(height).child(process_table(
            this,
            cx,
            id,
            ProcessCategory::for_top_processes(sort),
            items,
            this.sort,
            Interaction::Full,
        )))
        .child(
            div().flex().child(
                action(
                    cx,
                    SharedString::from(format!("{id}-all")),
                    more,
                    move |this, cx| this.see_all(apps, cx),
                )
                .kind(ButtonKind::Text),
            ),
        )
}

fn resource_card(this: &Monitor, index: usize, spec: Card, cx: &mut Context<Monitor>) -> gpui::Div {
    let busiest = spec.category.and_then(|category| {
        let top = this.top(false, category, false, 1).pop()?;
        Some(
            div()
                .flex()
                .gap_2()
                .child(body(top.name.clone()).flex_1().min_w_0().truncate())
                .child(body(top.text(category).to_string())),
        )
    });
    let open = spec.open;
    let details = action(
        cx,
        ("details", index),
        format!("{} ›", fl!("details")),
        move |this, cx| match open {
            Open::Page(page) => this.navigate(page, cx),
            Open::Gpu(id) => this.show_gpu(id, cx),
        },
    )
    .kind(ButtonKind::Text);

    let plot = graph(spec.graph, &this.history, GRAPH_HEIGHT, false, cx);
    let text = div()
        .flex()
        .flex_col()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(title4(spec.title))
        .child(caption(spec.subtitle).truncate())
        .children(spec.lines.into_iter().map(body))
        .children(busiest)
        .child(div().flex().child(details));
    card(cx)
        .flex_row()
        .flex_1()
        .min_w(px(CARD_WIDTH))
        .child(div().flex_1().min_w_0().child(plot))
        .child(text)
}

fn cards(this: &Monitor, item: &GraphItem) -> Vec<Card> {
    let memory = &item.memory;
    let (read, write) = item.total_disk_io();
    let (rx, tx) = item.total_network_io();
    let rate = |bytes: f64| format!("{}/s", format_size(bytes as u64, DECIMAL));

    let mut cpu = vec![format!(
        "{:.1}%  ·  {}",
        item.total_cpu_usage(),
        super::pages::frequency(item.max_cpu_frequency()),
    )];
    cpu.extend(item.max_cpu_temp().map(|temp| format!("{temp:.1}°C")));

    let mut cards = vec![
        Card {
            graph: GraphKind::Cpu(this.cpu_graph),
            title: fl!("cpu"),
            subtitle: item
                .cpus
                .first()
                .map(|x| x.brand.clone())
                .unwrap_or_default(),
            lines: cpu,
            category: Some(ProcessCategory::CPU),
            open: Open::Page(NavPage::Cpu),
        },
        Card {
            graph: GraphKind::Memory,
            title: fl!("memory"),
            subtitle: format_size(memory.total, BINARY),
            lines: vec![
                format!(
                    "{:.1}%",
                    100.0 * (memory.used as f32) / (memory.total as f32)
                ),
                format_size(memory.used, BINARY),
            ],
            category: Some(ProcessCategory::Memory),
            open: Open::Page(NavPage::Memory),
        },
        Card {
            graph: GraphKind::DiskTotal,
            title: fl!("disk"),
            subtitle: String::new(),
            lines: vec![
                format!("{} {}", rate(read), fl!("read")),
                format!("{} {}", rate(write), fl!("write")),
            ],
            category: Some(ProcessCategory::DiskTotal),
            open: Open::Page(NavPage::Disk),
        },
        Card {
            graph: GraphKind::NetworkTotal,
            title: fl!("network"),
            subtitle: String::new(),
            lines: vec![format!("{} rx", rate(rx)), format!("{} tx", rate(tx))],
            category: None,
            open: Open::Page(NavPage::Network),
        },
    ];

    for (index, gpu) in item.gpus.iter().enumerate() {
        let suspended = gpu.state == GpuState::Suspended;
        if let Some(usage) = gpu.usage {
            let kind = this
                .gpu_graphs
                .get(&gpu.id)
                .copied()
                .unwrap_or(ProcGraphKind::Utilization);
            let lines = if suspended {
                vec![fl!("gpu-suspended-title")]
            } else {
                let mut lines = vec![format!("{usage:.1}%")];
                lines.extend(gpu.frequency.map(super::pages::frequency));
                lines.extend(gpu.power.map(|power| format!("{power:.1} W")));
                lines.extend(gpu.temp.map(|temp| format!("{temp:.1}°C")));
                lines
            };
            cards.push(Card {
                graph: GraphKind::Gpu(gpu.id, kind),
                title: fl!("gpu-index", index = index),
                subtitle: gpu.name.clone(),
                lines,
                category: (!suspended).then_some(ProcessCategory::GpuUsage(gpu.id, Some(index))),
                open: Open::Gpu(gpu.id),
            });
        }
        if let (Some(used), Some(total)) = (gpu.vram_used, gpu.vram_total) {
            let lines = if suspended {
                vec![fl!("gpu-suspended-title")]
            } else {
                vec![
                    format!("{:.1}%", 100.0 * (used as f32) / (total as f32)),
                    format!(
                        "{} / {}",
                        format_size(used, BINARY),
                        format_size(total, BINARY)
                    ),
                ]
            };
            cards.push(Card {
                graph: GraphKind::GpuVram(gpu.id),
                title: fl!("gpu-vram-index", index = index),
                subtitle: gpu.name.clone(),
                lines,
                category: (!suspended).then_some(ProcessCategory::GpuVram(gpu.id, Some(index))),
                open: Open::Gpu(gpu.id),
            });
        }
    }
    cards
}
