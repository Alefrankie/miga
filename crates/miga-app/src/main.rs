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

use gpui::{App, Application, Bounds, Pixels, Size, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};

/// The window's inner size when it opens, and the least it can have: what a 1366×768 screen
/// shows with text at 150 %.
const WINDOW: Size<Pixels> = size(px(1140.), px(740.));
const SMALLEST: Size<Pixels> = size(px(810.), px(430.));

/// Whether the usual window fits in `screen`, with its title bar and the taskbar.
fn fits(screen: Size<Pixels>) -> bool {
    screen.width >= WINDOW.width && screen.height >= WINDOW.height + px(80.)
}

fn main() {
    // The app has no console, so panics go to %LOCALAPPDATA%\Miga\errores.log.
    std::panic::set_hook(Box::new(|info| {
        let trace = std::backtrace::Backtrace::force_capture();
        store::log_error(&format!("{info}\n{trace}"));
    }));
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, WINDOW, cx);
        // With large text or a small screen the usual window would not fit: fill the screen.
        let fits = cx.primary_display().is_none_or(|d| fits(d.bounds().size));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(if fits { WindowBounds::Windowed(bounds) } else { WindowBounds::Maximized(bounds) }),
                titlebar: Some(TitlebarOptions { title: Some("Miga · Explorador de espacio".into()), ..Default::default() }),
                window_min_size: Some(SMALLEST),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fills_a_screen_it_does_not_fit_in() {
        let screen = |w: f32, h: f32, text: f32| size(px(w / text), px(h / text));
        assert!(fits(screen(1920., 1080., 1.)) && fits(screen(1920., 1080., 1.25)));
        assert!(!fits(screen(1920., 1080., 2.)), "text at 200 %");
        assert!(!fits(screen(1366., 768., 1.)), "a small laptop");
    }
}
