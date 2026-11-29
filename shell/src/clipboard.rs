//! The clipboard's picture, for a paste the webview hands the page without it.
//!
//! `WebKitGTK` (2.52, `libwebkit2gtk-4.1`) puts no picture in a paste event: with an image on the
//! clipboard, `clipboardData`'s types, files and items are all empty, and `navigator.clipboard`
//! does not carry it either. GTK's own clipboard does (under `WSLg` a Windows screenshot arrives as
//! `image/bmp`, which `Clipboard::request_image` decodes to a pixbuf), so on Linux the HUD asks the
//! shell for it ([`crate::commands::clipboard_image`]) when a paste carries nothing at all.
//!
//! On macOS and Windows the webview delivers a pasted image in the event itself (assumed, not
//! tested here), so [`read`] answers "none" there without touching the clipboard.

/// The largest picture the shell hands over: an attachment's limit, 20 MiB.
pub const IMAGE_LIMIT: usize = crate::commands::ASSET_LIMIT;

/// The largest picture the shell encodes: 256 MiB of pixels, read before the encode on the main
/// thread, so a picture far over [`IMAGE_LIMIT`] is refused without holding the main loop for it.
pub const RAW_LIMIT: usize = 256 * 1024 * 1024;

/// The bounds a picture is held to: its pixels before the encode, its PNG after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of pixels encoded ([`RAW_LIMIT`]).
    pub raw: usize,
    /// The largest PNG handed over ([`IMAGE_LIMIT`]).
    pub png: usize,
}

/// The shell's bounds.
pub const LIMITS: Limits = Limits {
    raw: RAW_LIMIT,
    png: IMAGE_LIMIT,
};

/// Why the clipboard's picture could not be read. Its text never holds the picture's bytes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClipboardError {
    /// The picture is over a limit: its pixels before the encode, or its PNG after.
    #[error("the clipboard's image is {bytes} bytes, over the {limit}-byte limit")]
    TooLarge {
        /// The pixels' or the PNG's size.
        bytes: usize,
        /// The limit it is over.
        limit: usize,
    },
    /// The picture did not encode as PNG.
    #[error("the clipboard's image does not encode as PNG: {0}")]
    Encode(String),
    /// The main thread did not take the read, or GTK did not answer it in time.
    #[error("the clipboard did not answer: {0}")]
    Unanswered(String),
}

