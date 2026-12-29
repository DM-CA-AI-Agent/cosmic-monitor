// SPDX-License-Identifier: GPL-3.0-only

//! The table pages and the per-resource pages.

use cosmic_gpui::*;
use gpui::{AnyElement, Context, Div, Pixels, Size, div, prelude::*, px};
use humansize::{BINARY, DECIMAL, format_size};
use std::rc::Rc;

use super::{Interaction, action, process_table, table_height};
use crate::{
    app::{Monitor, NavPage},
    fl,
    graph::{GraphKind, ProcGraphKind, graph},
    info::{GpuItem, GpuState, GraphItem, ProcessCategory},
};

const GRAPH_HEIGHT: f32 = 300.0;
const TABLE_MIN_WIDTH: f32 = 1000.0;

pub fn frequency(mhz: u64) -> String {
    if mhz >= 1000 {
        format!("{:.2} GHz", (mhz as f64) / 1000.0)
    } else {
        format!("{} MHz", mhz)
    }
}

/// The Applications and Processes pages.
pub fn table(this: &Monitor, cx: &mut Context<Monitor>) -> AnyElement {
    let categories = if this.page == NavPage::Applications {
        ProcessCategory::for_applications(this.sort.0)
    } else {
        ProcessCategory::for_processes(this.sort.0)
    };
    let table = process_table(
        this,
        cx,
        "process-table",
        categories,
        this.visible.clone(),
        this.sort,
        Interaction::Full,
    );
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap_3()
        .child(
            div()
                .flex()
                .justify_center()
                .child(div().w(px(360.0)).child(this.search().clone())),
        )
        .child(
            div()
                .id("table-scroll")
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(div().h_full().min_w(px(TABLE_MIN_WIDTH)).child(table)),
        )
        .into_any_element()
}

/// The CPU, Memory, GPU, Disk and Network pages.
pub fn resource(
    this: &Monitor,
    page: NavPage,
    size: Size<Pixels>,
    cx: &mut Context<Monitor>,
) -> AnyElement {
    let Some(item) = &this.snapshot else {
        return div().into_any_element();
    };
    let sections = match page {
        NavPage::Cpu => cpu(this, item, cx),
        NavPage::Memory => memory(this, item, cx),
        NavPage::Gpu => gpu(this, item, cx),
        NavPage::Disk => disk(this, item, cx),
        _ => network(this, item, cx),
    };
    // Side by side needs room for two graphs or a graph and a list.
    let wide = f32::from(size.width) > 1500.0;
    let sections = sections.into_iter().map(|(main, side)| {
        let row = div().flex().gap_6().when(!wide, |row| row.flex_col());
        row.child(main.flex_1().min_w_0())
            .children(side.map(|side| side.when(wide, |side| side.w(px(640.0)).flex_shrink_0())))
    });
    scroll(
        "resource",
        div().flex().flex_col().gap_6().children(sections),
    )
    .into_any_element()
}

/// A block of the page, and what goes beside it when there is room.
type Section = (Div, Option<Div>);

fn section(title: impl Into<gpui::SharedString>) -> Div {
    div().flex().flex_col().gap_2().child(title4(title))
}

fn stats(values: Vec<(String, String)>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_6()
        .children(values.into_iter().map(|(name, value)| {
            div()
                .flex()
                .flex_col()
                .child(body(name))
                .child(heading(value))
        }))
}

fn share(used: u64, total: u64) -> String {
    format!(
        "{} ({:.1}%)",
        format_size(used, BINARY),
        100.0 * (used as f64) / (total.max(1) as f64)
    )
}

fn rate(bytes: f64) -> String {
    format!("{}/s", format_size(bytes as u64, DECIMAL))
}

fn plot(this: &Monitor, kind: GraphKind, cx: &mut Context<Monitor>) -> Div {
    graph(kind, &this.history, GRAPH_HEIGHT, true, cx)
}

fn top_processes(
    this: &Monitor,
    category: ProcessCategory,
    cx: &mut Context<Monitor>,
) -> Option<Div> {
    let items = Rc::new(this.top(false, category, false, 7));
    let height = table_height(items.len());
    let id = gpui::SharedString::from(format!("top-{category:?}"));
    let table = process_table(
        this,
        cx,
        id,
        ProcessCategory::for_top_processes(category),
        items,
        (category, false),
        Interaction::None,
    );
    Some(
        section(fl!("processes"))
            .child(div().h(height).child(table))
            .child(
                div().flex().child(
                    action(
                        cx,
                        gpui::SharedString::from(format!("all-{category:?}")),
                        fl!("see-all-processes"),
                        move |this, cx| {
                            this.sort = (category, false);
                            this.see_all(false, cx);
                        },
                    )
                    .kind(ButtonKind::Text),
                ),
            ),
    )
}

