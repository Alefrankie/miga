//! Shell thumbnails for the preview, fetched on a thread of their own and cached per node.

use crate::app::{Cx, Miga};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use miga_model::NodeId;
use std::sync::Arc;

impl Miga {
    /// The thumbnail of `id`, or `None` while it loads or when Windows has none.
    /// The first call starts loading it.
    pub fn thumbnail(&mut self, id: NodeId, path: String, dir: bool, cx: &mut Cx) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.thumbs.get(&id) {
            return cached.clone();
        }
        self.thumbs.insert(id, None);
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
                this.thumbs.insert(id, image);
                cx.notify();
            });
        })
        .detach();
        None
    }
}
