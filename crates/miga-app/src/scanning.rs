//! Scanning: choosing a folder, the background walk, duplicates and silent rescans.

use crate::{
    app::{Miga, Screen},
    format,
    job::{self, Shared},
    state::Decisions,
    store, system,
};
use gpui::{Context, PathPromptOptions};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

impl Miga {
    /// Rescans `root` without leaving the map, then returns to `folder` (or its nearest
    /// surviving ancestor) with `summary` in front of the status.
    pub fn rescan(&mut self, root: PathBuf, folder: Option<String>, summary: String, after_move: bool, cx: &mut Context<Self>) {
        self.after_move = after_move;
        if let Some(map) = &self.map {
            self.carried.collect(map, &self.decisions);
        }
        self.rescanning = Some((folder, summary));
        self.start_scan(root, cx);
    }

    /// Analyses the folder on screen again, without leaving it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(map) = self.map.as_ref().filter(|_| self.editable()) else { return };
        let (root, folder) = (map.root.clone(), self.current.map(|c| map.path(c)));
        self.rescan(root.clone().into(), folder, String::new(), false, cx);
        self.status = format!("Volviendo a analizar {root}…").into();
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.scan_from_welcome(path, cx));
            }
        })
        .detach();
    }

    /// `scanFolderFromWelcome`: reopen the map when the folder is already analysed.
    pub fn scan_from_welcome(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let (Some(map), Some(root)) = (&self.map, &self.scan_root)
            && self.screen != Screen::Scanning
            && path.as_os_str().eq_ignore_ascii_case(root.as_os_str())
        {
            let folder = self.current.or(map.root_id);
            self.show_map(folder, cx);
            return;
        }
        if !path.is_dir() {
            self.status = format!("No se encuentra la carpeta: {}", path.display()).into();
            cx.notify();
            return;
        }
        // A move still running works on this map, and its result has to be noted on it.
        if self.recycle.is_some() || self.lens.restoring {
            self.status = "Espera a que termine el movimiento antes de analizar otra carpeta.".into();
            cx.notify();
            return;
        }
        // The user asked for another folder: a silent rescan still running no longer matters.
        self.rescanning = None;
        self.start_scan(path, cx);
    }

    pub fn start_scan(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if let Some(old) = self.job.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let shared = Shared::new();
        self.job = Some(shared.clone());
        self.scan_root = Some(root.clone());
        self.menu = None;
        self.dialog = None;
        if self.rescanning.is_none() {
            self.carried = Default::default();
            self.lens.reset();
            self.lens.before = None;
            self.map = None;
            self.decisions = Decisions::default();
            self.layout = None;
            self.selected = None;
            self.current = None;
            self.screen = Screen::Scanning;
            self.status = format!("Analizando {}…", root.display()).into();
        }
        self.progress(miga_platform::Progress::Indeterminate);
        let work = cx.background_executor().spawn({
            let (shared, root) = (shared.clone(), root.clone());
            async move { job::scan(&root, &shared, &system::installed(), &system::managed_roots()) }
        });
        let watched = shared.clone();
        cx.spawn(async move |this, cx| {
            // Redraw the progress panel until this scan is no longer the current one.
            loop {
                cx.background_executor().timer(Duration::from_millis(180)).await;
                let running = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.screen == Screen::Scanning && this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &watched))
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| this.scan_finished(shared, result, cx));
        })
        .detach();
        cx.notify();
    }

    fn scan_finished(&mut self, shared: Arc<Shared>, result: Result<job::Scanned, String>, cx: &mut Context<Self>) {
        if !self.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &shared)) {
            return; // A newer scan replaced this one.
        }
        let scanned = match result {
            Ok(s) => s,
            Err(e) => {
                self.job = None;
                self.progress(miga_platform::Progress::None);
                if self.rescanning.is_some() && !self.after_move {
                    // Nothing was moved: the map on screen is still as good as before.
                    self.rescanning = None;
                    self.carried = Default::default();
                    self.status = format!("No se pudo volver a analizar. {e}").into();
                    cx.notify();
                    return;
                }
                if let Some((_, summary)) = self.rescanning.take() {
                    self.status = format!("{summary} · No se pudo actualizar el mapa. {e}").into();
                    self.map = None;
                    self.screen = Screen::Welcome;
                    cx.notify();
                    return;
                }
                let cancelled = shared.cancel.load(Ordering::Relaxed);
                self.status = if cancelled { "Análisis cancelado".into() } else { format!("No se pudo analizar la carpeta. {e}").into() };
                self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
                cx.notify();
                return;
            }
        };
        let map = scanned.map;
        let bytes = map.root_id.map_or(0, |r| map.nodes[r].bytes);
        self.base_status = summary_line(bytes, map.warnings, map.links, &scanned.usage_summary);
        self.status = self.base_status.clone().into();
        let mut root = map.root_id;
        // Where the user is now, who may have gone on looking around during a rescan.
        let place = |id: Option<miga_model::NodeId>| Some(self.map.as_ref()?.path(id?));
        let (here, picked) = (place(self.current), place(self.selected));
        let mut recovered = 0;
        let changed;
        if let Some((folder, summary)) = self.rescanning.take() {
            // Same folder again: keep the confirmations that still apply and return to where it was.
            if !self.after_move {
                self.base_status = format!("Actualizado a las {} · {}", chrono::Local::now().format("%H:%M"), self.base_status);
            }
            self.status = if summary.is_empty() { self.base_status.clone() } else { format!("{summary} · {}", self.base_status) }.into();
            if let Some(path) = here.or(folder) {
                let mut p = Some(path.as_str());
                while let Some(candidate) = p {
                    if let Some(id) = map.get(candidate) {
                        root = Some(id);
                        break;
                    }
                    p = miga_model::rules::parent(candidate);
                }
            }
            self.decisions = Decisions::default();
            changed = self.carried.apply_plain(&map, &mut self.decisions, self.after_move);
            self.current = None;
            self.layout = None;
            self.prune_started = Some(std::time::Instant::now());
        } else {
            // Another day: what was marked and has not changed is marked again.
            self.carried = store::marks().split(&map.root).0;
            changed = self.carried.apply_plain(&map, &mut self.decisions, false);
            recovered = self.decisions.confirmed.len();
        }
        if let Some(text) = marks_line(recovered as u64, changed as u64) {
            self.status = format!("{text} · {}", self.status).into();
            self.base_status = format!("{text} · {}", self.base_status);
        }
        self.recents = store::remember(&map.root, bytes);
        self.analysed = chrono::Local::now();
        // `MIGA_BENCH=<file>`: record how long the walk and model took, for benchmarks.
        if let Some(file) = std::env::var_os("MIGA_BENCH") {
            let line = format!("map_ms={} nodes={}\n", shared.started.elapsed().as_millis(), map.nodes.len());
            let _ = std::fs::write(file, line);
        }
        self.map = Some(map);
        self.lens.before = scanned.before;
        self.decisions.usage = scanned.usage.keys().copied().collect();
        self.usage_owners = scanned.usage;
        self.thumbs.clear();
        *self.facts.borrow_mut() = None;
        self.lens.stale();
        self.restore_file_decisions();
        // Whoever went back to the start meanwhile stays there, with the map one click away.
        let home = self.screen == Screen::Welcome;
        self.show_map(root, cx);
        if let (Some(path), Some(map)) = (picked, &self.map)
            && let Some(id) = map.get(&path).filter(|&id| map.parent(id) == self.current)
        {
            self.selected = Some(id);
        }
        self.screen = if home { Screen::Welcome } else { Screen::Map };
        self.progress(miga_platform::Progress::None);
        self.find_duplicates(shared, scanned.candidates, cx);
    }

    /// `MIGA_EXIT_AFTER_SCAN=1`: quit once the map and duplicates are done. Used to train
    /// the profile-guided build, whose profile is written only on a normal exit.
    fn exit_if_training(&self, cx: &mut Context<Self>) {
        if std::env::var_os("MIGA_EXIT_AFTER_SCAN").is_some() {
            cx.quit();
        }
    }

    /// Shows `p` on the taskbar button.
    pub fn progress(&self, p: miga_platform::Progress) {
        if let Some(t) = &self.taskbar {
            t.set(p);
        }
    }

    /// Re-applies saved file confirmations whose file is unchanged, then propagates review flags.
    pub fn restore_file_decisions(&mut self) {
        let Some(map) = &mut self.map else { return };
        self.decisions.safe_files.clear();
        for (path, saved) in &self.file_decisions {
            if let Some(id) = map.get(path)
                && !map.nodes[id].dir
                && store::file_stamp(path, map.nodes[id].bytes).as_ref() == Some(saved)
            {
                self.decisions.safe_files.insert(id);
            }
        }
        map.propagate(&self.decisions.safe_files);
    }

    /// Second step: verify duplicates while the map is already on screen.
    fn find_duplicates(&mut self, shared: Arc<Shared>, candidates: BTreeMap<u64, Vec<PathBuf>>, cx: &mut Context<Self>) {
        if candidates.is_empty() {
            self.job = None;
            self.carried = Default::default();
            self.save_marks();
            self.exit_if_training(cx);
            return;
        }
        let work = cx.background_executor().spawn({
            let (shared, root) = (shared.clone(), self.scan_root.clone().unwrap_or_default());
            async move { job::duplicates(root, candidates, &shared) }
        });
        let watched = shared.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let running = this
                    .update(cx, |this, cx| {
                        let mine = this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &watched));
                        if mine && let Some((a, b)) = watched.live.lock().unwrap().verify {
                            this.progress(miga_platform::Progress::Value(a as u64, b as u64));
                            this.status = format!("{} · Buscando duplicados: {} de {}", this.base_status, format::count(a as u64), format::count(b as u64)).into();
                            cx.notify();
                        }
                        mine
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let groups = work.await;
            let _ = this.update(cx, |this, cx| {
                if !this.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &shared)) {
                    return;
                }
                this.job = None;
                this.progress(miga_platform::Progress::None);
                this.exit_if_training(cx);
                let (Some(groups), Some(map)) = (groups, this.map.as_mut()) else { return };
                let found = map.apply_duplicates(&groups);
                this.carried.apply_copies(map, &mut this.decisions);
                let dup = if found > 0 {
                    format::plural(map.groups.len() as u64, "grupo de duplicados", "grupos de duplicados")
                } else {
                    "Sin duplicados".into()
                };
                this.status = format!("{} · {dup}", this.base_status).into();
                if found > 0 {
                    map.propagate(&this.decisions.safe_files);
                }
                this.save_marks();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.status = "Análisis cancelado".into();
        self.screen = if self.map.is_some() { Screen::Map } else { Screen::Welcome };
        self.progress(miga_platform::Progress::None);
        cx.notify();
    }
}