/// Buttons choosing what a graph shows.
fn graph_choice(
    cx: &mut Context<Monitor>,
    values: Vec<(ProcGraphKind, String, String)>,
    current: ProcGraphKind,
    choose: impl Fn(&mut Monitor, ProcGraphKind) + Clone + 'static,
) -> Div {
    let buttons: Vec<_> = values
        .into_iter()
        .enumerate()
        .map(|(i, (kind, name, value))| {
            let choose = choose.clone();
            action(
                cx,
                ("graph-kind", i),
                format!("{name}: {value}"),
                move |this, cx| {
                    choose(this, kind);
                    cx.notify();
                },
            )
            .selected(kind == current)
        })
        .collect();
    div().flex().flex_wrap().gap_2().children(buttons)
}

fn cpu(this: &Monitor, item: &GraphItem, cx: &mut Context<Monitor>) -> Vec<Section> {
    let mut values = vec![
        (
            ProcGraphKind::Utilization,
            fl!("utilization"),
            format!("{:.1}%", item.total_cpu_usage()),
        ),
        (
            ProcGraphKind::Frequency,
            fl!("speed"),
            frequency(item.max_cpu_frequency()),
        ),
    ];
    if let Some(temp) = item.max_cpu_temp() {
        values.push((
            ProcGraphKind::Temperature,
            fl!("temperature"),
            format!("{temp:.1}°C"),
        ));
    }
    let choice = graph_choice(cx, values, this.cpu_graph, |this, kind| {
        this.cpu_graph = kind;
    });
    let overall = section(fl!("overall-utilization"))
        .child(choice)
        .child(plot(this, GraphKind::Cpu(this.cpu_graph), cx));

    let cores: Vec<_> = item
        .cpus
        .iter()
        .map(|cpu| {
            div()
                .flex()
                .flex_col()
                .w(px(248.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(heading(cpu.name.clone()))
                        .child(body(frequency(cpu.frequency))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(196.0))
                                .child(progress_bar(cpu.usage / 100.0, cx)),
                        )
                        .child(body(format!("{:.1}%", cpu.usage))),
                )
        })
        .collect();
    let per_core = section(fl!("utilization-per-core"))
        .child(div().flex().flex_wrap().gap_4().children(cores));

    vec![
        (overall, top_processes(this, ProcessCategory::CPU, cx)),
        (per_core, None),
    ]
}

fn memory(this: &Monitor, item: &GraphItem, cx: &mut Context<Monitor>) -> Vec<Section> {
    let memory = &item.memory;
    let usage = section(fl!("memory-usage"))
        .child(stats(vec![
            (fl!("capacity"), format_size(memory.total, BINARY)),
            (fl!("in-use"), share(memory.used, memory.total)),
            (fl!("cache"), share(memory.cache, memory.total)),
            (
                fl!("total-utilization"),
                share(memory.used + memory.cache, memory.total),
            ),
        ]))
        .child(plot(this, GraphKind::Memory, cx));
    let swap = section(fl!("swap-usage"))
        .child(stats(vec![
            (fl!("capacity"), format_size(memory.swap_total, BINARY)),
            (fl!("in-use"), share(memory.swap_used, memory.swap_total)),
        ]))
        .child(plot(this, GraphKind::Swap, cx));
    vec![
        (usage, top_processes(this, ProcessCategory::Memory, cx)),
        (swap, None),
    ]
}

fn gpu(this: &Monitor, item: &GraphItem, cx: &mut Context<Monitor>) -> Vec<Section> {
    let chosen = item
        .gpus
        .iter()
        .enumerate()
        .find(|(_, gpu)| this.gpu_id == Some(gpu.id) || (this.gpu_id.is_none() && gpu.boot_vga))
        .or_else(|| item.gpus.first().map(|gpu| (0, gpu)));
    let Some((index, gpu)) = chosen else {
        return vec![(div().child(body(fl!("no-gpus"))), None)];
    };

    let buttons: Vec<_> = item
        .gpus
        .iter()
        .enumerate()
        .map(|(i, other)| {
            let id = other.id;
            action(cx, ("gpu", i), other.name.clone(), move |this, cx| {
                this.show_gpu(id, cx)
            })
            .selected(id == gpu.id)
        })
        .collect();
    let mut sections = vec![(div().flex().flex_wrap().gap_2().children(buttons), None)];

    if gpu.state == GpuState::Suspended {
        sections.push((
            section(fl!("gpu-suspended-title")).child(body(fl!("gpu-suspended-description"))),
            None,
        ));
        return sections;
    }
    if let Some(usage) = gpu.usage {
        sections.push(gpu_utilization(this, gpu, index, usage, cx));
    }
    if let (Some(used), Some(total)) = (gpu.vram_used, gpu.vram_total) {
        let vram = section(fl!("gpu-vram"))
            .child(stats(vec![
                (fl!("capacity"), format_size(total, BINARY)),
                (fl!("vram"), share(used, total)),
            ]))
            .child(plot(this, GraphKind::GpuVram(gpu.id), cx));
        let category = ProcessCategory::GpuVram(gpu.id, Some(index));
        sections.push((vram, top_processes(this, category, cx)));
    }
    sections
}

