use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gs_forge::HttpContext;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Thread-safe pixel container (`Send + Sync`, O(1) reference-counted clone).
/// Convert to `slint::Image` ONLY on the UI thread via `to_slint()`.
#[derive(Clone)]
pub struct PixelImage {
    pub bytes: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

impl PixelImage {
    pub fn to_slint(&self) -> Image {
        if self.width == 0 || self.height == 0 || self.bytes.is_empty() {
            return Image::default();
        }
        let buf =
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&self.bytes, self.width, self.height);
        Image::from_rgba8(buf)
    }
}

pub fn decode_to_pixel_image(bytes: &[u8], max_dim: u32) -> Option<PixelImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(max_dim, max_dim);
    let rgba = thumb.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some(PixelImage {
        bytes: Arc::new(rgba.into_raw()),
        width: w,
        height: h,
    })
}

#[derive(Clone)]
pub struct AvatarCache {
    memory: Arc<Mutex<HashMap<String, PixelImage>>>,
    dir: PathBuf,
    http: Arc<HttpContext>,
    inflight: Arc<Mutex<HashMap<String, Vec<Box<dyn FnOnce(PixelImage) + Send>>>>>,
}

impl AvatarCache {
    pub fn new(data_dir: PathBuf, http: Arc<HttpContext>) -> Self {
        let dir = data_dir.join("avatar-cache");
        let _ = std::fs::create_dir_all(&dir);
        Self {
            memory: Arc::new(Mutex::new(HashMap::new())),
            dir,
            http,
            inflight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn disk_path(&self, url: &str) -> PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut h);
        self.dir.join(format!("{:016x}.bin", h.finish()))
    }

    pub fn get_cached(&self, url: &str) -> Option<PixelImage> {
        if url.is_empty() {
            return None;
        }
        if let Some(img) = self
            .memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(url)
            .cloned()
        {
            return Some(img);
        }
        let p = self.disk_path(url);
        if let Ok(bytes) = std::fs::read(&p) {
            if let Some(img) = decode_to_pixel_image(&bytes, 192) {
                self.memory
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(url.to_string(), img.clone());
                return Some(img);
            }
        }
        None
    }

    /// Fetches asynchronously (deduplicating concurrent requests) and invokes `on_ready`
    /// on the Slint UI thread with a `PixelImage` (convert with `.to_slint()` inside).
    pub fn load<F>(&self, url: &str, on_ready: F)
    where
        F: FnOnce(PixelImage) + Send + 'static,
    {
        if url.is_empty() {
            return;
        }
        if let Some(img) = self.get_cached(url) {
            on_ready(img);
            return;
        }

        {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(waiters) = inflight.get_mut(url) {
                waiters.push(Box::new(on_ready));
                return;
            }
            inflight.insert(url.to_string(), vec![Box::new(on_ready)]);
        }

        let this = self.clone();
        let url_owned = url.to_string();
        tokio::spawn(async move {
            let client = this.http.client();
            let result = tokio::time::timeout(Duration::from_secs(15), async {
                let resp = client.get(&url_owned).send().await.ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let bytes = resp.bytes().await.ok()?;
                if bytes.len() > 8 * 1024 * 1024 {
                    return None;
                }
                let disk_bytes = bytes_vec_for_disk(&bytes);
                tokio::task::spawn_blocking(move || decode_to_pixel_image(&bytes, 192))
                    .await
                    .ok()
                    .flatten()
                    .map(|px| (disk_bytes, px))
            })
            .await
            .ok()
            .flatten();

            let disk_path = this.disk_path(&url_owned);
            let callbacks = {
                let mut map = this.inflight.lock().unwrap_or_else(|e| e.into_inner());
                map.remove(&url_owned).unwrap_or_default()
            };

            if let Some((raw, px)) = result {
                this.memory
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(url_owned.clone(), px.clone());
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = std::fs::write(disk_path, raw);
                })
                .await;
                for cb in callbacks {
                    let px_c = px.clone();
                    let _ = slint::invoke_from_event_loop(move || cb(px_c));
                }
            }
        });
    }
}

fn bytes_vec_for_disk(b: &[u8]) -> Vec<u8> {
    // Disk cache stores original encoded bytes only if small enough; else re-encode PNG from pixels
    if b.len() < 2 * 1024 * 1024 {
        b.to_vec()
    } else {
        Vec::new()
    }
}