/// What happened to the marks of the last time, when something did.
fn marks_line(recovered: u64, changed: u64) -> Option<String> {
    let back = (recovered > 0).then(|| format::plural(recovered, "carpeta sigue marcada", "carpetas siguen marcadas"));
    let gone = (changed > 0).then(|| format::plural(changed, "carpeta marcada ha cambiado: revísala", "carpetas marcadas han cambiado: revísalas"));
    match (back, gone) {
        (Some(a), Some(b)) => Some(format!("{a} · {b}")),
        (a, b) => a.or(b),
    }
}

/// Status line of a finished analysis. What could not be read or was skipped is only
/// mentioned when there is some.
fn summary_line(bytes: u64, unread: u64, links: u64, usage: &str) -> String {
    let mut parts = vec![format!("{} en total", format::size(bytes))];
    if unread > 0 {
        parts.push(format::plural(unread, "elemento no se pudo leer", "elementos no se pudieron leer"));
    }
    if links > 0 {
        parts.push(format::plural(links, "enlace sin seguir", "enlaces sin seguir"));
    }
    parts.push(usage.to_string());
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::summary_line;

    #[test]
    fn the_status_line_leaves_out_what_did_not_happen() {
        assert_eq!(summary_line(1536, 0, 0, "Uso"), "1,5 KiB en total · Uso");
        assert_eq!(summary_line(1024, 1, 2, "Uso"), "1 KiB en total · 1 elemento no se pudo leer · 2 enlaces sin seguir · Uso");
    }
}