#[cfg(target_os = "linux")]
pub use linux::{png_of, read};

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use gtk::gdk_pixbuf::Pixbuf;

    use super::{ClipboardError, LIMITS, Limits};

    /// How long the read waits for GTK's answer. GTK answers a request itself once the
    /// clipboard's owner does not; this only bounds a paste that would otherwise never settle.
    const WAIT: Duration = Duration::from_secs(10);

    /// The clipboard's picture as PNG, `None` when the clipboard holds none.
    ///
    /// GTK runs on the main thread only and a command runs off it, so the request goes there
    /// through `run_on_main_thread` and its answer comes back on a channel: an asynchronous
    /// request (`request_image`), never `wait_for_image`, so the main loop is never blocked on
    /// itself. The PNG is encoded in GTK's callback, on the main thread: the main loop is held
    /// for one encode of one picture (the rejected option: send `read_pixel_bytes` to another
    /// thread and rebuild the pixbuf there, more code for a paste the user just made).
    ///
    /// # Errors
    ///
    /// [`ClipboardError`]: over [`LIMITS`], not encoded, or not answered.
    pub async fn read<R: tauri::Runtime>(
        app: &tauri::AppHandle<R>,
    ) -> Result<Option<Vec<u8>>, ClipboardError> {
        let (answer, answered) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            clipboard.request_image(move |_, image| {
                // A read that timed out dropped the receiver: nothing waits for this answer, so
                // nothing is encoded for it.
                if !answer.is_closed() {
                    answer.send(png_of(image, LIMITS)).ok();
                }
            });
        })
        .map_err(|error| ClipboardError::Unanswered(error.to_string()))?;
        tokio::time::timeout(WAIT, answered)
            .await
            .map_err(|_| ClipboardError::Unanswered(format!("no answer in {WAIT:?}")))?
            .map_err(|_| ClipboardError::Unanswered("GTK dropped the request".to_owned()))?
    }

    /// `image` as PNG bytes, `None` for no image.
    ///
    /// # Errors
    ///
    /// [`ClipboardError::TooLarge`] when its pixels are over `limits.raw` (not encoded) or its PNG
    /// over `limits.png`, [`ClipboardError::Encode`] when gdk-pixbuf cannot write it.
    pub fn png_of(
        image: Option<&Pixbuf>,
        limits: Limits,
    ) -> Result<Option<Vec<u8>>, ClipboardError> {
        let Some(image) = image else {
            return Ok(None);
        };
        let raw = image.byte_length();
        if raw > limits.raw {
            return Err(ClipboardError::TooLarge {
                bytes: raw,
                limit: limits.raw,
            });
        }
        let png = image
            .save_to_bufferv("png", &[])
            .map_err(|error| ClipboardError::Encode(error.to_string()))?;
        if png.len() > limits.png {
            return Err(ClipboardError::TooLarge {
                bytes: png.len(),
                limit: limits.png,
            });
        }
        Ok(Some(png))
    }

    #[cfg(test)]
    mod tests {
        use gtk::gdk_pixbuf::{Colorspace, Pixbuf};

        use super::{ClipboardError, LIMITS, Limits, png_of};

        const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

        /// A small picture, as `request_image` hands one over; gdk-pixbuf needs no GTK init.
        fn picture(width: i32, height: i32) -> Pixbuf {
            let pixbuf = Pixbuf::new(Colorspace::Rgb, true, 8, width, height).unwrap();
            pixbuf.fill(0x3366_99ff);
            pixbuf
        }

        #[test]
        fn a_clipboard_with_no_image_is_none() {
            assert_eq!(png_of(None, LIMITS), Ok(None));
        }

        #[test]
        fn a_picture_is_handed_over_as_png() {
            let png = png_of(Some(&picture(4, 3)), LIMITS).unwrap().unwrap();

            assert_eq!(png[..8], PNG_SIGNATURE);
            let decoded = Pixbuf::from_read(std::io::Cursor::new(png)).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (4, 3));
        }

        #[test]
        fn a_png_over_the_limit_is_refused_with_its_size() {
            let refused = png_of(Some(&picture(64, 64)), Limits { png: 16, ..LIMITS }).unwrap_err();

            assert!(
                matches!(refused, ClipboardError::TooLarge { bytes, limit: 16 } if bytes > 16),
                "{refused:?}"
            );
        }

        /// 64 x 64 RGBA is 16 384 bytes of pixels: over a 1 000-byte cap, it is never encoded.
        #[test]
        fn pixels_over_the_raw_limit_are_refused_before_the_encode() {
            let refused = png_of(
                Some(&picture(64, 64)),
                Limits {
                    raw: 1_000,
                    ..LIMITS
                },
            );

            assert_eq!(
                refused,
                Err(ClipboardError::TooLarge {
                    bytes: 16_384,
                    limit: 1_000
                })
            );
        }

        #[test]
        fn a_png_at_the_limit_is_handed_over() {
            let size = png_of(Some(&picture(8, 8)), LIMITS).unwrap().unwrap().len();

            assert_eq!(
                png_of(
                    Some(&picture(8, 8)),
                    Limits {
                        png: size,
                        ..LIMITS
                    }
                )
                .map(|png| png.map(|png| png.len())),
                Ok(Some(size))
            );
        }
    }
}

/// "None" on an OS whose webview hands a pasted picture to the page in the event itself.
///
/// # Errors
///
/// None; the `Result` matches the Linux read's.
#[cfg(not(target_os = "linux"))]
#[expect(
    clippy::unused_async,
    reason = "the same signature as the Linux read, which awaits GTK's answer"
)]
pub async fn read<R: tauri::Runtime>(
    _app: &tauri::AppHandle<R>,
) -> Result<Option<Vec<u8>>, ClipboardError> {
    Ok(None)
}
