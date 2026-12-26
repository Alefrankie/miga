//! Miga: see what fills your disk and free space safely.
#![windows_subsystem = "windows"]

mod actions;
mod anim;
mod app;
mod format;
mod header;
mod history;
mod inspector;
mod job;
mod lens;
mod moving;
mod need;
mod photo;
mod preview;
mod progress;
mod recycle;
mod scanning;
mod search;
mod state;
mod store;
mod suggest;
mod system;
mod theme;
mod thumbs;
mod tooltip;
mod treemap;
mod undo;
mod verdict;
mod viewer;
mod welcome;
mod workspace;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

fn main() {
    // The app has no console, so panics go to %LOCALAPPDATA%\Miga\errores.log.
    std::panic::set_hook(Box::new(|info| {
        let trace = std::backtrace::Backtrace::force_capture();
        store::log_error(&format!("{info}\n{trace}"));
    }));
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
                let view = cx.new(|cx| {
                    let mut miga = app::Miga::new(window, cx);
                    // `miga.exe <folder>` starts analysing that folder right away.
                    if let Some(folder) = std::env::args_os().nth(1) {
                        miga.scan_from_welcome(std::path::absolute(&folder).unwrap_or(folder.into()), cx);
                    }
                    miga
                });
                // Tab walks the controls of the welcome and progress screens; Enter or Space press
                // them. The focused control disappears with its screen, so focus goes back to the
                // root, which handles the map's keys.
                let keyed = view.clone();
                cx.observe_keystrokes(move |e, window, cx| keyed.update(cx, |m, cx| m.screen_key(&e.keystroke, window, cx))).detach();
                let mut shown = view.read(cx).screen;
                window
                    .observe(&view, cx, move |view, window, cx| {
                        let m = view.read(cx);
                        if m.screen != shown {
                            shown = m.screen;
                            window.focus(&m.focus);
                        }
                    })
                    .detach();
                // Closing waits while items are being moved to the Recycle Bin.
                let watched = view.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    let busy = watched.read(cx).recycle.is_some() || watched.read(cx).lens.restoring;
                    if busy {
                        watched.update(cx, |m, cx| {
                            m.status = "Espera a que termine el movimiento a la Papelera antes de cerrar.".into();
                            cx.notify();
                        });
                    }
                    !busy
                });
                view
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}

