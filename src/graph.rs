use cosmic_gpui::{area_graph, caption};
use gpui::{App, Div, div, prelude::*, px};
use std::collections::VecDeque;

use super::info::{GpuId, GraphItem};

/// How far back a graph reaches, in seconds.
pub const HISTORY_SECONDS: f32 = 60.0;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProcGraphKind {
    #[default]
    Utilization,
    Frequency,
    Power,
    Temperature,
}

#[derive(Clone, Copy, Debug)]
pub enum GraphKind<'a> {
    Cpu(ProcGraphKind),
    Memory,
    Swap,
    Gpu(GpuId, ProcGraphKind),
    GpuVram(GpuId),
    DiskRead(&'a str),
    DiskWrite(&'a str),
    DiskTotal,
    NetworkRx(&'a str),
    NetworkTx(&'a str),
    NetworkTotal,
}

impl<'a> GraphKind<'a> {
    fn label(&self, value: f32) -> String {
        match self {
            GraphKind::Cpu(ProcGraphKind::Utilization)
            | GraphKind::Memory
            | GraphKind::Swap
            | GraphKind::Gpu(_, ProcGraphKind::Utilization)
            | GraphKind::GpuVram(_) => {
                format!("{:.0}%", value)
            }
            GraphKind::Cpu(ProcGraphKind::Frequency)
            | GraphKind::Gpu(_, ProcGraphKind::Frequency) => {
                if value >= 1000.0 {
                    format!("{:.0} GHz", value / 1000.0)
                } else {
                    format!("{:.0} MHz", value)
                }
            }
            GraphKind::Cpu(ProcGraphKind::Power) | GraphKind::Gpu(_, ProcGraphKind::Power) => {
                format!("{:.0} W", value)
            }
            GraphKind::Cpu(ProcGraphKind::Temperature)
            | GraphKind::Gpu(_, ProcGraphKind::Temperature) => {
                format!("{:.0}°C", value)
            }
            GraphKind::DiskRead(_)
            | GraphKind::DiskWrite(_)
            | GraphKind::DiskTotal
            | GraphKind::NetworkRx(_)
            | GraphKind::NetworkTx(_)
            | GraphKind::NetworkTotal => {
                let format_options =
                    humansize::FormatSizeOptions::from(humansize::DECIMAL).decimal_places(0);
                format!("{}/s", humansize::format_size(value as u64, format_options))
            }
        }
    }
}

/// The value at the top of the graph.
fn scale(kind: GraphKind, values: impl Iterator<Item = f32>) -> f32 {
    match kind {
        GraphKind::Cpu(ProcGraphKind::Utilization)
        | GraphKind::Memory
        | GraphKind::Swap
        | GraphKind::Gpu(_, ProcGraphKind::Utilization)
        | GraphKind::GpuVram(_) => 100.0,
        // The next power of ten, and never less than 100.
        _ => 10.0f32.powf(values.fold(0.0, f32::max).log10().ceil().max(2.0)),
    }
}

/// Where a sample sits in the unit square, with y growing downwards.
/// `age` is in seconds. NaN and infinity would be nonsense on a chart, so they are zero.
fn position(age: f32, value: f32, scale: f32) -> (f32, f32) {
    let level = value / scale;
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (1.0 - (age / HISTORY_SECONDS).clamp(0.0, 1.0), 1.0 - level)
}

/// The last minute of `kind`. With a legend, both axes are labelled.
pub fn graph(
    kind: GraphKind,
    history: &VecDeque<GraphItem>,
    height: f32,
    legend: bool,
    cx: &App,
) -> Div {
    let scale = scale(kind, history.iter().map(|item| item.value(kind)));
    let end = history.back().map(|item| item.time);
    let points = history
        .iter()
        .map(|item| {
            let age = end.map_or(0.0, |end| {
                end.saturating_duration_since(item.time).as_secs_f32()
            });
            position(age, item.value(kind), scale)
        })
        .collect();

    let plot = div()
        .flex_1()
        .min_w_0()
        .child(area_graph(points, px(height), cx));
    if !legend {
        return div().flex().w_full().child(plot);
    }

    let y_labels = div()
        .flex()
        .flex_col()
        .justify_between()
        .w(px(72.0))
        .h(px(height))
        .pl_1()
        .children([1.0, 0.8, 0.6, 0.4, 0.2, 0.0].map(|level| caption(kind.label(scale * level))));
    let x_labels = div()
        .flex()
        .justify_between()
        .mr(px(72.0))
        .children(["60 secs", "50", "40", "30", "20", "10", "0"].map(caption));

    div()
        .flex()
        .flex_col()
        .w_full()
        .child(div().flex().child(plot).child(y_labels))
        .child(x_labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_are_out_of_100_and_rates_round_up_to_a_power_of_ten() {
        assert_eq!(scale(GraphKind::Memory, [40.0].into_iter()), 100.0);
        assert_eq!(
            scale(GraphKind::DiskTotal, [5.0, 4200.0].into_iter()),
            10_000.0
        );
        assert_eq!(scale(GraphKind::NetworkTotal, [].into_iter()), 100.0);
    }

    #[test]
    fn the_newest_sample_is_on_the_right_and_bad_values_are_zero() {
        assert_eq!(position(0.0, 50.0, 100.0), (1.0, 0.5));
        assert_eq!(position(60.0, f32::NAN, 100.0), (0.0, 1.0));
    }
}
