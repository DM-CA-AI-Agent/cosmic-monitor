// Copyright 2023 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

use clap_lex::RawArgs;
use cosmic_config::CosmicConfigEntry;
use cosmic_gpui::CosmicTheme;
use gpui::{
    App, AsyncApp, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use std::{env, error::Error};

use config::{CONFIG_VERSION, Config};
mod config;

mod app;
mod graph;
mod info;
mod localize;
mod view;

const APP_ID: &str = "com.system76.CosmicMonitor";

fn main() -> Result<(), Box<dyn Error>> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let raw_args = RawArgs::from_args();
    let mut cursor = raw_args.cursor();
    while let Some(arg) = raw_args.next_os(&mut cursor) {
        match arg.to_str() {
            Some("--help") | Some("-h") => {
                print_help();
                return Ok(());
            }
            Some("--version") | Some("-V") => {
                println!("cosmic-monitor {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
    }

    localize::localize();

    let (config_handler, config) = match cosmic_config::Config::new(APP_ID, CONFIG_VERSION) {
        Ok(config_handler) => {
            let config = match Config::get_entry(&config_handler) {
                Ok(ok) => ok,
                Err((errs, config)) => {
                    log::info!("errors loading config: {:?}", errs);
                    config
                }
            };
            (Some(config_handler), config)
        }
        Err(err) => {
            log::error!("failed to create config handler: {}", err);
            (None, Config::default())
        }
    };

    gpui_platform::application().run(move |cx: &mut App| {
        CosmicTheme::set_mode(config.app_theme.mode(), cx);
        CosmicTheme::follow_changes(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1024.0), px(768.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(360.0), px(180.0))),
            app_id: Some(APP_ID.into()),
            titlebar: Some(TitlebarOptions {
                title: Some(fl!("app-name").into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            cx.new(|cx| app::Monitor::new(config_handler, config, window, cx))
        });
        // Without a window there is nothing to close, so quit instead of lingering.
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Err(error) = opened.await {
                log::error!("failed to open the window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });

    Ok(())
}

fn print_help() {
    println!(
        r#"COSMIC System Monitor
Designed for the COSMIC™ desktop environment, cosmic-monitor is a GPUI-based system monitor.

Project home page: https://github.com/pop-os/cosmic-monitor
Options:
  --help                          Show this message
  --version                       Show the version of cosmic-monitor"#
    );
}
