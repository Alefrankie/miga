//! Shell thumbnails for the preview, fetched on a thread of their own and cached per node.

use crate::app::{Cx, Miga};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use miga_model::{Map, NodeId};
use std::sync::Arc;

impl Miga {
    /// The thumbnail of `id`, or `None` while it loads or when Windows has none.
    /// The first call starts loading it.
    pub fn thumbnail(&mut self, id: NodeId, path: String, dir: bool, cx: &mut Cx) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.thumbs.get(&id) {
            return cached.clone();
        }
        self.thumbs.insert(id, None);
        let asked = path.clone();
        let task = cx.background_executor().spawn(async move {
            // COM is initialised per thread, so the shell call gets a fresh one.
            std::thread::spawn(move || miga_platform::thumbnail(std::path::Path::new(&path), 256, dir))
                .join()
                .ok()
                .flatten()
                .and_then(|t| RgbaImage::from_raw(t.width, t.height, t.bgra))
                // GPUI keeps image pixels in BGRA order, as the shell returns them.
                .map(|pixels| Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
        });
        cx.spawn(async move |this, cx| {
            let image = task.await;
            let _ = this.update(cx, |this, cx| {
                // A new analysis reuses the same ids for other files.
                if this.map.as_ref().is_some_and(|m| still(m, id, &asked)) {
                    this.thumbs.insert(id, image);
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }
}

/// Whether `id` is still the item at `path`.
fn still(map: &Map, id: NodeId, path: &str) -> bool {
    id < map.nodes.len() && map.path(id) == path
}

#[cfg(test)]
mod tests {
    use super::*;
    use miga_model::{Context, Listing};

    #[test]
    fn a_late_thumbnail_does_not_land_on_another_file() {
        let map = |file: &str| {
            let mut l = Listing::default();
            l.add_text("C:\\r", false, vec![(1, file.into())]);
            Map::from_listing(l, "C:\\r", &Context::default(), 0, 0)
        };
        let id = map("a.pdf").get("C:\\r\\a.pdf").unwrap();
        assert!(still(&map("a.pdf"), id, "C:\\r\\a.pdf"));
        assert!(!still(&map("b.pdf"), id, "C:\\r\\a.pdf"), "same id, another file");
        assert!(!still(&Map::default(), id, "C:\\r\\a.pdf"));
    }
}