fn gpu_utilization(
    this: &Monitor,
    gpu: &GpuItem,
    index: usize,
    usage: f32,
    cx: &mut Context<Monitor>,
) -> Section {
    let id = gpu.id;
    let current = this.gpu_graphs.get(&id).copied().unwrap_or_default();
    let mut values = vec![(
        ProcGraphKind::Utilization,
        fl!("utilization"),
        format!("{usage:.1}%"),
    )];
    values.extend(
        gpu.frequency
            .map(|mhz| (ProcGraphKind::Frequency, fl!("speed"), frequency(mhz))),
    );
    values.extend(
        gpu.power
            .map(|watts| (ProcGraphKind::Power, fl!("power"), format!("{watts:.1} W"))),
    );
    values.extend(gpu.temp.map(|temp| {
        (
            ProcGraphKind::Temperature,
            fl!("temperature"),
            format!("{temp:.1}°C"),
        )
    }));
    let choice = graph_choice(cx, values, current, move |this, kind| {
        this.gpu_graphs.insert(id, kind);
    });
    let main = section(fl!("gpu-utilization")).child(choice).child(plot(
        this,
        GraphKind::Gpu(id, current),
        cx,
    ));
    let category = ProcessCategory::GpuUsage(id, Some(index));
    (main, top_processes(this, category, cx))
}

fn disk(this: &Monitor, item: &GraphItem, cx: &mut Context<Monitor>) -> Vec<Section> {
    let used = item.disks.iter().fold(0, |x, disk| x + disk.used);
    let total = item.disks.iter().fold(0, |x, disk| x + disk.total);
    let (read, write) = item.total_disk_io();
    let all = section(fl!("all-disks"))
        .child(stats(vec![
            (fl!("capacity"), format_size(total, BINARY)),
            (fl!("in-use"), share(used, total)),
            (fl!("reading"), rate(read)),
            (fl!("writing"), rate(write)),
        ]))
        .child(plot(this, GraphKind::DiskTotal, cx));
    let mut sections = vec![(all, top_processes(this, ProcessCategory::DiskTotal, cx))];

    for disk in &item.disks {
        let mut values = vec![
            (fl!("mount-path"), disk.mount_path.clone()),
            (fl!("capacity"), format_size(disk.total, BINARY)),
            (fl!("in-use"), share(disk.used, disk.total)),
            (fl!("reading"), rate(disk.read)),
            (fl!("writing"), rate(disk.write)),
        ];
        values.extend(
            disk.temp
                .map(|temp| (fl!("temperature"), format!("{temp:.1}°C"))),
        );
        let graphs = div()
            .flex()
            .gap_6()
            .child(section(fl!("reading")).flex_1().child(plot(
                this,
                GraphKind::DiskRead(&disk.name),
                cx,
            )))
            .child(section(fl!("writing")).flex_1().child(plot(
                this,
                GraphKind::DiskWrite(&disk.name),
                cx,
            )));
        let main = section(disk.name.clone())
            .child(stats(values))
            .child(graphs);
        sections.push((main, None));
    }
    sections
}

fn network(this: &Monitor, item: &GraphItem, cx: &mut Context<Monitor>) -> Vec<Section> {
    let (rx, tx) = item.total_network_io();
    let all = section(fl!("all-networks"))
        .child(stats(vec![
            (fl!("receiving"), rate(rx)),
            (fl!("sending"), rate(tx)),
        ]))
        .child(plot(this, GraphKind::NetworkTotal, cx));
    let mut sections = vec![(all, None)];

    for net in &item.networks {
        let graphs = div()
            .flex()
            .gap_6()
            .child(section(fl!("receiving")).flex_1().child(plot(
                this,
                GraphKind::NetworkRx(&net.name),
                cx,
            )))
            .child(section(fl!("sending")).flex_1().child(plot(
                this,
                GraphKind::NetworkTx(&net.name),
                cx,
            )));
        let main = section(net.name.clone())
            .child(stats(vec![
                (fl!("receiving"), rate(net.rx)),
                (fl!("sending"), rate(net.tx)),
            ]))
            .child(graphs);
        sections.push((main, None));
    }
    sections
}
