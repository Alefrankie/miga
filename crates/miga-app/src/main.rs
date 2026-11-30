//! Miga: see what fills your disk and free space safely.
#![windows_subsystem = "windows"]

mod anim;
mod app;
mod format;
mod header;
mod job;
mod progress;
mod state;
mod store;
mod system;
mod theme;
mod tooltip;
mod treemap;
mod welcome;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1140.), px(740.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("Miga · Explorador de espacio".into()), ..Default::default() }),
                window_min_size: Some(size(px(810.), px(600.))),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let mut miga = app::Miga::new(window, cx);
                    // `miga.exe <folder>` starts analysing that folder right away.
                    if let Some(folder) = std::env::args_os().nth(1) {
                        miga.scan_from_welcome(std::path::absolute(&folder).unwrap_or(folder.into()), cx);
                    }
                    miga
                })
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}
