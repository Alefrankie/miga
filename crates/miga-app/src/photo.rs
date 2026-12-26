//! Photos for the preview and the viewer. GPUI keeps every image it ever opened, whole: 90 MB or
//! more for a phone photo. Here the preview uses a small copy, only the last one is kept, and
//! the large one goes when the viewer closes.

use gpui::{App, Asset, Global, ImageCacheError, ImageSource, RenderImage, Window};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, metadata::Orientation};
use std::{
    fs::File,
    future::Future,
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::Arc,
};

/// How large a photo is wanted; larger ones are reduced.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Detail {
    Preview,
    Viewer,
}

impl Detail {
    /// Longest side. The viewer's is well under what graphics cards accept.
    fn longest(self) -> u32 {
        match self {
            Detail::Preview => 1024,
            Detail::Viewer => 8192,
        }
    }
}

type Wanted = (PathBuf, Detail);

/// The photos in memory: at most one for each detail.
#[derive(Default)]
struct Shown(Vec<Wanted>);

impl Global for Shown {}

enum Loader {}

impl Asset for Loader {
    type Source = Wanted;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    // An `async fn` would borrow the app, which the trait does not allow.
    #[allow(clippy::manual_async_fn)]
    fn load((path, detail): Wanted, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { read(&path, detail.longest()).map_err(|e| ImageCacheError::Asset(e.to_string().into())) }
    }
}

/// The photo at `path`, upright. Showing another one with the same detail frees it.
pub fn source(path: PathBuf, detail: Detail) -> ImageSource {
    let wanted = (path, detail);
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let shown = &mut cx.default_global::<Shown>().0;
        if !shown.contains(&wanted) {
            let old = shown.extract_if(.., |(_, d)| *d == detail).collect();
            shown.push(wanted.clone());
            free(old, cx);
        }
        window.use_asset::<Loader>(&wanted, cx)
    })
}

/// Frees the photo of the viewer.
pub fn close(cx: &mut App) {
    let old = cx.default_global::<Shown>().0.extract_if(.., |(_, d)| *d == Detail::Viewer).collect();
    free(old, cx);
}

fn free(photos: Vec<Wanted>, cx: &mut App) {
    // Later, since the window being updated now is out of GPUI's reach.
    cx.defer(move |cx| {
        for old in photos {
            if let Some(Ok(image)) = cx.fetch_asset::<Loader>(&old).0.peek().cloned() {
                cx.drop_image(image, None);
            }
            cx.remove_asset::<Loader>(&old);
        }
    });
}

fn decoder(path: &Path) -> image::ImageResult<impl ImageDecoder> {
    let file = File::open(path)?;
    if miga_scan::only_online(&file.metadata()?) {
        return Err(io::Error::other("only online").into());
    }
    ImageReader::new(BufReader::new(file)).with_guessed_format()?.into_decoder()
}

fn read(path: &Path, longest: u32) -> image::ImageResult<Arc<RenderImage>> {
    let mut decoder = decoder(path)?;
    // Phones store photos lying down and note how to turn them.
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    if image.width().max(image.height()) > longest {
        image = image.thumbnail(longest, longest);
    }
    image.apply_orientation(turn);
    let mut pixels = image.into_rgba8();
    // GPUI wants BGRA.
    pixels.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

/// Width and height as seen, from the header alone.
pub fn size(path: &Path) -> Option<(usize, usize)> {
    let mut decoder = decoder(path).ok()?;
    let imagesize::ImageSize { width: w, height: h } = imagesize::size(path).ok()?;
    let on_its_side = decoder.orientation().is_ok_and(|o| {
        matches!(o, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
    });
    Some(if on_its_side { (h, w) } else { (w, h) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×1 BMP, blue then red.
    fn bmp() -> Vec<u8> {
        let mut b = b"BM".to_vec();
        for v in [62u32, 0, 54, 40, 2, 1, 1 | 24 << 16, 0, 8, 0, 0, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        b.extend([255, 0, 0, 0, 0, 255, 0, 0]);
        b
    }

    #[test]
    fn reads_what_gpui_draws_and_reports_a_broken_file() {
        let dir = std::env::temp_dir().join(format!("miga-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (good, bad) = (dir.join("a.bmp"), dir.join("b.jpg"));
        std::fs::write(&good, bmp()).unwrap();
        std::fs::write(&bad, b"\xff\xd8\xff\xe0nothing").unwrap();
        assert_eq!(size(&good), Some((2, 1)));
        assert_eq!(read(&good, 9).unwrap().as_bytes(0), Some(&[255, 0, 0, 255, 0, 0, 255, 255][..]));
        assert_eq!(read(&good, 1).unwrap().size(0).width.0, 1, "reduced");
        assert!(read(&bad, 9).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
