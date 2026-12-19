//! Headless parity screenshots on a worker box with no GPU.
//!
//! Why this module exists, from the pinned sources (gpui-ce
//! 0.2.2, gpui_ce_platform 0.1.0, gpui_ce_linux 0.1.0,
//! gpui_ce_wgpu 0.1.0, read in the registry sources on the
//! gate box, 10 Dec 2026):
//!
//! * `gpui::HeadlessAppContext` (behind the non-default
//!   `test-support` feature) opens hidden windows on a
//!   deterministic test platform and captures pixels through
//!   `capture_screenshot`, but only when the caller supplies
//!   a renderer factory that returns a
//!   `gpui::PlatformHeadlessRenderer`. Its own doc example
//!   wires `gpui_platform::current_headless_renderer()` as
//!   that factory and `gpui_wgpu::CosmicTextSystem` as the
//!   text system.
//! * In gpui_ce_platform 0.1.0, `current_headless_renderer`
//!   returns a Metal renderer on macOS and `None` on every
//!   other platform. There is no Linux headless renderer in
//!   the pinned stack: gpui_ce_wgpu 0.1.0 exports only the
//!   surface-bound `WgpuRenderer` (no offscreen target, no
//!   readback), and the Linux headless platform window's
//!   `draw` is a no-op. That is also why the release binary
//!   under Xvfb painted black on the worker box: nothing in
//!   the pinned Linux stack paints without a real surface,
//!   and the box has no GPU device.
//! * The seam is public, though: `PlatformHeadlessRenderer`
//!   is three methods over the public `Scene` primitive
//!   lists, and `PlatformAtlas` hands the renderer the exact
//!   glyph, SVG and image tile bytes the paint pass produced.
//!
//! So this module implements that seam on the CPU:
//! [`CpuHeadlessRenderer`] rasterizes the same scene the GPU
//! renderer would consume (shadows, quads, paths, underlines,
//! monochrome, subpixel and polychrome sprites, in
//! `Scene::batches` draw order, clipped by each primitive's
//! content mask) into an `RgbaImage`, and [`CpuAtlas`] keeps
//! the tile bytes in memory. Text is shaped and rasterized by
//! the real `CosmicTextSystem`, the same text system the
//! Linux platform uses, so glyph pixels are real; layout,
//! colors and geometry come from the real element tree. What
//! is approximated, and named here so nobody overclaims:
//! shadow blur is an SDF falloff instead of the GPU blur,
//! gradient and pattern backgrounds are skipped and counted
//! (the surfaces paint flat WDS tokens, so the count is
//! expected to stay zero), backdrop filters and paint
//! surfaces are counted and skipped, dashed borders paint
//! solid, wavy underlines paint straight, and sprite
//! transforms other than identity are inverse-mapped without
//! filtering. A screenshot from this renderer proves layout,
//! token colors, text and icon placement; it does not prove
//! GPU compositing, which still needs a real GPU window.
//!
//! The capture driver (feature `headless-shots`, Linux) opens
//! every surface in a `HeadlessAppContext` at fixed sizes
//! in light and dark and writes PNG files plus a structured
//! report: 312 shots, the shell in both schemes on desktop
//! and mobile, the communities overview in both schemes
//! in the mobile portrait framing through the shell, so
//! its bottom navigation bar paints with the Communities
//! tab active, the message menu, reply bar and the
//! poll and event cards on desktop and in the mobile
//! portrait framing standing
//! over the shell conversation in both schemes, the
//! Message info panel and Select messages standing
//! over the shell conversation in both schemes, the
//! chat row menu and Select chats standing over the
//! shell list in both schemes, 97
//! module surfaces in both schemes, and 48 of them
//! again in Indonesian in both schemes at the same
//! 440 pt panel framing (chat list,
//! conversation, the rich text bubbles, settings root and
//! the privacy,
//! chats, notifications, storage, shortcuts, help, theme and
//! app-lock sub-pages, status, channels,
//! communities, calls, new chat, search with a standing
//! query, media gallery and viewer, business, connect, the
//! info drawer root, media sub-page and group root, the
//! drawer-push desktop composition, the 1:1 call stage and
//! the group call grid painting decoded fixture frames, the
//! composer with its emoji picker and attach menu standing
//! over the conversation, a
//! primitives sheet, the account switcher, the update dialog
//! in its up-to-date state, the deep location picker over
//! its empty state, the About dialog over the demo
//! profile, and the bug center over an empty log, plus
//! the batch 30 proof set: status viewer and composer,
//! channel view and info, community home and create, the
//! call dialpad, starred, labels, blocked and archived,
//! the profile, wallpaper and custom theme settings
//! pages, the lock dial, the staged tray, the poll and
//! event sheets, the video transport over a labelled
//! fixture player, voice, document, location and video
//! bubbles, the drawer starred sub-page, and the
//! business catalog, and the proof30 fixer set: channel
//! admin settings, the call link create, join and send
//! dialogs, the business product, cart, orders, quick
//! replies, labels, payments, profile and hours pages,
//! the drawer media links and docs tabs and its
//! notifications, disappearing, encryption, chat lock,
//! group settings, invite, add participants, requests
//! and reported sub-pages, every toast state, and the
//! emoji, sticker, GIF, contacts, forward and camera
//! pickers). Fixture-backed shots say so at
//! their seed; none paints fixture data as a live
//! account.
//! The test platform window has a fixed scale factor
//! of 2.0, so PNG device pixels are twice the logical size
//! on each axis (a 1440x900 shell shot is a 2880x1800 PNG).
//! The shell scheme setter stands public, so the shell
//! shots cover both schemes, and the module pairs come from
//! composing the module renders directly over the demo
//! model, the same data mapping the shell applies. Run it
//! through the ignored test:
//!
//! ```sh
//! WHATNEXT_SHOTS_DIR=evidence/gpui cargo test -p gpui-app \
//!   --features headless-shots capture_core_surface_shots \
//!   -- --ignored --nocapture
//! ```
//!
//! Beside the core set, `capture_settings_mobile_shots`
//! paints archived, the settings root, the chats page
//! and the profile editor dark at the mobile 9:16
//! framing (405x720), the four surfaces the frozen
//! mobile reference frames pair against; the core set
//! paints them at the 440 pt panel framing only.
//! `capture_business_home_shots` paints the business
//! tools home dark in English at the same mobile
//! framing and at the 440 pt desktop panel, the
//! capture the frozen business-home pair was missing.
//!
//! No overflow workaround stands behind this run: the new
//! chat section header id that panicked debug builds in
//! batch 8 folds with wrapping arithmetic since batch 9,
//! so the capture runs as a plain debug build.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{
    AtlasKey, AtlasTextureId, AtlasTile, Background, Bounds, ContentMask, Corners, DevicePixels,
    Hsla, PlatformAtlas, PrimitiveBatch, Quad, Scene, SceneHsla, Size, TileId,
};
// The trait itself only exists under gpui test-support,
// which the headless-shots feature enables.
#[cfg(feature = "headless-shots")]
use gpui::PlatformHeadlessRenderer;
use image::RgbaImage;

// ---------------------------------------------------------------------------
// Scene statistics
// ---------------------------------------------------------------------------

/// Frozen-reference diff pair surfaces, batch 10 registry.
/// A surface listed here still needs a fresh capture and a
/// numeric diff below threshold before any parity item
/// rises; surfaces without a frozen native frame hard-fail
/// in the harness instead of pairing against own-app shots.
pub const DIFF_PAIR_SURFACES: [&str; 24] = [
    "home-mobile-9x16-dark",
    "archived-mobile-dark",
    "chat-settings-mobile-dark",
    "settings-mobile-dark",
    "profile-settings-mobile-dark",
    "business-home-mobile-dark",
    "communities-mobile-dark",
    "home-desktop-dark",
    "home-desktop-light",
    "conversation-desktop-dark",
    "conversation-desktop-light",
    "composer-desktop-dark",
    "drawer-desktop-dark",
    "settings-desktop-dark",
    "status-desktop-dark",
    "channels-desktop-dark",
    "calls-desktop-dark",
    "search-desktop-dark",
    "conversation-mobile-dark",
    "composer-mobile-dark",
    "status-mobile-dark",
    "channels-mobile-dark",
    "calls-mobile-dark",
    "search-mobile-dark",
];

/// Primitive counts from the last rasterized scene, plus the
/// honest skip counters. A parity report prints these next to
/// every PNG so a blank or degraded capture cannot pass as a
/// screenshot: zero quads or zero glyphs on a text surface is
/// a failed capture, and a nonzero skip count names exactly
/// what the CPU renderer did not paint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneStats {
    pub shadows: usize,
    pub quads: usize,
    pub paths: usize,
    pub underlines: usize,
    pub monochrome_sprites: usize,
    pub subpixel_sprites: usize,
    pub polychrome_sprites: usize,
    /// Paint surfaces (video frames), counted, not painted.
    pub surfaces: usize,
    /// Backdrop filters, counted, not painted.
    pub backdrop_filters: usize,
    /// Gradient or pattern backgrounds skipped because only
    /// solid fills rasterize here.
    pub skipped_backgrounds: usize,
    /// Sprites whose atlas tile was missing at paint time.
    pub missing_tiles: usize,
}

impl SceneStats {
    /// Total primitives the scene carried.
    #[must_use]
    pub const fn total(self) -> usize {
        self.shadows
            .saturating_add(self.quads)
            .saturating_add(self.paths)
            .saturating_add(self.underlines)
            .saturating_add(self.monochrome_sprites)
            .saturating_add(self.subpixel_sprites)
            .saturating_add(self.polychrome_sprites)
            .saturating_add(self.surfaces)
            .saturating_add(self.backdrop_filters)
    }

    /// One-line structured form for reports and logs:
    /// `quads=812 glyphs=1930 paths=4 skipped=0`.
    #[must_use]
    pub fn summary(self) -> String {
        format!(
            "shadows={} quads={} paths={} underlines={} glyphs={} subpixel={} images={} \
             surfaces={} backdrop={} skipped_bg={} missing_tiles={}",
            self.shadows,
            self.quads,
            self.paths,
            self.underlines,
            self.monochrome_sprites,
            self.subpixel_sprites,
            self.polychrome_sprites,
            self.surfaces,
            self.backdrop_filters,
            self.skipped_backgrounds,
            self.missing_tiles,
        )
    }
}

// ---------------------------------------------------------------------------
// CPU atlas
// ---------------------------------------------------------------------------

struct TileData {
    tile: AtlasTile,
    width: u32,
    height: u32,
    /// Tile bytes exactly as the paint pass built them:
    /// one alpha byte per pixel for monochrome tiles, four
    /// BGRA bytes per pixel for subpixel and polychrome
    /// tiles (the upload format gpui_ce_wgpu documents in
    /// its atlas: R8 for monochrome, the color format with
    /// BGRA source bytes otherwise).
    bytes: Vec<u8>,
}

#[derive(Default)]
struct AtlasState {
    by_key: HashMap<AtlasKey, u32>,
    tiles: HashMap<u32, TileData>,
    next_id: u32,
}

/// In-memory sprite atlas: the tile bytes stay on the CPU so
/// the renderer can sample them during rasterization. Tiles
/// are deduplicated by key exactly like the GPU atlas, so a
/// glyph rasterizes once per capture.
#[derive(Default)]
pub struct CpuAtlas {
    state: Mutex<AtlasState>,
}

impl CpuAtlas {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn tile(&self, tile_id: TileId) -> Option<(u32, u32, Vec<u8>)> {
        let state = self.state.lock().ok()?;
        let data = state.tiles.get(&tile_id.0)?;
        Some((data.width, data.height, data.bytes.clone()))
    }
}

impl PlatformAtlas for CpuAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: &AtlasKey,
        build: &mut dyn FnMut() -> gpui::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> gpui::Result<Option<AtlasTile>> {
        let mut state = self.state.lock().expect("cpu atlas lock");
        if let Some(id) = state.by_key.get(key) {
            return Ok(state.tiles.get(id).map(|data| data.tile));
        }
        let Some((size, bytes)) = build()? else {
            return Ok(None);
        };
        state.next_id = state.next_id.saturating_add(1);
        let id = state.next_id;
        let tile = AtlasTile {
            texture_id: AtlasTextureId { index: 0, kind: key.texture_kind() },
            tile_id: TileId(id),
            padding: 0,
            bounds: Bounds { origin: gpui::Point { x: DevicePixels(0), y: DevicePixels(0) }, size },
        };
        state.by_key.insert(key.clone(), id);
        state.tiles.insert(
            id,
            TileData {
                tile,
                width: size.width.0.max(0) as u32,
                height: size.height.0.max(0) as u32,
                bytes: bytes.into_owned(),
            },
        );
        Ok(Some(tile))
    }

    fn remove(&self, key: &AtlasKey) {
        let mut state = self.state.lock().expect("cpu atlas lock");
        if let Some(id) = state.by_key.remove(key) {
            state.tiles.remove(&id);
        }
    }

    #[cfg(feature = "headless-shots")]
    fn contains(&self, key: &AtlasKey) -> bool {
        self.state.lock().is_ok_and(|state| state.by_key.contains_key(key))
    }
}

// ---------------------------------------------------------------------------
// CPU renderer
// ---------------------------------------------------------------------------

/// A `PlatformHeadlessRenderer` that rasterizes on the CPU.
/// One renderer serves one headless window; the factory in
/// the capture driver builds a fresh one per shot and keeps
/// the shared [`SceneStats`] handle for the report.
pub struct CpuHeadlessRenderer {
    atlas: Arc<CpuAtlas>,
    stats: Arc<Mutex<SceneStats>>,
}

impl Default for CpuHeadlessRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuHeadlessRenderer {
    #[must_use]
    pub fn new() -> Self {
        Self {
            atlas: Arc::new(CpuAtlas::new()),
            stats: Arc::new(Mutex::new(SceneStats::default())),
        }
    }

    /// Shared handle to the last scene's statistics, for the
    /// caller that built this renderer through a factory.
    #[must_use]
    pub fn stats_handle(&self) -> Arc<Mutex<SceneStats>> {
        Arc::clone(&self.stats)
    }

    fn rasterize(&self, scene: &Scene, size: Size<DevicePixels>) -> RgbaImage {
        let width = size.width.0.max(0) as u32;
        let height = size.height.0.max(0) as u32;
        let mut canvas = Canvas::new(width, height);
        let mut stats = SceneStats {
            shadows: scene.shadows.len(),
            quads: scene.quads.len(),
            paths: scene.paths.len(),
            underlines: scene.underlines.len(),
            monochrome_sprites: scene.monochrome_sprites.len(),
            subpixel_sprites: scene.subpixel_sprites.len(),
            polychrome_sprites: scene.polychrome_sprites.len(),
            surfaces: scene.surfaces.len(),
            backdrop_filters: scene.backdrop_filters.len(),
            skipped_backgrounds: 0,
            missing_tiles: 0,
        };
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Shadows(range) => {
                    for shadow in &scene.shadows[range] {
                        canvas.shadow(shadow);
                    }
                }
                PrimitiveBatch::Quads(range) => {
                    for quad in &scene.quads[range] {
                        canvas.quad(quad, &mut stats);
                    }
                }
                PrimitiveBatch::Paths(range) => {
                    for path in &scene.paths[range] {
                        canvas.path(path, &mut stats);
                    }
                }
                PrimitiveBatch::Underlines(range) => {
                    for underline in &scene.underlines[range] {
                        canvas.underline(underline);
                    }
                }
                PrimitiveBatch::MonochromeSprites { range, .. } => {
                    for sprite in &scene.monochrome_sprites[range] {
                        canvas.monochrome_sprite(sprite, &self.atlas, &mut stats);
                    }
                }
                PrimitiveBatch::SubpixelSprites { range, .. } => {
                    for sprite in &scene.subpixel_sprites[range] {
                        canvas.subpixel_sprite(sprite, &self.atlas, &mut stats);
                    }
                }
                PrimitiveBatch::PolychromeSprites { range, .. } => {
                    for sprite in &scene.polychrome_sprites[range] {
                        canvas.polychrome_sprite(sprite, &self.atlas, &mut stats);
                    }
                }
                PrimitiveBatch::Surfaces(_) | PrimitiveBatch::BackdropFilters(_) => {}
                PrimitiveBatch::FilterBoundary(_) => {}
            }
        }
        if let Ok(mut slot) = self.stats.lock() {
            *slot = stats;
        }
        canvas.into_image()
    }
}

#[cfg(feature = "headless-shots")]
impl PlatformHeadlessRenderer for CpuHeadlessRenderer {
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> gpui::Result<RgbaImage> {
        Ok(self.rasterize(scene, size))
    }

    fn render_scene(&mut self, scene: &Scene, size: Size<DevicePixels>) -> gpui::Result<()> {
        // The paint pass calls this for every frame; the
        // capture call rasterizes again from the same scene,
        // so counting here keeps the stats honest without
        // paying for pixels nobody reads.
        let _ = size;
        if let Ok(mut slot) = self.stats.lock() {
            *slot = SceneStats {
                shadows: scene.shadows.len(),
                quads: scene.quads.len(),
                paths: scene.paths.len(),
                underlines: scene.underlines.len(),
                monochrome_sprites: scene.monochrome_sprites.len(),
                subpixel_sprites: scene.subpixel_sprites.len(),
                polychrome_sprites: scene.polychrome_sprites.len(),
                surfaces: scene.surfaces.len(),
                backdrop_filters: scene.backdrop_filters.len(),
                skipped_backgrounds: slot.skipped_backgrounds,
                missing_tiles: slot.missing_tiles,
            };
        }
        Ok(())
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        Arc::clone(&self.atlas) as Arc<dyn PlatformAtlas>
    }
}

// ---------------------------------------------------------------------------
// Rasterizer
// ---------------------------------------------------------------------------

/// Premultiplied RGBA canvas, components in 0.0..=1.0.
struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 4]>,
}

type Rgba = [f32; 4];

fn hsla_rgba(color: Hsla) -> Rgba {
    let rgba = gpui::hsla_to_rgba(color);
    [rgba.red, rgba.green, rgba.blue, rgba.alpha]
}

fn scene_rgba(color: SceneHsla) -> Rgba {
    let hsla: Hsla = color.into();
    hsla_rgba(hsla)
}

fn background_rgba(background: Background, stats: &mut SceneStats) -> Option<Rgba> {
    match background.as_solid() {
        Some(color) => Some(hsla_rgba(color)),
        None => {
            stats.skipped_backgrounds = stats.skipped_backgrounds.saturating_add(1);
            None
        }
    }
}

/// Signed distance to a rounded rectangle with per-corner
/// radii, negative inside. Bounds are x, y, width, height in
/// device pixels.
fn rounded_rect_sdf(x: f32, y: f32, bounds: [f32; 4], radii: [f32; 4]) -> f32 {
    let [bx, by, bw, bh] = bounds;
    let cx = bx + bw / 2.0;
    let cy = by + bh / 2.0;
    let radius = if x < cx && y < cy {
        radii[0]
    } else if x >= cx && y < cy {
        radii[1]
    } else if x >= cx && y >= cy {
        radii[2]
    } else {
        radii[3]
    }
    .min(bw / 2.0)
    .min(bh / 2.0)
    .max(0.0);
    let qx = (x - cx).abs() - (bw / 2.0 - radius);
    let qy = (y - cy).abs() - (bh / 2.0 - radius);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

fn bounds_array<T: Copy + std::fmt::Debug + Default + PartialEq>(
    bounds: Bounds<T>,
    read: impl Fn(T) -> f32,
) -> [f32; 4] {
    [
        read(bounds.origin.x),
        read(bounds.origin.y),
        read(bounds.size.width),
        read(bounds.size.height),
    ]
}

fn radii_array(corners: Corners<gpui::ScaledPixels>) -> [f32; 4] {
    [corners.top_left.0, corners.top_right.0, corners.bottom_right.0, corners.bottom_left.0]
}

impl Canvas {
    fn new(width: u32, height: u32) -> Self {
        // An overflowing edge pair rests empty
        // instead of wrapping the pixel count.
        let count = width.checked_mul(height).map_or(0, |n| n as usize);
        Self { width, height, pixels: vec![[0.0; 4]; count] }
    }

    fn into_image(self) -> RgbaImage {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for [r, g, b, a] in self.pixels {
            let unpremultiply = |channel: f32| {
                if a > 0.0 {
                    (channel / a).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            };
            bytes.push((unpremultiply(r) * 255.0).round() as u8);
            bytes.push((unpremultiply(g) * 255.0).round() as u8);
            bytes.push((unpremultiply(b) * 255.0).round() as u8);
            bytes.push((a.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        // An overflowing edge pair rested empty in
        // Canvas::new, so its byte count cannot match
        // the named dimensions; it rests a 0x0 image
        // instead of panicking the capture.
        RgbaImage::from_raw(self.width, self.height, bytes)
            .unwrap_or_else(|| RgbaImage::new(0, 0))
    }

    /// Source-over blend of a straight-alpha color at the
    /// given coverage over the premultiplied destination.
    fn blend(&mut self, x: u32, y: u32, color: Rgba, coverage: f32) {
        // A stray non-finite alpha or channel rests
        // unpainted: NaN slips past alpha <= 0.0 and
        // would poison the premultiplied pixel for
        // every later blend, and an infinite alpha
        // would clamp to a false opaque. The alpha
        // is checked before the clamp so a NaN or
        // infinite color alpha or coverage, whose
        // product is never finite, rests here too.
        let raw_alpha = color[3] * coverage;
        if !raw_alpha.is_finite() || !color[..3].iter().all(|channel| channel.is_finite()) {
            return;
        }
        let alpha = raw_alpha.clamp(0.0, 1.0);
        if alpha <= 0.0 || x >= self.width || y >= self.height {
            return;
        }
        // Wide index math and a checked slot: an
        // overflowing canvas rested empty, so no
        // slot stands behind a huge edge pair.
        let index = y as usize * self.width as usize + x as usize;
        let Some(dst) = self.pixels.get_mut(index) else {
            return;
        };
        let keep = 1.0 - alpha;
        dst[0] = color[0] * alpha + dst[0] * keep;
        dst[1] = color[1] * alpha + dst[1] * keep;
        dst[2] = color[2] * alpha + dst[2] * keep;
        dst[3] = alpha + dst[3] * keep;
    }

    /// Per-channel source-over blend for subpixel
    /// coverage, blended straight because
    /// premultiplied storage cannot carry three
    /// alphas; the alpha channel follows the
    /// strongest coverage.
    fn blend_subpixel(&mut self, x: u32, y: u32, color: Rgba, coverage: [f32; 3]) {
        // Same finite guard as blend: a NaN alpha
        // or coverage slips past the clamp and
        // would poison the premultiplied pixel for
        // every later blend, and an infinite alpha
        // would clamp to a false opaque.
        if !color.iter().all(|channel| channel.is_finite())
            || !coverage.iter().all(|channel| channel.is_finite())
        {
            return;
        }
        if x >= self.width || y >= self.height {
            return;
        }
        let index = y as usize * self.width as usize + x as usize;
        let Some(pixel) = self.pixels.get_mut(index) else {
            return;
        };
        for channel in 0..3 {
            let alpha = (color[3] * coverage[channel]).clamp(0.0, 1.0);
            pixel[channel] = color[channel] * alpha + pixel[channel] * (1.0 - alpha);
        }
        let alpha = (color[3] * coverage.iter().copied().fold(0.0, f32::max)).clamp(0.0, 1.0);
        pixel[3] = alpha + pixel[3] * (1.0 - alpha);
    }

    /// Pixel range a primitive can touch: its bounds grown
    /// by `pad`, clipped to the content mask and the canvas.
    fn span(
        &self,
        bounds: [f32; 4],
        mask: ContentMask<gpui::ScaledPixels>,
        pad: f32,
    ) -> Option<(u32, u32, u32, u32)> {
        let mask = bounds_array(mask.bounds, |value| value.0);
        // A stray non-finite bound, mask or pad rests
        // empty: max and min would otherwise drop the
        // NaN side and paint across the mask or canvas
        // edge the primitive never named.
        if !pad.is_finite()
            || !bounds.iter().all(|value| value.is_finite())
            || !mask.iter().all(|value| value.is_finite())
        {
            return None;
        }
        let x0 = (bounds[0] - pad).max(mask[0]).max(0.0).floor();
        let y0 = (bounds[1] - pad).max(mask[1]).max(0.0).floor();
        let x1 = (bounds[0] + bounds[2] + pad).min(mask[0] + mask[2]).min(self.width as f32).ceil();
        let y1 =
            (bounds[1] + bounds[3] + pad).min(mask[1] + mask[3]).min(self.height as f32).ceil();
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }

    fn quad(&mut self, quad: &Quad, stats: &mut SceneStats) {
        let bounds = bounds_array(quad.bounds, |value| value.0);
        let radii = radii_array(quad.corner_radii);
        let Some((x0, y0, x1, y1)) = self.span(bounds, quad.content_mask, 1.0) else {
            return;
        };
        let background = background_rgba(quad.background, stats);
        let border = scene_rgba(quad.border_color);
        let widths = [
            quad.border_widths.top.0,
            quad.border_widths.right.0,
            quad.border_widths.bottom.0,
            quad.border_widths.left.0,
        ];
        let has_border = widths.iter().any(|width| *width > 0.0) && border[3] > 0.0;
        let inner = [
            bounds[0] + widths[3],
            bounds[1] + widths[0],
            (bounds[2] - widths[3] - widths[1]).max(0.0),
            (bounds[3] - widths[0] - widths[2]).max(0.0),
        ];
        let inner_radii = [
            (radii[0] - widths[3].max(widths[0])).max(0.0),
            (radii[1] - widths[1].max(widths[0])).max(0.0),
            (radii[2] - widths[1].max(widths[2])).max(0.0),
            (radii[3] - widths[3].max(widths[2])).max(0.0),
        ];
        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let coverage = (0.5 - rounded_rect_sdf(px, py, bounds, radii)).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                if has_border {
                    let inner_coverage =
                        (0.5 - rounded_rect_sdf(px, py, inner, inner_radii)).clamp(0.0, 1.0);
                    if let Some(color) = background {
                        self.blend(x, y, color, inner_coverage);
                    }
                    self.blend(x, y, border, coverage * (1.0 - inner_coverage));
                } else if let Some(color) = background {
                    self.blend(x, y, color, coverage);
                }
            }
        }
    }

    fn shadow(&mut self, shadow: &gpui::Shadow) {
        let bounds = bounds_array(shadow.bounds, |value| value.0);
        let element = bounds_array(shadow.element_bounds, |value| value.0);
        let radii = radii_array(shadow.element_corner_radii);
        let blur = shadow.blur_radius.0.max(0.0);
        let Some((x0, y0, x1, y1)) = self.span(bounds, shadow.content_mask, 0.0) else {
            return;
        };
        let color = scene_rgba(shadow.color);
        if color[3] <= 0.0 {
            return;
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let sdf = rounded_rect_sdf(px, py, element, radii);
                // SDF falloff standing in for the GPU blur:
                // full strength a blur radius inside the edge,
                // none a blur radius outside it. Drop shadows
                // keep only the outside part; the element
                // paints over the inside anyway, but clipping
                // here keeps translucent elements honest.
                let falloff = (0.5 - sdf / (2.0 * blur + 1.0)).clamp(0.0, 1.0);
                let coverage = if shadow.inset == 0 {
                    falloff * (sdf > 0.0) as u8 as f32
                } else {
                    falloff * (sdf < 0.0) as u8 as f32
                };
                self.blend(x, y, color, coverage);
            }
        }
    }

    fn path(&mut self, path: &gpui::Path<gpui::ScaledPixels>, stats: &mut SceneStats) {
        let Some(color) = background_rgba(path.color, stats) else {
            return;
        };
        if color[3] <= 0.0 {
            return;
        }
        for triangle in path.vertices.as_chunks::<3>().0 {
            let points = [
                [triangle[0].xy_position.x.0, triangle[0].xy_position.y.0],
                [triangle[1].xy_position.x.0, triangle[1].xy_position.y.0],
                [triangle[2].xy_position.x.0, triangle[2].xy_position.y.0],
            ];
            let bounds = [
                points.iter().map(|point| point[0]).fold(f32::INFINITY, f32::min),
                points.iter().map(|point| point[1]).fold(f32::INFINITY, f32::min),
                0.0,
                0.0,
            ];
            let max_x = points.iter().map(|point| point[0]).fold(f32::NEG_INFINITY, f32::max);
            let max_y = points.iter().map(|point| point[1]).fold(f32::NEG_INFINITY, f32::max);
            let bounds = [bounds[0], bounds[1], max_x - bounds[0], max_y - bounds[1]];
            let Some((x0, y0, x1, y1)) = self.span(bounds, path.content_mask, 1.0) else {
                continue;
            };
            let area = edge(points[0], points[1], points[2]);
            if area.abs() < f32::EPSILON {
                continue;
            }
            let curve = triangle.iter().any(|vertex| vertex.st_position.y != 1.0);
            for y in y0..y1 {
                for x in x0..x1 {
                    let point = [x as f32 + 0.5, y as f32 + 0.5];
                    let weights = [
                        edge(points[1], points[2], point) / area,
                        edge(points[2], points[0], point) / area,
                        edge(points[0], points[1], point) / area,
                    ];
                    if weights.iter().any(|weight| *weight < -0.05) {
                        continue;
                    }
                    // Antialiasing from the closest edge
                    // distance, the CPU analogue of the GPU
                    // derivative-based coverage.
                    let distance = (0..3)
                        .map(|index| {
                            let a = points[index];
                            let b = points[(index + 1) % 3];
                            let length = (b[0] - a[0]).hypot(b[1] - a[1]).max(f32::EPSILON);
                            edge(a, b, point).abs() / length
                                * if weights[(index + 2) % 3] >= 0.0 { 1.0 } else { -1.0 }
                        })
                        .fold(f32::INFINITY, f32::min);
                    let mut coverage = (0.5 + distance).clamp(0.0, 1.0);
                    if curve {
                        // Quadratic curve triangles carry the
                        // implicit curve in st space: inside
                        // where st.y exceeds st.x squared.
                        let st = [
                            weights[0] * triangle[0].st_position.x
                                + weights[1] * triangle[1].st_position.x
                                + weights[2] * triangle[2].st_position.x,
                            weights[0] * triangle[0].st_position.y
                                + weights[1] * triangle[1].st_position.y
                                + weights[2] * triangle[2].st_position.y,
                        ];
                        coverage *= ((st[1] - st[0] * st[0]) * 8.0 + 0.5).clamp(0.0, 1.0);
                    }
                    self.blend(x, y, color, coverage);
                }
            }
        }
    }

    fn underline(&mut self, underline: &gpui::Underline) {
        let bounds = bounds_array(underline.bounds, |value| value.0);
        let Some((x0, y0, x1, y1)) = self.span(bounds, underline.content_mask, 0.0) else {
            return;
        };
        let color = scene_rgba(underline.color);
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, color, 1.0);
            }
        }
    }

    fn monochrome_sprite(
        &mut self,
        sprite: &gpui::MonochromeSprite,
        atlas: &CpuAtlas,
        stats: &mut SceneStats,
    ) {
        let bounds = bounds_array(sprite.bounds, |value| value.0);
        let Some((x0, y0, x1, y1)) = self.span(bounds, sprite.content_mask, 0.0) else {
            return;
        };
        let color = scene_rgba(sprite.color);
        // The tile lookup clones its bytes once per sprite;
        // glyph tiles are a few hundred bytes, so this stays
        // cheap next to the per-pixel work.
        let Some((tile_width, tile_height, bytes)) = atlas.tile(sprite.tile.tile_id) else {
            stats.missing_tiles = stats.missing_tiles.saturating_add(1);
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let Some(alpha) =
                    texel(&bytes, tile_width, tile_height, bounds, x, y).map(|index| bytes[index])
                else {
                    continue;
                };
                self.blend(x, y, color, f32::from(alpha) / 255.0);
            }
        }
    }

    fn subpixel_sprite(
        &mut self,
        sprite: &gpui::SubpixelSprite,
        atlas: &CpuAtlas,
        stats: &mut SceneStats,
    ) {
        let bounds = bounds_array(sprite.bounds, |value| value.0);
        let Some((x0, y0, x1, y1)) = self.span(bounds, sprite.content_mask, 0.0) else {
            return;
        };
        let color = scene_rgba(sprite.color);
        let Some((tile_width, tile_height, bytes)) = atlas.tile(sprite.tile.tile_id) else {
            stats.missing_tiles = stats.missing_tiles.saturating_add(1);
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let Some(index) = texel(&bytes, tile_width, tile_height, bounds, x, y) else {
                    continue;
                };
                let Some(bgra) = bytes.get(index * 4..index * 4 + 4) else {
                    continue;
                };
                // Per-channel coverage from the BGRA tile.
                let coverage = [
                    f32::from(bgra[2]) / 255.0,
                    f32::from(bgra[1]) / 255.0,
                    f32::from(bgra[0]) / 255.0,
                ];
                self.blend_subpixel(x, y, color, coverage);
            }
        }
    }

    fn polychrome_sprite(
        &mut self,
        sprite: &gpui::PolychromeSprite,
        atlas: &CpuAtlas,
        stats: &mut SceneStats,
    ) {
        let bounds = bounds_array(sprite.bounds, |value| value.0);
        let radii = radii_array(sprite.corner_radii);
        let Some((x0, y0, x1, y1)) = self.span(bounds, sprite.content_mask, 0.0) else {
            return;
        };
        let Some((tile_width, tile_height, bytes)) = atlas.tile(sprite.tile.tile_id) else {
            stats.missing_tiles = stats.missing_tiles.saturating_add(1);
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let coverage = (0.5
                    - rounded_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, bounds, radii))
                .clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                let Some(index) = texel(&bytes, tile_width, tile_height, bounds, x, y) else {
                    continue;
                };
                let Some(bgra) = bytes.get(index * 4..index * 4 + 4) else {
                    continue;
                };
                let mut color = [
                    f32::from(bgra[2]) / 255.0,
                    f32::from(bgra[1]) / 255.0,
                    f32::from(bgra[0]) / 255.0,
                    f32::from(bgra[3]) / 255.0 * sprite.opacity,
                ];
                if sprite.grayscale != gpui::PaddedBool32::default() {
                    let gray = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
                    color[0] = gray;
                    color[1] = gray;
                    color[2] = gray;
                }
                self.blend(x, y, color, coverage);
            }
        }
    }
}

/// Texel index for a destination pixel, or `None` when the
/// tile is empty. Bounds map linearly onto the tile.
fn texel(
    bytes: &[u8],
    tile_width: u32,
    tile_height: u32,
    bounds: [f32; 4],
    x: u32,
    y: u32,
) -> Option<usize> {
    // A stray non-finite bound rests empty instead of
    // sampling the edge texel: NaN would survive the
    // clamp and cast to zero, an infinite size would
    // pin every pixel to the first row and column.
    if tile_width == 0
        || tile_height == 0
        || !bounds.iter().all(|value| value.is_finite())
        || bounds[2] <= 0.0
        || bounds[3] <= 0.0
    {
        return None;
    }
    let u = ((x as f32 + 0.5 - bounds[0]) / bounds[2] * tile_width as f32)
        .floor()
        .clamp(0.0, (tile_width - 1) as f32) as u32;
    let v = ((y as f32 + 0.5 - bounds[1]) / bounds[3] * tile_height as f32)
        .floor()
        .clamp(0.0, (tile_height - 1) as f32) as u32;
    // Wide index math: a tile claiming huge edges
    // beside short bytes overflowed the u32 product
    // before the length check could rest it empty.
    let index = v as usize * tile_width as usize + u as usize;
    (index < bytes.len()).then_some(index)
}

fn edge(a: [f32; 2], b: [f32; 2], point: [f32; 2]) -> f32 {
    (point[0] - a[0]) * (b[1] - a[1]) - (point[1] - a[1]) * (b[0] - a[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size, Bounds as GpuiBounds, Pixels, Point};

    fn device_size(width: i32, height: i32) -> Size<DevicePixels> {
        size(DevicePixels(width), DevicePixels(height))
    }

    #[test]
    fn empty_scene_rasterizes_transparent_at_the_asked_size() {
        let renderer = CpuHeadlessRenderer::new();
        let image = renderer.rasterize(&Scene::default(), device_size(8, 4));
        assert_eq!(image.dimensions(), (8, 4));
        assert!(image.pixels().all(|pixel| pixel.0 == [0, 0, 0, 0]));
        assert_eq!(renderer.stats_handle().lock().unwrap().total(), 0);
    }

    #[test]
    fn atlas_deduplicates_by_key_and_removes() {
        let atlas = CpuAtlas::new();
        let key = AtlasKey::Svg(gpui::RenderSvgParams {
            path: "icon.svg".into(),
            size: size(DevicePixels(2), DevicePixels(2)),
        });
        let mut build = || {
            Ok(Some((
                size(DevicePixels(2), DevicePixels(2)),
                Cow::Borrowed(&[255_u8, 0, 0, 255][..]),
            )))
        };
        let first = atlas.get_or_insert_with(&key, &mut build).unwrap().expect("tile");
        let second = atlas.get_or_insert_with(&key, &mut build).unwrap().expect("tile");
        assert_eq!(first.tile_id, second.tile_id);
        atlas.remove(&key);
        assert!(atlas.tile(first.tile_id).is_none());
    }

    #[test]
    fn rounded_rect_sdf_is_negative_inside_and_positive_outside() {
        let bounds = [0.0, 0.0, 100.0, 50.0];
        assert!(rounded_rect_sdf(50.0, 25.0, bounds, [0.0; 4]) < 0.0);
        assert!(rounded_rect_sdf(150.0, 25.0, bounds, [0.0; 4]) > 0.0);
        // A fully rounded corner cuts the corner pixel away.
        assert!(rounded_rect_sdf(1.0, 1.0, bounds, [25.0; 4]) > 0.0);
        assert!(rounded_rect_sdf(50.0, 25.0, bounds, [25.0; 4]) < 0.0);
    }

    #[test]
    fn bounds_array_reads_origin_and_size() {
        let bounds =
            GpuiBounds { origin: Point { x: px(1.0), y: px(2.0) }, size: size(px(3.0), px(4.0)) };
        let read = |value: Pixels| f32::from(value);
        assert_eq!(bounds_array(bounds, read), [1.0, 2.0, 3.0, 4.0]);
    }

    fn content_mask(width: f32, height: f32) -> ContentMask<gpui::ScaledPixels> {
        ContentMask {
            bounds: Bounds {
                origin: Point { x: gpui::ScaledPixels(0.0), y: gpui::ScaledPixels(0.0) },
                size: size(gpui::ScaledPixels(width), gpui::ScaledPixels(height)),
            },
        }
    }

    #[test]
    fn span_rests_empty_on_non_finite_bounds_or_mask() {
        let canvas = Canvas::new(200, 200);
        assert_eq!(
            canvas.span([10.0, 10.0, 50.0, 50.0], content_mask(200.0, 200.0), 0.0),
            Some((10, 10, 60, 60))
        );
        // A negative origin still clips to the canvas.
        assert_eq!(
            canvas.span([-20.0, -20.0, 50.0, 50.0], content_mask(200.0, 200.0), 0.0),
            Some((0, 0, 30, 30))
        );
        assert_eq!(
            canvas.span([f32::NAN, 0.0, 50.0, 50.0], content_mask(200.0, 200.0), 0.0),
            None
        );
        assert_eq!(canvas.span([0.0, 0.0, f32::INFINITY, 50.0], content_mask(200.0, 200.0), 0.0), None);
        assert_eq!(canvas.span([0.0, 0.0, 50.0, 50.0], content_mask(f32::NAN, 200.0), 0.0), None);
        assert_eq!(canvas.span([0.0, 0.0, 50.0, 50.0], content_mask(200.0, 200.0), f32::NAN), None);
    }

    #[test]
    fn blend_rests_unpainted_on_non_finite_alpha_or_channel() {
        let mut canvas = Canvas::new(1, 1);
        canvas.blend(0, 0, [1.0, 0.0, 0.0, 1.0], 1.0);
        assert_eq!(canvas.pixels[0], [1.0, 0.0, 0.0, 1.0]);
        // A NaN or infinite alpha, coverage or channel
        // leaves the painted pixel standing instead of
        // poisoning it for every later blend.
        canvas.blend(0, 0, [0.0, 1.0, 0.0, f32::NAN], 1.0);
        canvas.blend(0, 0, [0.0, 1.0, 0.0, 1.0], f32::NAN);
        canvas.blend(0, 0, [0.0, 1.0, 0.0, f32::INFINITY], 1.0);
        canvas.blend(0, 0, [0.0, 1.0, 0.0, 1.0], f32::INFINITY);
        canvas.blend(0, 0, [f32::NAN, 1.0, 0.0, 1.0], 1.0);
        canvas.blend(0, 0, [0.0, f32::INFINITY, 0.0, 1.0], 1.0);
        assert_eq!(canvas.pixels[0], [1.0, 0.0, 0.0, 1.0]);
        // A later finite blend still lands.
        canvas.blend(0, 0, [0.0, 1.0, 0.0, 1.0], 1.0);
        assert_eq!(canvas.pixels[0], [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn blend_subpixel_rests_unpainted_on_non_finite_alpha_or_channel() {
        let mut canvas = Canvas::new(1, 1);
        canvas.blend_subpixel(0, 0, [1.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
        assert_eq!(canvas.pixels[0], [1.0, 0.0, 0.0, 1.0]);
        // A NaN or infinite alpha, channel or
        // coverage leaves the painted pixel standing
        // instead of poisoning it for every later
        // blend.
        canvas.blend_subpixel(0, 0, [0.0, 1.0, 0.0, f32::NAN], [1.0, 1.0, 1.0]);
        canvas.blend_subpixel(0, 0, [0.0, 1.0, 0.0, f32::INFINITY], [1.0, 1.0, 1.0]);
        canvas.blend_subpixel(0, 0, [f32::NAN, 1.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
        canvas.blend_subpixel(0, 0, [0.0, f32::INFINITY, 0.0, 1.0], [1.0, 1.0, 1.0]);
        canvas.blend_subpixel(0, 0, [0.0, 1.0, 0.0, 1.0], [f32::NAN, 1.0, 1.0]);
        canvas.blend_subpixel(0, 0, [0.0, 1.0, 0.0, 1.0], [1.0, f32::INFINITY, 1.0]);
        assert_eq!(canvas.pixels[0], [1.0, 0.0, 0.0, 1.0]);
        // A later finite blend still lands, per
        // channel: green coverage alone paints
        // green and leaves the red standing.
        canvas.blend_subpixel(0, 0, [0.0, 1.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        assert_eq!(canvas.pixels[0], [1.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn texel_rests_empty_on_non_finite_bounds_and_huge_tiles() {
        assert_eq!(texel(&[7], 1, 1, [0.0, 0.0, 10.0, 10.0], 0, 0), Some(0));
        assert_eq!(texel(&[7], 1, 1, [f32::NAN, 0.0, 10.0, 10.0], 0, 0), None);
        assert_eq!(texel(&[7], 1, 1, [0.0, 0.0, f32::INFINITY, 10.0], 0, 0), None);
        assert_eq!(texel(&[7], 1, 1, [0.0, 0.0, -10.0, 10.0], 0, 0), None);
        // Huge claimed edges beside short bytes rest
        // empty instead of overflowing the index.
        assert_eq!(texel(&[7], u32::MAX, u32::MAX, [0.0, 0.0, 1.0, 1.0], 0, 0), None);
    }
}

// ---------------------------------------------------------------------------
// Pixel statistics
// ---------------------------------------------------------------------------

/// What a captured PNG actually contains, measured from the
/// pixels. This is the guard against the old failure mode
/// (a black Xvfb frame reported as a screenshot): a parity
/// shot must show many colors, almost no pure black unless
/// the surface is black, and full opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelStats {
    pub width: u32,
    pub height: u32,
    pub unique_colors: usize,
    pub mean_rgb: [f64; 3],
    /// Fraction of pixels that are pure black, 0.0..=1.0.
    pub black_fraction: f64,
    /// Fraction of pixels with alpha below 255.
    pub translucent_fraction: f64,
}

#[must_use]
pub fn pixel_stats(image: &RgbaImage) -> PixelStats {
    let (width, height) = image.dimensions();
    let total = f64::from(width) * f64::from(height);
    let mut colors = std::collections::HashSet::new();
    let mut sums = [0_f64; 3];
    let mut black = 0_u64;
    let mut translucent = 0_u64;
    for pixel in image.pixels() {
        let [r, g, b, a] = pixel.0;
        colors.insert(u32::from_be_bytes([r, g, b, a]));
        sums[0] += f64::from(r);
        sums[1] += f64::from(g);
        sums[2] += f64::from(b);
        black = black.saturating_add(u64::from(r == 0 && g == 0 && b == 0));
        translucent = translucent.saturating_add(u64::from(a < 255));
    }
    let fraction = |count: u64| if total > 0.0 { count as f64 / total } else { 0.0 };
    PixelStats {
        width,
        height,
        unique_colors: colors.len(),
        mean_rgb: [sums[0] / total.max(1.0), sums[1] / total.max(1.0), sums[2] / total.max(1.0)],
        black_fraction: fraction(black),
        translucent_fraction: fraction(translucent),
    }
}

impl PixelStats {
    /// A capture worth calling evidence: real size, a real
    /// palette, not a black or transparent frame.
    #[must_use]
    pub fn looks_painted(self) -> bool {
        self.width > 0
            && self.height > 0
            && self.unique_colors >= 16
            && self.black_fraction < 0.99
            && self.translucent_fraction < 0.01
    }

    #[must_use]
    pub fn summary(self) -> String {
        format!(
            "{}x{} colors={} mean_rgb=({:.1},{:.1},{:.1}) black={:.4} translucent={:.4}",
            self.width,
            self.height,
            self.unique_colors,
            self.mean_rgb[0],
            self.mean_rgb[1],
            self.mean_rgb[2],
            self.black_fraction,
            self.translucent_fraction,
        )
    }
}

// ---------------------------------------------------------------------------
// Capture driver (Linux, feature headless-shots)
// ---------------------------------------------------------------------------

/// One finished shot: where the PNG landed, how big the file
/// is, and the scene and pixel measurements that prove it
/// painted.
#[cfg(all(feature = "headless-shots", target_os = "linux"))]
#[derive(Debug, Clone)]
pub struct ShotReport {
    pub name: String,
    pub path: std::path::PathBuf,
    pub file_bytes: u64,
    pub scene: SceneStats,
    pub pixels: PixelStats,
    /// Wall time to build the entity, lay out and paint the
    /// scene into the headless renderer, before rasterizing
    /// pixels. This is the CPU scene-build cost a GPU frame
    /// would start from, not a GPU frame time.
    pub scene_build: std::time::Duration,
    /// Wall time to rasterize the captured scene on the CPU
    /// and encode the PNG.
    pub raster: std::time::Duration,
}

#[cfg(all(feature = "headless-shots", target_os = "linux"))]
impl ShotReport {
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "{} {} bytes={} scene_build_ms={:.3} raster_ms={:.3} scene[{}] pixels[{}]",
            self.name,
            self.path.display(),
            self.file_bytes,
            self.scene_build.as_secs_f64() * 1000.0,
            self.raster.as_secs_f64() * 1000.0,
            self.scene.summary(),
            self.pixels.summary(),
        )
    }
}

#[cfg(all(feature = "headless-shots", target_os = "linux"))]
mod driver {
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use gpui::{
        deferred, div, prelude::*, px, size, App, Context, Entity, HeadlessAppContext, ListState,
        Render, Window,
    };

    use super::{pixel_stats, CpuAtlas, CpuHeadlessRenderer, SceneStats, ShotReport};
    use crate::business::{self, BusinessAction, BusinessState};
    use crate::calls::{self, CallsAction, CallsState};
    use crate::channels::{self, ChannelsAction, ChannelsState};
    use crate::chat_list::{self, ChatListAction, ChatListState};
    use crate::communities::{self, CommunitiesAction, CommunitiesState};
    use crate::composer_view::ComposerView;
    use crate::connect::{self, ConnectAction, ConnectStrings};
    use crate::conversation::{self, Conversation, ConversationAction, ConversationRow};
    use crate::i18n::Locale;
    use crate::info_dock::{self, InfoAction};
    use crate::media::{self, MediaAction};
    use crate::model::{ChatKind, DemoModel, MessageKind, Sender};
    use crate::new_chat::{self, NewChatAction, NewChatState};
    use crate::photo_editor::{self, EditorAction};
    use crate::platform::{BugLog, ConnectState, IssueFilter, UpdatePhase, UpdateState};
    use crate::primitives;
    use crate::search::{self, SearchAction, SearchState};
    use crate::settings_deep::{
        self, ProfileEditorState, SettingsAction, SettingsDeepProps, SettingsDeepState,
        SettingsPage,
    };
    use crate::shell;
    use crate::status::{self, AudienceRecord, FeedLoad, StatusAction, StatusProps, StatusState};
    use crate::theme::{Scheme, Theme};

    /// One staged fixture entry naming its item in place,
    /// the shape `render_staged` reads through `AsRef`.
    struct StagedFixtureEntry {
        item: media::StagedItem,
    }

    impl AsRef<media::StagedItem> for StagedFixtureEntry {
        fn as_ref(&self) -> &media::StagedItem {
            &self.item
        }
    }

    /// Every surface the driver composes from public module
    /// renders over the deterministic demo model, in one
    /// scheme. The shell itself only exposes its default
    /// (dark) scheme through its public API, so light and
    /// dark pairs come from these compositions and the shell
    /// shots stand as the dark desktop and mobile framing.
    /// Panel surfaces paint at the native fixed 440 pt list
    /// width (the info drawer at its own 408 pt), wide
    /// surfaces at the desktop conversation width, and the
    /// connect screen and drawer-push composition at the
    /// full 1440 pt desktop framing, all 900 pt tall.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ShotKind {
        ChatList,
        Conversation,
        RichText,
        LatexMath,
        AlbumLink,
        Settings,
        SettingsPrivacy,
        SettingsChats,
        SettingsNotifications,
        Status,
        Channels,
        Communities,
        Calls,
        CallStage,
        CallGroup,
        NewChat,
        Search,
        MediaGallery,
        MediaViewer,
        Business,
        Connect,
        ConnectCode,
        ConnectPasskey,
        ConnectAccounts,
        CrashDialog,
        InfoDock,
        InfoDockMedia,
        DrawerPush,
        ComposerEmoji,
        ComposerAttach,
        SettingsStorage,
        ShortcutsDialog,
        SettingsHelp,
        ThemeDialog,
        SettingsAppLock,
        SettingsAdvanced,
        InfoDockGroup,
        Primitives,
        AccountSwitcher,
        UpdateDialog,
        Location,
        PhotoEditor,
        PhotoEditorNarrow,
        AboutDialog,
        BugCenter,
        StatusViewer,
        StatusComposer,
        ChannelView,
        ChannelInfo,
        CommunityHome,
        CommunityCreate,
        CallDialpad,
        Starred,
        Labels,
        Blocked,
        Archived,
        SettingsProfile,
        SettingsWallpaper,
        SettingsCustomTheme,
        SettingsAppearance,
        SettingsAppIcon,
        SettingsAccount,
        LockDial,
        StagedTray,
        PickerPoll,
        PickerEvent,
        VideoTransport,
        VoiceRich,
        InfoDockStarred,
        BusinessCatalog,
        ChannelAdmin,
        CallLinkCreate,
        CallLinkJoin,
        CallLinkSend,
        BusinessProduct,
        BusinessCart,
        BusinessOrders,
        BusinessQuick,
        BusinessLabels,
        BusinessPayments,
        BusinessProfile,
        BusinessHours,
        InfoDockMediaLinks,
        InfoDockMediaDocs,
        InfoDockNotifications,
        InfoDockDisappearing,
        InfoDockEncryption,
        InfoDockChatLock,
        InfoDockGroupSettings,
        InfoDockGroupInvite,
        InfoDockAddParticipants,
        InfoDockGroupRequests,
        InfoDockGroupReported,
        ToastStates,
        PickerEmoji,
        PickerSticker,
        PickerGif,
        PickerContacts,
        PickerForward,
        PickerCamera,
    }

    impl ShotKind {
        const ALL: [(Self, &'static str, f32); 97] = [
            (Self::ChatList, "chat-list", 440.0),
            (Self::Conversation, "conversation", 1000.0),
            (Self::RichText, "rich-text", 1000.0),
            (Self::LatexMath, "latex-math", 1000.0),
            (Self::AlbumLink, "album-link", 1000.0),
            (Self::Settings, "settings", 440.0),
            (Self::SettingsPrivacy, "settings-privacy", 440.0),
            (Self::SettingsChats, "settings-chats", 440.0),
            (Self::SettingsNotifications, "settings-notifications", 440.0),
            (Self::Status, "status", 440.0),
            (Self::Channels, "channels", 440.0),
            (Self::Communities, "communities", 440.0),
            (Self::Calls, "calls", 440.0),
            (Self::CallStage, "call-stage", 1000.0),
            (Self::CallGroup, "call-group", 1000.0),
            (Self::NewChat, "new-chat", 440.0),
            (Self::Search, "search", 440.0),
            (Self::MediaGallery, "media-gallery", 440.0),
            (Self::MediaViewer, "media-viewer", 1000.0),
            (Self::Business, "business", 440.0),
            (Self::Connect, "connect", 1440.0),
            (Self::ConnectCode, "connect-code", 1440.0),
            (Self::ConnectPasskey, "connect-passkey", 1440.0),
            (Self::ConnectAccounts, "connect-accounts", 1440.0),
            (Self::CrashDialog, "crash-dialog", 1000.0),
            (Self::InfoDock, "info-dock", info_dock::WIDTH),
            (Self::InfoDockMedia, "info-dock-media", info_dock::WIDTH),
            (Self::DrawerPush, "drawer-push", 1440.0),
            (Self::ComposerEmoji, "composer-emoji", 1000.0),
            (Self::ComposerAttach, "composer-attach", 1000.0),
            (Self::SettingsStorage, "settings-storage", 440.0),
            (Self::ShortcutsDialog, "shortcuts-dialog", 1000.0),
            (Self::SettingsHelp, "settings-help", 440.0),
            (Self::ThemeDialog, "theme-dialog", 1000.0),
            (Self::SettingsAppLock, "settings-app-lock", 440.0),
            (Self::SettingsAdvanced, "settings-advanced", 440.0),
            (Self::InfoDockGroup, "info-dock-group", info_dock::WIDTH),
            (Self::Primitives, "primitives", 440.0),
            (Self::AccountSwitcher, "account-switcher", 440.0),
            (Self::UpdateDialog, "update-dialog", 1000.0),
            (Self::Location, "location", 440.0),
            (Self::PhotoEditor, "photo-editor", 1440.0),
            (Self::PhotoEditorNarrow, "photo-editor-narrow", 320.0),
            (Self::AboutDialog, "about-dialog", 1000.0),
            (Self::BugCenter, "bug-center", 1000.0),
            (Self::StatusViewer, "status-viewer", 1000.0),
            (Self::StatusComposer, "status-composer", 1000.0),
            (Self::ChannelView, "channel-view", 1000.0),
            (Self::ChannelInfo, "channel-info", 440.0),
            (Self::CommunityHome, "community-home", 440.0),
            (Self::CommunityCreate, "community-create", 440.0),
            (Self::CallDialpad, "call-dialpad", 440.0),
            (Self::Starred, "starred", 440.0),
            (Self::Labels, "labels", 440.0),
            (Self::Blocked, "blocked", 440.0),
            (Self::Archived, "archived", 440.0),
            (Self::SettingsProfile, "settings-profile", 440.0),
            (Self::SettingsWallpaper, "settings-wallpaper", 440.0),
            (Self::SettingsCustomTheme, "settings-custom-theme", 440.0),
            (Self::LockDial, "lock-dial", 440.0),
            (Self::StagedTray, "staged-tray", 1000.0),
            (Self::PickerPoll, "picker-poll", 440.0),
            (Self::PickerEvent, "picker-event", 440.0),
            (Self::VideoTransport, "video-transport", 1000.0),
            (Self::VoiceRich, "voice-rich", 1000.0),
            (Self::InfoDockStarred, "info-dock-starred", info_dock::WIDTH),
            (Self::BusinessCatalog, "business-catalog", 440.0),
            (Self::ChannelAdmin, "channel-admin", 440.0),
            (Self::CallLinkCreate, "call-link-create", 440.0),
            (Self::CallLinkJoin, "call-link-join", 440.0),
            (Self::CallLinkSend, "call-link-send", 440.0),
            (Self::BusinessProduct, "business-product", 440.0),
            (Self::BusinessCart, "business-cart", 440.0),
            (Self::BusinessOrders, "business-orders", 440.0),
            (Self::BusinessQuick, "business-quick-replies", 440.0),
            (Self::BusinessLabels, "business-labels", 440.0),
            (Self::BusinessPayments, "business-payments", 440.0),
            (Self::BusinessProfile, "business-profile", 440.0),
            (Self::BusinessHours, "business-hours", 440.0),
            (Self::InfoDockMediaLinks, "info-dock-media-links", info_dock::WIDTH),
            (Self::InfoDockMediaDocs, "info-dock-media-docs", info_dock::WIDTH),
            (Self::InfoDockNotifications, "info-dock-notifications", info_dock::WIDTH),
            (Self::InfoDockDisappearing, "info-dock-disappearing", info_dock::WIDTH),
            (Self::InfoDockEncryption, "info-dock-encryption", info_dock::WIDTH),
            (Self::InfoDockChatLock, "info-dock-chat-lock", info_dock::WIDTH),
            (Self::InfoDockGroupSettings, "info-dock-group-settings", info_dock::WIDTH),
            (Self::InfoDockGroupInvite, "info-dock-group-invite", info_dock::WIDTH),
            (Self::InfoDockAddParticipants, "info-dock-add-participants", info_dock::WIDTH),
            (Self::InfoDockGroupRequests, "info-dock-group-requests", info_dock::WIDTH),
            (Self::InfoDockGroupReported, "info-dock-group-reported", info_dock::WIDTH),
            (Self::ToastStates, "toast-states", 440.0),
            (Self::PickerEmoji, "picker-emoji", 440.0),
            (Self::PickerSticker, "picker-sticker", 440.0),
            (Self::PickerGif, "picker-gif", 440.0),
            (Self::PickerContacts, "picker-contacts", 440.0),
            (Self::PickerForward, "picker-forward", 440.0),
            (Self::PickerCamera, "picker-camera", 440.0),
        ];

        /// The surfaces the Indonesian pass repaints at
        /// the English framing: the deep settings pages
        /// (root plus every sub-page), the connect screen,
        /// the About dialog, the bug center, the info
        /// drawer root, media sub-page and group root, and
        /// the composer emoji picker, attach menu, location
        /// picker, media gallery and media viewer.
        const fn is_id_repaint(self) -> bool {
            matches!(
                self,
                Self::Connect
                    | Self::Settings
                    | Self::SettingsPrivacy
                    | Self::SettingsChats
                    | Self::SettingsNotifications
                    | Self::SettingsStorage
                    | Self::ShortcutsDialog
                    | Self::SettingsHelp
                    | Self::ThemeDialog
                    | Self::SettingsAppLock
                    | Self::SettingsAdvanced
                    | Self::AboutDialog
                    | Self::BugCenter
                    | Self::InfoDock
                    | Self::InfoDockMedia
                    | Self::InfoDockGroup
                    | Self::ComposerEmoji
                    | Self::ComposerAttach
                    | Self::Location
                    | Self::MediaGallery
                    | Self::MediaViewer
                    | Self::StatusViewer
                    | Self::StatusComposer
                    | Self::ChannelInfo
                    | Self::CommunityHome
                    | Self::CommunityCreate
                    | Self::Starred
                    | Self::Labels
                    | Self::Blocked
                    | Self::Archived
                    | Self::SettingsProfile
                    | Self::SettingsWallpaper
                    | Self::SettingsCustomTheme
                    | Self::SettingsAppearance
                    | Self::SettingsAppIcon
                    | Self::ChannelAdmin
                    | Self::CallLinkCreate
                    | Self::CallLinkJoin
                    | Self::CallLinkSend
                    | Self::InfoDockMediaLinks
                    | Self::InfoDockMediaDocs
                    | Self::InfoDockNotifications
                    | Self::InfoDockDisappearing
                    | Self::InfoDockEncryption
                    | Self::InfoDockChatLock
                    | Self::InfoDockGroupSettings
                    | Self::InfoDockGroupInvite
                    | Self::InfoDockAddParticipants
                    | Self::InfoDockGroupRequests
                    | Self::InfoDockGroupReported
            )
        }
    }

    /// One chat row's profile photo as the image source
    /// the surface props carry, the same mapping the
    /// shell applies: model bytes through the avatar
    /// facade's sniffing, `None` while no photo stands.
    fn chat_photo_source(chat: &crate::model::Chat) -> Option<gpui::ImageSource> {
        chat.photo.as_deref().and_then(crate::avatar::photo_source)
    }

    /// Demo-clock minutes as the unix seconds the deep
    /// modules take, the same mapping the shell uses.
    fn demo_unix(minutes: i64) -> i64 {
        minutes * 60
    }

    fn time_label(model: &DemoModel, minutes: i64) -> String {
        let now = model.now_minutes();
        if minutes.div_euclid(24 * 60) == now.div_euclid(24 * 60) {
            crate::model::format_clock(minutes)
        } else {
            crate::model::format_day_label(minutes, now)
        }
    }

    fn hit_kind(message: &crate::model::Message) -> search::HitKind {
        match message.kind {
            MessageKind::Image => search::HitKind::Photo,
            MessageKind::Sticker => search::HitKind::Sticker,
            MessageKind::Video if message.gif_playback => search::HitKind::Gif,
            MessageKind::Video => search::HitKind::Video,
            MessageKind::Voice => search::HitKind::Voice,
        MessageKind::Audio => search::HitKind::Audio,
            MessageKind::Document => search::HitKind::Document,
            MessageKind::Location => search::HitKind::Location,
            MessageKind::Poll => search::HitKind::Poll,
            MessageKind::Event => search::HitKind::Event,
            MessageKind::Contact => search::HitKind::Contact,
            MessageKind::Product => search::HitKind::Product,
            MessageKind::Unsupported => search::HitKind::Text,
            MessageKind::Text if message.body.contains("http") => search::HitKind::Link,
            MessageKind::Text
            | MessageKind::Order
            | MessageKind::Buttons
            | MessageKind::ListMsg
            | MessageKind::Carousel
            | MessageKind::Unavailable
            | MessageKind::Notice
            | MessageKind::System => search::HitKind::Text,
        }
    }

    fn sender_label(chat: &crate::model::Chat, message: &crate::model::Message) -> Option<String> {
        match &message.sender {
            Sender::Me => Some("You".to_owned()),
            Sender::Other(name) if chat.is_group() => Some(name.clone()),
            Sender::Other(_) => None,
        }
    }

    fn starred_items(model: &DemoModel) -> Vec<search::StarredItem> {
        let mut items = Vec::new();
        for chat in model.chats() {
            for message in model.messages_for(chat.id) {
                if message.starred {
                    items.push(search::StarredItem {
                        chat_id: chat.id,
                        message_id: message.id,
                        chat_name: chat.name.clone(),
                        sender_label: sender_label(chat, message),
                        body: message.preview(),
                        date_label: crate::model::format_day_label(
                            message.sent_at,
                            model.now_minutes(),
                        ),
                        kind: hit_kind(message),
                        outgoing: message.is_outgoing(),
                    });
                }
            }
        }
        items
    }

    /// The emoji set the shell offers its picker: the
    /// full categorized catalog behind a fixture recent
    /// book, so the picker shot paints Recent the way a
    /// used picker stands.
    fn emoji_entries(_locale: Locale) -> Vec<media::EmojiEntry> {
        media::emoji_catalog(&[
            "\u{1f600}".to_owned(),
            "\u{1f602}".to_owned(),
            "\u{1f44d}".to_owned(),
            "\u{1f525}".to_owned(),
            "\u{2764}\u{fe0f}".to_owned(),
            "\u{1f389}".to_owned(),
            "\u{1f440}".to_owned(),
            "\u{1f64f}".to_owned(),
        ])
    }

    /// One frame decoded from the video crate's synthetic
    /// call fixture stream through the raw session the live
    /// stage uses, as the image source the stage paints.
    /// Shot evidence only: the fixture never paints in the
    /// running app.
    fn decoded_call_frame() -> gpui::ImageSource {
        const FIXTURE: &[u8] = include_bytes!("../../video/src/testdata/call-au-fixture.h264");
        let len = u32::from_le_bytes([FIXTURE[0], FIXTURE[1], FIXTURE[2], FIXTURE[3]]) as usize;
        let mut decoder = video::RawAuDecoder::new().expect("the decoder starts");
        let frame =
            decoder.decode_au(&FIXTURE[5..5 + len], true).expect("the fixture keyframe decodes");
        gpui::ImageSource::Render(
            crate::video_stage::frame_source(frame.width, frame.height, &frame.rgba)
                .expect("the decoded frame mints"),
        )
    }

    /// The calls state the call shots stand on: an active
    /// video call whose stage or tiles hold decoded fixture
    /// frames, so the capture proves the paint path a live
    /// remote stream takes, not an avatar placeholder.
    fn call_shot_state(kind: ShotKind) -> CallsState {
        let mut state = CallsState::new();
        if kind == ShotKind::CallDialpad {
            state.sheet = calls::Sheet::Dialpad;
            state.dial.number = "+44207".to_owned();
            return state;
        }
        // The call-link dialogs over the panel. The created
        // link is a labelled fixture URL, never a live link.
        match kind {
            ShotKind::CallLinkCreate => {
                state.sheet = calls::Sheet::LinkCreate;
                state.link_create_approval = true;
                state.link_created = Some(calls::CreatedLink {
                    url: "https://call.whatsapp.com/video/shot-fixture".to_owned(),
                    kind: calls::CallKind::Video,
                    approval: true,
                });
                return state;
            }
            ShotKind::CallLinkJoin => {
                state.sheet = calls::Sheet::LinkJoin;
                state.link_input = "https://call.whatsapp.com/video/shot-fixture".to_owned();
                return state;
            }
            ShotKind::CallLinkSend => {
                state.sheet = calls::Sheet::LinkSend { from_join: false };
                state.link_send_url = "https://call.whatsapp.com/video/shot-fixture".to_owned();
                return state;
            }
            _ => {}
        }
        if !matches!(kind, ShotKind::CallStage | ShotKind::CallGroup) {
            return state;
        }
        let group = kind == ShotKind::CallGroup;
        let mut call = calls::ActiveCall::fresh(
            "shot-call",
            "shot-peer",
            if group { "Weekend plans" } else { "Emma" },
            calls::CallKind::Video,
            calls::CallShape { outgoing: true, group, link: false },
            0,
        );
        call.phase = calls::CallPhase::Active;
        call.seconds = 65;
        call.connected = true;
        if group {
            call.participants = vec![
                calls::Participant::new("a", "Emma"),
                calls::Participant::new("b", "Ben"),
                calls::Participant::new("c", "Sofia"),
            ];
            call.apply_remote_frame(Some("a"), decoded_call_frame());
            call.apply_remote_frame(Some("b"), decoded_call_frame());
            // A sender the roster does not name yet: their
            // frame stands on the stage above the grid.
            call.apply_remote_frame(Some("walk-in"), decoded_call_frame());
        } else {
            call.camera_on = true;
            call.apply_remote_frame(None, decoded_call_frame());
            call.preview = Some(decoded_call_frame());
        }
        state.active = Some(call);
        state
    }

    /// The labelled business fixture product the catalog,
    /// product and cart shots stand on.
    fn shot_product() -> business::Product {
        business::Product {
            id: "shot-product-1".to_owned(),
            name: Some("Shot fixture item".to_owned()),
            description: Some("A labelled fixture product for capture evidence.".to_owned()),
            price_amount_1000: Some(25_000),
            sale_amount_1000: None,
            price_currency: Some("USD".to_owned()),
            availability: Some("IN_STOCK".to_owned()),
            hidden: false,
            image: None,
        }
    }

    struct ShotView {
        kind: ShotKind,
        theme: Theme,
        locale: Locale,
        model: DemoModel,
        chat_list_state: ChatListState,
        rows: Rc<Vec<ConversationRow>>,
        list_state: ListState,
        settings_state: SettingsDeepState,
        status_state: StatusState,
        audience: AudienceRecord,
        status_feed: Vec<status::StatusItem>,
        status_mine: Vec<status::StatusItem>,
        status_contacts: Vec<status::StatusContact>,
        status_emoji: Vec<status::EmojiEntry>,
        channels_state: ChannelsState,
        channel_entries: Vec<channels::ChannelEntry>,
        communities_state: CommunitiesState,
        community_rows: Vec<communities::Community>,
        calls_state: CallsState,
        call_contacts: Vec<calls::Contact>,
        call_history: Vec<calls::HistoryEntry>,
        new_chat_state: NewChatState,
        new_chat_props: new_chat::NewChatProps,
        search_state: SearchState,
        search_props: search::SearchProps,
        gallery_state: media::GalleryState,
        media_items: Vec<media::MediaItem>,
        picker_state: media::PickerState,
        emojis: Vec<media::EmojiEntry>,
        attach_state: media::AttachState,
        business_state: BusinessState,
        business_catalog: business::CatalogData,
        business_profile: business::ProfileLoad,
        business_payments: business::PaymentsAvailability,
        connect_state: ConnectState,
        phone_form: connect::PhoneForm,
        ceremony: connect::PasskeyCeremony,
        profile_editor: ProfileEditorState,
        bug_log: BugLog,
        composer: Entity<ComposerView>,
        photo_editor: photo_editor::PhotoEditor,
        settings_scroll_offset: f32,
        portrait: bool,
        window_width: f32,
        window_height: f32,
    }

    impl ShotView {
        fn new(kind: ShotKind, scheme: Scheme, cx: &mut Context<Self>) -> Self {
            Self::with_locale(kind, scheme, Locale::default(), cx)
        }

        /// The mobile portrait framing of a panel surface:
        /// the portrait ground under the 405 pt list
        /// measure, the theme the shell hands the panel
        /// in the portrait pane, so the surface paints
        /// its mobile construction instead of the 440 pt
        /// desktop panel the module shots stand in.
        fn mobile(kind: ShotKind, scheme: Scheme, cx: &mut Context<Self>) -> Self {
            let mut view = Self::new(kind, scheme, cx);
            view.theme = view.theme.portrait_ground();
            view.theme.layout.chat_list = 405.0;
            view.portrait = true;
            view
        }

        /// The mobile portrait framing in one locale:
        /// the Indonesian settings family stands at the
        /// phone framing the frozen reference frames
        /// carry, so its anatomy diffs against the same
        /// frames the English set pairs with.
        fn mobile_locale(
            kind: ShotKind,
            scheme: Scheme,
            locale: Locale,
            cx: &mut Context<Self>,
        ) -> Self {
            let mut view = Self::with_locale(kind, scheme, locale, cx);
            view.theme = view.theme.portrait_ground();
            view.theme.layout.chat_list = 405.0;
            view.portrait = true;
            view
        }

        /// The mobile settings root scrolled to the
        /// frozen scrolled frame: the collapsed name
        /// header over the mid-list rows.
        fn mobile_settings_scrolled(scheme: Scheme, cx: &mut Context<Self>) -> Self {
            let mut view = Self::mobile(ShotKind::Settings, scheme, cx);
            view.settings_scroll_offset = settings_deep::MOBILE_ROOT_SCROLLED_OFFSET;
            view
        }

        fn with_locale(
            kind: ShotKind,
            scheme: Scheme,
            locale: Locale,
            cx: &mut Context<Self>,
        ) -> Self {
            let model = DemoModel::demo();
            let rows = match model.visible_chats().first() {
                Some(chat) if kind == ShotKind::VoiceRich => {
                    // The voice and rich-kind fixture: a
                    // voice note with its waveform, a
                    // document, a location and a video
                    // tile in standing bubbles. Shot
                    // evidence only.
                    let template = model.messages_for(chat.id).first().map(|m| (*m).clone());
                    let messages: Vec<crate::model::Message> = match template {
                        Some(template) => {
                            let mut voice = template.clone();
                            voice.id = crate::model::MessageId(950);
                            voice.sender = Sender::Other("Alex".to_owned());
                            voice.kind = MessageKind::Voice;
                            voice.body = String::new();
                            voice.display_body = None;
                            voice.voice_secs = 42;
                            voice.voice_waveform = Some(std::sync::Arc::from(
                                [20u8, 45, 70, 35, 90, 55, 30, 65, 40, 25].as_slice(),
                            ));
                            let mut document = template.clone();
                            document.id = crate::model::MessageId(951);
                            document.sender = Sender::Me;
                            document.kind = MessageKind::Document;
                            document.body = "weekend-plan.pdf".to_owned();
                            document.display_body = None;
                            document.document_name = Some("weekend-plan.pdf".to_owned());
                            let mut location = template.clone();
                            location.id = crate::model::MessageId(952);
                            location.sender = Sender::Other("Alex".to_owned());
                            location.kind = MessageKind::Location;
                            location.body = "Grand City".to_owned();
                            location.display_body = None;
                            let mut video = template;
                            video.id = crate::model::MessageId(953);
                            video.sender = Sender::Me;
                            video.kind = MessageKind::Video;
                            video.body = String::new();
                            video.display_body = None;
                            video.video_secs = 48;
                            for message in [&mut voice, &mut document, &mut location, &mut video] {
                                message.deleted = false;
                                message.view_once = false;
                                message.reply_to = None;
                                message.quoted_sender = None;
                                message.quoted_body = None;
                                message.mention_spans = Vec::new();
                                message.reactions = Vec::new();
                                message.my_reaction = None;
                                message.media_bytes = None;
                                message.poll = None;
                                message.event = None;
                            }
                            vec![voice, document, location, video]
                        }
                        None => Vec::new(),
                    };
                    let refs: Vec<&crate::model::Message> = messages.iter().collect();
                    Rc::new(conversation::build_rows(chat, &refs, model.now_minutes(), None))
                }
                Some(chat) if kind == ShotKind::RichText => {
                    // The rich text fixture: every WhatsApp
                    // run in standing bubbles, links and
                    // metadata mentions beside the markers, a
                    // list, a block quote, inline monospace,
                    // and a media caption on the same path.
                    // Shot evidence only; the bodies never
                    // paint as real messages.
                    let template = model.messages_for(chat.id).first().map(|m| (*m).clone());
                    let fixtures: [(Sender, MessageKind, &str); 5] = [
                        (
                            Sender::Other("Alex".to_owned()),
                            MessageKind::Text,
                            "Hi @Alex Example, the *_gift exchange_* is _Friday_: keep it under `300k`, ~probably~ handmade counts double. A bare @alex stays plain.",
                        ),
                        (
                            Sender::Me,
                            MessageKind::Text,
                            "Guide: www.example.com/city-guide, and the list:\n* *fresh* bread that wraps under its own text when the line runs long\n- `300k` budget\n1. first step\n2. second step",
                        ),
                        (
                            Sender::Other("Alex".to_owned()),
                            MessageKind::Text,
                            "> quoted *words* from earlier\nMono ```let total = -1;``` inline, done @+6283333333333",
                        ),
                        (
                            Sender::Me,
                            MessageKind::Image,
                            "Caption with *bold*, @Alex Example and https://example.com/photo",
                        ),
                        (
                            Sender::Other("Alex".to_owned()),
                            MessageKind::Text,
                            "snake_case and 2*3*4 stay literal, mail alex@example.com",
                        ),
                    ];
                    let messages: Vec<crate::model::Message> = match template {
                        Some(template) => fixtures
                            .into_iter()
                            .enumerate()
                            .map(|(index, (sender, kind, body))| {
                                let mut message = template.clone();
                                message.id = crate::model::MessageId(900 + index as u64);
                                message.sender = sender;
                                message.kind = kind;
                                message.body = body.to_owned();
                                message.deleted = false;
                                message.view_once = false;
                                message.reply_to = None;
                                message.quoted_sender = None;
                                message.quoted_body = None;
                                message.display_body = Some(body.to_owned());
                                message.mention_spans = ["@Alex Example", "@+6283333333333"]
                                    .iter()
                                    .filter_map(|text| {
                                        body.find(text).map(|start| {
                                            crate::model::MentionSpan::new(
                                                (*text).to_owned(),
                                                start..start + text.len(),
                                            )
                                        })
                                    })
                                    .collect();
                                message.reactions = Vec::new();
                                message.my_reaction = None;
                                message.media_bytes = None;
                                message.poll = None;
                                message.event = None;
                                message.link_preview = None;
                                message.notice = None;
                                message
                            })
                            .collect(),
                        None => Vec::new(),
                    };
                    let refs: Vec<&crate::model::Message> = messages.iter().collect();
                    Rc::new(conversation::build_rows(chat, &refs, model.now_minutes(), None))
                }
                Some(_) if kind == ShotKind::LatexMath => {
                    // The Meta AI math fixture: inline and
                    // display formulas typeset in standing
                    // bubbles of the demo Meta AI chat, the
                    // currency guard and the raw-source
                    // fallback beside them. Shot evidence
                    // only; the bodies never paint as real
                    // messages.
                    let chat =
                        model.chats().iter().find(|chat| chat.meta_ai).expect("demo Meta AI chat");
                    let template = model.messages_for(chat.id).first().map(|m| (*m).clone());
                    let fixtures: [(Sender, &str); 4] = [
                        (
                            Sender::Other("Meta AI".to_owned()),
                            "Energy $E = mc^2$ and the period $T = 2\\pi\\sqrt{m/k}$ hold.",
                        ),
                        (
                            Sender::Other("Meta AI".to_owned()),
                            "The integral:\n$$\\int_0^1 x^2\\,dx = \\frac{1}{3}$$\nDone.",
                        ),
                        (Sender::Me, "It costs $5 and $10, right?"),
                        (
                            Sender::Other("Meta AI".to_owned()),
                            "A broken one $\\frac{1}$ falls back to its source.",
                        ),
                    ];
                    let messages: Vec<crate::model::Message> = match template {
                        Some(template) => fixtures
                            .into_iter()
                            .enumerate()
                            .map(|(index, (sender, body))| {
                                let mut message = template.clone();
                                message.id = crate::model::MessageId(950 + index as u64);
                                message.sender = sender;
                                message.kind = MessageKind::Text;
                                message.body = body.to_owned();
                                message.deleted = false;
                                message.view_once = false;
                                message.reply_to = None;
                                message.quoted_sender = None;
                                message.quoted_body = None;
                                message.display_body = None;
                                message.mention_spans = Vec::new();
                                message.reactions = Vec::new();
                                message.my_reaction = None;
                                message.media_bytes = None;
                                message.poll = None;
                                message.event = None;
                                message
                            })
                            .collect(),
                        None => Vec::new(),
                    };
                    let refs: Vec<&crate::model::Message> = messages.iter().collect();
                    Rc::new(conversation::build_rows(chat, &refs, model.now_minutes(), None))
                }
                Some(chat) if kind == ShotKind::AlbumLink => {
                    // The album, link embed and notice
                    // fixture: a five-item album run with
                    // its caption and overflow, an outgoing
                    // link preview card, and the official
                    // notice rows in their tones. Shot
                    // evidence only; the album items carry
                    // no bytes, so their tiles stand on
                    // the placeholder like the demo media.
                    let template = model.messages_for(chat.id).first().map(|m| (*m).clone());
                    let messages: Vec<crate::model::Message> = match template {
                        Some(template) => {
                            let base = template.sent_at;
                            let make =
                                |index: u64, sender: Sender, kind: MessageKind, body: &str| {
                                    let mut message = template.clone();
                                    message.id = crate::model::MessageId(950 + index);
                                    message.sender = sender;
                                    message.kind = kind;
                                    message.body = body.to_owned();
                                    message.display_body = None;
                                    message.mention_spans = Vec::new();
                                    message.sent_at = base + index as i64;
                                    message.deleted = false;
                                    message.view_once = false;
                                    message.reply_to = None;
                                    message.quoted_sender = None;
                                    message.quoted_body = None;
                                    message.reactions = Vec::new();
                                    message.my_reaction = None;
                                    message.media_bytes = None;
                                    message.poll = None;
                                    message.event = None;
                                    message.link_preview = None;
                                    message.notice = None;
                                    message
                                };
                            let alex = || Sender::Other("Alex".to_owned());
                            let mut album: Vec<crate::model::Message> = (0..5)
                                .map(|index| {
                                    let mut item = make(
                                        index,
                                        alex(),
                                        if index == 2 {
                                            MessageKind::Video
                                        } else {
                                            MessageKind::Image
                                        },
                                        if index == 1 { "from the trip" } else { "" },
                                    );
                                    item
                                })
                                .collect();
                            let mut link = make(
                                5,
                                Sender::Me,
                                MessageKind::Text,
                                "Read this: https://example.com/city-guide",
                            );
                            link.link_preview = Some(crate::model::LinkPreview {
                                title: "City Guide 2026".to_owned(),
                                // Deliberately past the two
                                // line budget, so the shot
                                // proves the clamp instead
                                // of a card stretched by a
                                // long description.
                                description: "The complete guide to the old town and the harbor, with every lane, market, ferry landing and lookout named in walking order for a full day on foot."
                                    .to_owned(),
                                url: "https://example.com/city-guide".to_owned(),
                                thumbnail: None,
                            });
                            album.push(link);
                            for (offset, (notice, body)) in [
                                (
                                    crate::model::NoticeKind::Business,
                                    "This chat is with a business account. Click to learn more.",
                                ),
                                (
                                    crate::model::NoticeKind::MetaAi,
                                    "Meta AI can receive and generate messages for this business.",
                                ),
                                (
                                    crate::model::NoticeKind::OneTimeCode,
                                    "This message was hidden because it may contain a one-time code. Click to learn more.",
                                ),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let mut row = make(
                                    6 + offset as u64,
                                    alex(),
                                    MessageKind::Notice,
                                    body,
                                );
                                row.notice = Some(notice);
                                album.push(row);
                            }
                            album
                        }
                        None => Vec::new(),
                    };
                    let refs: Vec<&crate::model::Message> = messages.iter().collect();
                    Rc::new(conversation::build_rows(chat, &refs, model.now_minutes(), None))
                }
                Some(chat) => {
                    let messages = model.messages_for(chat.id);
                    Rc::new(conversation::build_rows(chat, &messages, model.now_minutes(), None))
                }
                None => Rc::new(Vec::new()),
            };
            let list_state = conversation::new_list_state(rows.len());
            let settings_state = SettingsDeepState {
                page: match kind {
                    ShotKind::SettingsPrivacy => SettingsPage::Privacy,
                    ShotKind::SettingsChats => SettingsPage::Chats,
                    ShotKind::SettingsNotifications => SettingsPage::Notifications,
                    ShotKind::SettingsStorage => SettingsPage::Storage,
                    ShotKind::SettingsHelp => SettingsPage::Help,
                    ShotKind::SettingsAppLock => SettingsPage::AppLockSetup,
                    ShotKind::SettingsAdvanced => SettingsPage::Advanced,
                    ShotKind::SettingsProfile => SettingsPage::Profile,
                    ShotKind::SettingsWallpaper => SettingsPage::Wallpaper,
                    ShotKind::SettingsCustomTheme => SettingsPage::CustomTheme,
                    ShotKind::SettingsAppearance => SettingsPage::Appearance,
                    ShotKind::SettingsAppIcon => SettingsPage::AppIcon,
                    ShotKind::SettingsAccount => {
                        SettingsPage::RootDoor(settings_deep::RootDoorKind::Account)
                    }
                    _ => SettingsPage::Root,
                },
                // The chats shot stands the frozen
                // frame's demo state: enter to send
                // off and the small font step, the
                // values the mobile row set paints.
                enter_to_send: false,
                font_size: settings_deep::FontSizeChoice::Small,
                ..SettingsDeepState::default()
            };
            let direct_id = |name: &str| {
                model
                    .chats()
                    .iter()
                    .find(|chat| chat.kind == ChatKind::Direct && chat.name == name)
                    .map(|chat| chat.id)
            };
            let status_feed: Vec<status::StatusItem> = model
                .statuses()
                .iter()
                .map(|update| {
                    let author_chat = direct_id(&update.author).and_then(|id| model.chat(id));
                    let author_id = author_chat
                        .map(|chat| chat.id.0.to_string())
                        .unwrap_or_else(|| update.author.clone());
                    status::StatusItem {
                        id: update.id.0.to_string(),
                        muted: update.author_muted,
                        author_id,
                        author_name: update.author.clone(),
                        author_photo: author_chat.and_then(chat_photo_source),
                        kind: status::StatusKind::Text {
                            body: update.caption.clone(),
                            background_argb: None,
                            font: 0,
                        },
                        posted_at: demo_unix(update.posted_at),
                        viewed: update.seen,
                        viewers: Vec::new(),
                        reactions: Vec::new(),
                        my_reaction: None,
                    }
                })
                .collect();
            let status_mine: Vec<status::StatusItem> = model
                .own_statuses()
                .iter()
                .map(|update| status::StatusItem {
                    id: update.id.0.to_string(),
                    muted: update.author_muted,
                    author_id: update.author_address.clone(),
                    author_name: update.author.clone(),
                    author_photo: None,
                    kind: status::StatusKind::Text {
                        body: update.caption.clone(),
                        background_argb: None,
                        font: 0,
                    },
                    posted_at: demo_unix(update.posted_at),
                    viewed: update.seen,
                    viewers: update
                        .viewers
                        .iter()
                        .map(|viewer| status::StatusViewer {
                            name: viewer.address.clone(),
                            viewed_at: demo_unix(viewer.viewed_at),
                        })
                        .collect(),
                    reactions: update.reactions.clone(),
                    my_reaction: update.my_reaction.map(|emoji| emoji.to_string()),
                })
                .collect();
            let status_contacts = model
                .chats()
                .iter()
                .filter(|chat| chat.kind == ChatKind::Direct)
                .map(|chat| status::StatusContact {
                    id: chat.id.0.to_string(),
                    name: chat.name.clone(),
                    avatar_seed: chat.avatar_seed,
                    photo: chat_photo_source(chat),
                })
                .collect();
            let mut status_seen: Vec<String> = Vec::new();
            let status_emoji = emoji_entries(locale)
                .into_iter()
                .filter(|entry| {
                    if status_seen.contains(&entry.glyph) {
                        false
                    } else {
                        status_seen.push(entry.glyph.clone());
                        true
                    }
                })
                .map(|entry| status::EmojiEntry { glyph: entry.glyph, keywords: entry.name })
                .collect();
            let channel_entries: Vec<channels::ChannelEntry> = model
                .channels()
                .iter()
                .map(|channel| channels::ChannelEntry {
                    role: match channel.role {
                        crate::model::ChannelRole::Guest => channels::Role::Guest,
                        crate::model::ChannelRole::Follower => channels::Role::Follower,
                        crate::model::ChannelRole::Admin => channels::Role::Admin,
                        crate::model::ChannelRole::Owner => channels::Role::Owner,
                    },
                    muted: channel.muted,
                    follower_muted: channel.follower_muted,
                    favorite: channel.favorite,
                    blocked: channel.blocked,
                    archived: channel.archived,
                    id: channel.id.0.to_string(),
                    name: channel.name.clone(),
                    description: channel.description.clone(),
                    followers: channel.followers,
                    verified: channel.verified,
                    invite_code: None,
                    created_label: None,
                    unread: channel.unread_count,
                    last_post: channel.last_post.clone(),
                    last_time_label: time_label(&model, channel.last_activity),
                    photo: None,
                    category: None,
                })
                .collect();
            let candidates: Vec<communities::GroupRow> = model
                .chats()
                .iter()
                .filter(|chat| chat.is_group())
                .map(|chat| communities::GroupRow {
                    id: chat.id.0.to_string(),
                    title: chat.name.clone(),
                    preview: model.chat_preview(chat.id),
                    time: time_label(&model, chat.last_activity),
                    unread: chat.unread_count,
                    mentions: 0,
                    muted: chat.muted,
                    pinned: chat.pinned,
                    archived: chat.archived,
                    member_count: None,
                    avatar_seed: chat.avatar_seed,
                    photo: chat_photo_source(chat),
                })
                .collect();
            let community_rows: Vec<communities::Community> = model
                .communities()
                .iter()
                .map(|community| communities::Community {
                    id: community.id.0.to_string(),
                    name: community.name.clone(),
                    description: community.description.clone(),
                    avatar_seed: crate::avatar::seed_for(&community.name),
                    photo: None,
                    announcement: (!community.announcement.is_empty()).then(|| {
                        communities::GroupRow {
                            id: format!("community-{}-announcement", community.id.0),
                            title: community.name.clone(),
                            preview: Some(community.announcement.clone()),
                            time: time_label(&model, community.last_activity),
                            unread: community.unread_count,
                            mentions: 0,
                            muted: false,
                            pinned: false,
                            archived: false,
                            member_count: Some(u64::from(community.member_count)),
                            avatar_seed: crate::avatar::seed_for(&community.name),
                            photo: None,
                        }
                    }),
                    groups: candidates
                        .iter()
                        .filter(|row| {
                            row.id.parse::<u32>().is_ok_and(|raw| {
                                community.groups.contains(&crate::model::ChatId(raw))
                            })
                        })
                        .cloned()
                        .collect(),
                    other_groups: community
                        .other_groups
                        .iter()
                        .map(|group| communities::GroupRow {
                            id: group.id.0.to_string(),
                            title: group.name.clone(),
                            preview: None,
                            time: String::new(),
                            unread: 0,
                            mentions: 0,
                            muted: false,
                            pinned: false,
                            archived: false,
                            member_count: group.member_count.map(u64::from),
                            avatar_seed: crate::avatar::seed_for(&group.name),
                            photo: None,
                        })
                        .collect(),
                    members: community
                        .members
                        .iter()
                        .map(|member| communities::MemberRow {
                            address: member.address.clone(),
                            label: member.label.clone(),
                            detail: None,
                            admin: member.admin,
                            member_label: member.member_label.clone(),
                            photo: None,
                        })
                        .collect(),
                    own_admin: community.own_admin,
                    // The demo announcement has no parent
                    // chat record, so the settings section
                    // keeps its unavailable line here.
                    permissions: None,
                    invite_link: community.invite_link.clone(),
                    link_candidates: candidates
                        .iter()
                        .filter(|row| {
                            row.id.parse::<u32>().is_ok_and(|raw| {
                                community.link_candidates.contains(&crate::model::ChatId(raw))
                            })
                        })
                        .cloned()
                        .collect(),
                })
                .collect();
            let call_contacts = model
                .chats()
                .iter()
                .map(|chat| calls::Contact {
                    id: chat.id.0.to_string(),
                    name: chat.name.clone(),
                    address: None,
                    subtitle: (!chat.subtitle.is_empty()).then(|| chat.subtitle.clone()),
                    favorite: chat.favorite,
                    locked: false,
                    group: chat.is_group(),
                    channel: false,
                    avatar_seed: chat.avatar_seed,
                    avatar: chat_photo_source(chat),
                    avatar_loading: chat.photo_loading,
                })
                .collect();
            let call_history = model
                .calls()
                .iter()
                .map(|call| {
                    let peer_chat = direct_id(&call.peer).and_then(|id| model.chat(id));
                    calls::HistoryEntry {
                        id: call.id.0.to_string(),
                        group: peer_chat.is_some_and(|chat| chat.is_group()),
                        peer_id: peer_chat
                            .map(|chat| chat.id.0.to_string())
                            .unwrap_or_else(|| call.peer.clone()),
                        peer_name: Some(call.peer.clone()),
                        peer_avatar_seed: peer_chat.map_or_else(
                            || crate::avatar::seed_for(&call.peer),
                            |chat| chat.avatar_seed,
                        ),
                        address: None,
                        kind: match call.kind {
                            crate::model::CallKind::Audio => calls::CallKind::Voice,
                            crate::model::CallKind::Video => calls::CallKind::Video,
                        },
                        direction: match call.direction {
                            crate::model::CallDirection::Outgoing => calls::Direction::Outgoing,
                            crate::model::CallDirection::Incoming
                            | crate::model::CallDirection::Missed => calls::Direction::Incoming,
                        },
                        missed: call.direction == crate::model::CallDirection::Missed,
                        started_at: demo_unix(call.started_at),
                        duration_secs: call.duration_seconds.unwrap_or(0),
                    }
                })
                .collect();
            let new_chat_props = new_chat::NewChatProps {
                contacts: model
                    .chats()
                    .iter()
                    .filter(|chat| chat.kind == ChatKind::Direct)
                    .map(new_chat::Contact::from_chat)
                    .collect(),
                self_contact: None,
                is_business: false,
                countries: Vec::new(),
                broadcast_lists: Vec::new(),
                labels: Vec::new(),
                label_chats: Vec::new(),
                starred: starred_items(&model),
                blocked: Vec::new(),
                load: search::LoadState::Ready,
                session_only: false,
            };
            // A standing query with real hits in the demo
            // data, so the search shot paints results and
            // highlights instead of the empty page.
            let search_state = SearchState {
                global_query: "slic".to_owned(),
                page: match kind {
                    ShotKind::Starred => search::SearchPage::Starred,
                    ShotKind::Labels => search::SearchPage::Labels,
                    ShotKind::Blocked => search::SearchPage::Blocked,
                    ShotKind::Archived => search::SearchPage::Archived,
                    _ => search::SearchPage::Global,
                },
                ..SearchState::new()
            };
            let query = search_state.global_query.clone();
            let chat_hit = |chat: &crate::model::Chat| search::ChatHit {
                chat_id: chat.id,
                name: chat.name.clone(),
                preview: model.chat_preview(chat.id).unwrap_or_default(),
                time_label: time_label(&model, chat.last_activity),
                unread_count: chat.unread_count,
                mentioned: chat.mention_count > 0,
                pinned: chat.pinned,
                muted: chat.muted,
                archived: chat.archived,
                favorite: chat.favorite,
                group: chat.is_group(),
                avatar_seed: chat.avatar_seed,
                photo: chat.photo.clone(),
                photo_loading: chat.photo_loading,
                avatar_kind: crate::avatar::AvatarKind::for_chat(chat),
            };
            let search_props = search::SearchProps {
                chat_hits: model
                    .chats()
                    .iter()
                    .filter(|chat| {
                        chat.name.to_lowercase().contains(&query)
                            || model
                                .chat_preview(chat.id)
                                .is_some_and(|preview| preview.to_lowercase().contains(&query))
                    })
                    .map(chat_hit)
                    .collect(),
                message_hits: model
                    .search_messages(&query)
                    .iter()
                    .filter_map(|message| {
                        let chat = model.chat(message.chat_id)?;
                        Some(search::MessageHit {
                            chat_id: message.chat_id,
                            message_id: message.id,
                            chat_name: chat.name.clone(),
                            sender_label: sender_label(chat, message),
                            snippet: message.preview(),
                            date_label: crate::model::format_day_label(
                                message.sent_at,
                                model.now_minutes(),
                            ),
                            sent_day: Some(message.sent_at.div_euclid(24 * 60)),
                            kind: hit_kind(message),
                            starred: message.starred,
                            chat_archived: chat.archived,
                            chat_unread_count: chat.unread_count,
                            chat_favorite: chat.favorite,
                            chat_group: chat.is_group(),
                            avatar_seed: chat.avatar_seed,
                            photo: chat.photo.clone(),
                            photo_loading: chat.photo_loading,
                            avatar_kind: crate::avatar::AvatarKind::for_chat(chat),
                        })
                    })
                    .collect(),
                recent_chats: model
                    .chats()
                    .iter()
                    .filter(|chat| !chat.archived)
                    .take(10)
                    .map(chat_hit)
                    .collect(),
                starred: starred_items(&model),
                // Labelled shot fixtures over demo names:
                // the labels and blocked pages paint their
                // populated anatomy, never a live account.
                labels: vec![
                    crate::business::Label {
                        id: "shot-label-1".to_owned(),
                        name: "Weekend".to_owned(),
                        color: 1,
                        chat_count: 3,
                    },
                    crate::business::Label {
                        id: "shot-label-2".to_owned(),
                        name: "Study".to_owned(),
                        color: 4,
                        chat_count: 1,
                    },
                ],
                label_chats: Vec::new(),
                blocked: model
                    .chats()
                    .iter()
                    .filter(|chat| chat.kind == ChatKind::Direct)
                    .take(1)
                    .map(|chat| search::BlockedItem {
                        id: chat.id.0.to_string(),
                        name: chat.name.clone(),
                        detail: None,
                        avatar_seed: chat.avatar_seed,
                    })
                    .collect(),
                archived: model
                    .chats()
                    .iter()
                    .filter(|chat| chat.archived)
                    .map(|chat| search::ArchivedItem {
                        chat_id: chat.id,
                        name: chat.name.clone(),
                        preview: model.chat_preview(chat.id).unwrap_or_default(),
                        time_label: time_label(&model, chat.last_activity),
                        unread_count: chat.unread_count,
                        mentioned: chat.mention_count > 0,
                        muted: chat.muted,
                        pinned: chat.pinned,
                        group: chat.is_group(),
                        avatar_seed: chat.avatar_seed,
                        photo: chat.photo.clone(),
                        photo_loading: chat.photo_loading,
                        avatar_kind: crate::avatar::AvatarKind::for_chat(chat),
                    })
                    .collect(),
                keep_chats_archived: model.settings.keep_chats_archived,
                load: search::LoadState::Ready,
                session_only: false,
            };
            let mut media_items = Vec::new();
            for chat in model.chats() {
                for message in model.messages_for(chat.id) {
                    // The shell gallery mapping, same
                    // membership: deleted stands nowhere, a
                    // carried link rides beside its kind.
                    if message.deleted {
                        continue;
                    }
                    let link = (!message.view_once)
                        .then(|| info_dock::gallery_link_url(message))
                        .flatten()
                        .map(|url| media::MediaLink {
                            title: message
                                .link_preview
                                .as_ref()
                                .map(|preview| preview.title.clone())
                                .unwrap_or_default(),
                            url,
                        });
                    let Some(kind) = media::MediaKind::from_message(message, link.as_ref()) else {
                        continue;
                    };
                    let mut item = media::MediaItem::photo(
                        message.id.0,
                        match &message.sender {
                            Sender::Me => "You".to_owned(),
                            Sender::Other(name) => name.clone(),
                        },
                        crate::model::format_day_label(message.sent_at, model.now_minutes()),
                    );
                    item.chat = Some(chat.id);
                    item.chat_name = chat.name.clone();
                    item.caption = match message.kind {
                        MessageKind::Image | MessageKind::Video | MessageKind::Document => {
                            message.body.clone()
                        }
                        _ => String::new(),
                    };
                    item.kind = kind;
                    item.link = link;
                    item.starred = message.starred;
                    item.mine = matches!(message.sender, Sender::Me);
                    item.in_channel = chat.is_channel();
                    item.apply_message_media(message);
                    media_items.push((message.sent_at, item));
                }
            }
            media_items.sort_by_key(|(sent_at, _)| std::cmp::Reverse(*sent_at));
            let media_items: Vec<media::MediaItem> =
                media_items.into_iter().map(|(_, item)| item).collect();
            let mut attach_state = media::AttachState::default();
            attach_state.open_first(&[]);
            // The editor shot stands on the demo photo
            // fixture with the egui QA seed: pen tool, one
            // stroke and one text over the working image.
            let photo_editor = {
                let image = image::load_from_memory(crate::model::DEMO_PHOTO_PNG)
                    .expect("the demo photo fixture decodes");
                let mut editor =
                    photo_editor::PhotoEditor::new(1, crate::model::ChatId(1), image, Vec::new());
                editor.seed_tools_for_qa();
                if kind == ShotKind::PhotoEditorNarrow {
                    // The minimum-width framing stands on
                    // the text tool, whose controls wrap
                    // the most rows at 320 pt.
                    editor.select_tool(photo_editor::EditorTool::Text);
                    editor.text_draft = "WhatNext".to_owned();
                }
                editor
            };
            // The About dialog over the demo profile, seeded
            // the way the shell seeds it on open.
            let mut profile_editor = ProfileEditorState::default();
            profile_editor.seed(&model.settings.profile_name, &model.settings.about);
            profile_editor.open_about_dialog();
            let composer = cx.new(ComposerView::new);
            composer.update(cx, |composer, cx| {
                composer.set_scheme(scheme, cx);
                composer.set_locale(locale, cx);
                composer.set_text("Sounds good, see you on Saturday.", cx);
            });
            Self {
                kind,
                theme: Theme::for_scheme(scheme),
                locale,
                model,
                chat_list_state: ChatListState::new(),
                rows,
                list_state,
                settings_state,
                status_state: {
                    let mut state = StatusState::new();
                    match kind {
                        ShotKind::StatusViewer => {
                            state.viewer = Some(status::ViewerState {
                                mine: false,
                                author_id: status_feed.first().map(|item| item.author_id.clone()),
                                index: 0,
                                elapsed_secs: 2.0,
                                ..status::ViewerState::default()
                            });
                        }
                        ShotKind::StatusComposer => {
                            state.open_text_composer();
                            if let Some(composer) = &mut state.composer {
                                composer.draft = "Weekend plans".to_owned();
                            }
                        }
                        _ => {}
                    }
                    state
                },
                audience: AudienceRecord::default(),
                status_feed,
                status_mine,
                status_contacts,
                status_emoji,
                channels_state: {
                    let mut state = ChannelsState::default();
                    if matches!(
                        kind,
                        ShotKind::ChannelView | ShotKind::ChannelInfo | ShotKind::ChannelAdmin
                    ) {
                        state.page = match kind {
                            ShotKind::ChannelView => channels::ChannelsPage::Channel,
                            ShotKind::ChannelAdmin => channels::ChannelsPage::AdminSettings,
                            _ => channels::ChannelsPage::Info,
                        };
                        state.open_id = channel_entries.first().map(|entry| entry.id.clone());
                        if kind == ShotKind::ChannelAdmin {
                            if let Some(entry) = channel_entries.first() {
                                state.edit.name = entry.name.clone();
                                state.edit.seed_name = entry.name.clone();
                                state.edit.description = entry.description.clone();
                                state.edit.seed_description = entry.description.clone();
                                state.edit.seeded_for = Some(entry.id.clone());
                            }
                        }
                    }
                    state
                },
                channel_entries,
                communities_state: {
                    let mut state = CommunitiesState::default();
                    match kind {
                        ShotKind::CommunityHome => {
                            if let Some(community) = community_rows.first() {
                                state.page =
                                    communities::Page::Home { community_id: community.id.clone() };
                            }
                        }
                        ShotKind::CommunityCreate => state.page = communities::Page::Create,
                        _ => {}
                    }
                    state
                },
                community_rows,
                calls_state: call_shot_state(kind),
                call_contacts,
                call_history,
                new_chat_state: NewChatState::new(),
                new_chat_props,
                search_state,
                search_props,
                gallery_state: media::GalleryState::global(),
                media_items,
                picker_state: media::PickerState {
                    tab: match kind {
                        ShotKind::PickerSticker => media::PickerTab::Stickers,
                        ShotKind::PickerGif => media::PickerTab::Gifs,
                        _ => media::PickerTab::Emoji,
                    },
                    ..media::PickerState::default()
                },
                emojis: emoji_entries(locale),
                attach_state,
                business_state: {
                    // Labelled business fixtures: one product
                    // in the cart and open on its detail page,
                    // so the sub-page shots paint their rows
                    // instead of empty states alone.
                    let mut state = BusinessState {
                        page: match kind {
                            ShotKind::BusinessCatalog => business::BusinessPage::Catalog,
                            ShotKind::BusinessProduct => business::BusinessPage::ProductDetail,
                            ShotKind::BusinessCart => business::BusinessPage::Cart,
                            ShotKind::BusinessOrders => business::BusinessPage::Orders,
                            ShotKind::BusinessQuick => business::BusinessPage::QuickReplies,
                            ShotKind::BusinessLabels => business::BusinessPage::Labels,
                            ShotKind::BusinessPayments => business::BusinessPage::Payments,
                            ShotKind::BusinessProfile => business::BusinessPage::Profile,
                            ShotKind::BusinessHours => business::BusinessPage::Hours,
                            _ => business::BusinessPage::Tools,
                        },
                        ..BusinessState::default()
                    };
                    state.open_product_id = Some("shot-product-1".to_owned());
                    state
                        .cart
                        .items
                        .push(business::CartItem { product: shot_product(), quantity: 2 });
                    state.profile_draft.description = "Shot fixture business profile.".to_owned();
                    state
                },
                business_catalog: business::CatalogData {
                    products: vec![shot_product()],
                    collections: Some(Vec::new()),
                    landed: true,
                    ..business::CatalogData::default()
                },
                business_profile: business::ProfileLoad::NotBusiness,
                // The payments shot paints the state the
                // shell stands in, not fixture methods and
                // history no contract command can fetch.
                business_payments: business::PaymentsAvailability::Unavailable(
                    "Payments are not available in WhatNext yet.".to_owned(),
                ),
                connect_state: {
                    // The auth states batch 28 wired,
                    // seeded the way the wire events seed
                    // them. The pairing code is a labelled
                    // fixture: it paints the tile anatomy,
                    // never a real link.
                    let mut state = ConnectState::default();
                    match kind {
                        ShotKind::Connect => {
                            // A labelled fixture payload at
                            // pairing density, seeded the way
                            // the wire event seeds it, so the
                            // shot paints the real QR matrix
                            // (integer modules, quiet zone,
                            // centre disc) instead of the
                            // waiting placeholder. It links
                            // nothing.
                            state.qr_received(
                                "2@FIXTUREQRCODE000000000000000000000000000000000001,\
                                 odJFCrnl2edlBDdz1C5Jau2RJtBRnlWmTSHf6pWkLUy=,\
                                 ifDLkDmWJ6UuVTAIjvFu7WICPhDeOZIiBOB/Y6sHrFH=,\
                                 2ZUCr/lgotu2iXW7GboIRoL3u6aHwnMztVuaP+coUNE=,1"
                                    .to_owned(),
                            );
                        }
                        ShotKind::ConnectCode => {
                            state.code_ready("ABCD-1234".to_owned());
                        }
                        ShotKind::ConnectPasskey => {
                            state.passkey_required("{}".to_owned());
                        }
                        _ => {}
                    }
                    state
                },
                phone_form: connect::PhoneForm {
                    code_shown: kind == ShotKind::ConnectCode,
                    ..connect::PhoneForm::default()
                },
                ceremony: connect::PasskeyCeremony::default(),
                profile_editor,
                // An empty log paints the honest empty
                // state; no entry is fabricated for the shot.
                bug_log: BugLog::new(),
                composer,
                photo_editor,
                settings_scroll_offset: 0.0,
                portrait: false,
                window_width: 1440.0,
                window_height: 900.0,
            }
        }

        fn conversation_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let rows = Rc::clone(&self.rows);
            let list_state = self.list_state.clone();
            let chat = if self.kind == ShotKind::LatexMath {
                self.model.chats().iter().find(|chat| chat.meta_ai)
            } else {
                self.model.visible_chats().into_iter().next()
            };
            // The conversation surface paints 1000 pt wide;
            // feed that width so the stream margin follows
            // the settled pane rule instead of the
            // unknown-width fallback (batch 8 critic).
            Conversation::new(self.theme, chat, rows, list_state)
                .with_pane_size(1000.0, 900.0)
                .render(cx, ignore_conversation)
                .into_any_element()
        }

        /// Conversation plus composer bar, with the emoji
        /// picker or attach menu standing over it the way
        /// the shell anchors them (picker bottom right,
        /// attach bottom left, both above the composer).
        fn composer_overlay_element(
            &self,
            emoji: bool,
            cx: &mut Context<Self>,
        ) -> gpui::AnyElement {
            let theme = self.theme;
            let overlay: gpui::AnyElement = if emoji {
                let mut props =
                    media::PickerProps::new(theme, &self.picker_state, &self.emojis, &[], &[]);
                props.locale = self.locale;
                deferred(
                    div()
                        .absolute()
                        .right(px(theme.spacing.s4))
                        .bottom(px(88.0))
                        .child(media::render_picker(&props, cx, ignore_media)),
                )
                .with_priority(1)
                .into_any_element()
            } else {
                let props = media::AttachProps {
                    theme,
                    state: &self.attach_state,
                    disabled: &[],
                    locale: self.locale,
                };
                deferred(
                    div()
                        .absolute()
                        .left(px(theme.spacing.s4))
                        .bottom(px(88.0))
                        .child(media::render_attach(&props, cx, ignore_media)),
                )
                .with_priority(2)
                .into_any_element()
            };
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(theme.colors.bg_chat.gpui())
                .child(div().flex_1().overflow_hidden().child(self.conversation_element(cx)))
                .child(
                    div()
                        .flex_none()
                        .px(px(theme.spacing.s4))
                        .py(px(theme.spacing.s2))
                        .bg(theme.colors.bg_panel.gpui())
                        .child(self.composer.clone()),
                )
                .child(overlay)
                .into_any_element()
        }

        fn info_dock_element(
            &self,
            subpage: info_dock::InfoSubpage,
            cx: &mut Context<Self>,
        ) -> gpui::AnyElement {
            self.info_dock_for(subpage, false, cx)
        }

        fn info_dock_for(
            &self,
            subpage: info_dock::InfoSubpage,
            group: bool,
            cx: &mut Context<Self>,
        ) -> gpui::AnyElement {
            // Root and media sub-page stand on the same
            // chat, the direct chat that carries the demo
            // photo, counted from the same messages: the
            // root entry row and the gallery behind it then
            // agree instead of the root printing 0 over a
            // one-item sub-page (batch 9 finding).
            // The group root stands on the first demo group,
            // whose subtitle carries its member names, so the
            // member rows paint from demo data; the direct
            // root keeps the photo-carrying chat above.
            let chat = if group {
                self.model
                    .chats()
                    .iter()
                    .find(|chat| chat.is_group())
                    .or_else(|| self.model.chats().first())
                    .expect("demo model carries chats")
            } else {
                self.model
                    .chats()
                    .iter()
                    .find(|chat| {
                        self.model
                            .messages_for(chat.id)
                            .iter()
                            .any(|message| message.kind == MessageKind::Image)
                    })
                    .or_else(|| self.model.chats().first())
                    .expect("demo model carries chats")
            };
            let messages = self.model.messages_for(chat.id);
            let counts = info_dock::MediaCounts::from_messages(messages.iter().copied());
            let gallery_owned: Vec<(String, String, bool, Option<u32>, bool, bool)> = messages
                .iter()
                .filter(|message| message.kind == MessageKind::Image)
                .map(|message| {
                    let (video_secs, gif) = info_dock::gallery_tile_marks(message);
                    (
                        message.preview(),
                        crate::model::format_clock(message.sent_at),
                        message.view_once,
                        video_secs,
                        gif,
                        message.kind == MessageKind::Carousel,
                    )
                })
                .collect();
            let gallery: Vec<info_dock::GalleryItem<'_>> = gallery_owned
                .iter()
                .map(|(title, subtitle, view_once, video_secs, gif, carousel)| {
                    info_dock::GalleryItem {
                        title,
                        subtitle,
                        view_once: *view_once,
                        video_secs: *video_secs,
                        gif: *gif,
                        carousel: *carousel,
                    }
                })
                .collect();
            let starred_owned: Vec<(String, String, String)> = self
                .model
                .chats()
                .iter()
                .flat_map(|chat| {
                    self.model.messages_for(chat.id).into_iter().filter(|m| m.starred).map(
                        |message| {
                            let sender = match &message.sender {
                                Sender::Me => "You".to_owned(),
                                Sender::Other(name) => name.clone(),
                            };
                            (sender, crate::model::format_clock(message.sent_at), message.preview())
                        },
                    )
                })
                .collect();
            let starred: Vec<info_dock::StarredEntry<'_>> = starred_owned
                .iter()
                .map(|(sender, meta, snippet)| info_dock::StarredEntry { sender, meta, snippet })
                .collect();
            let members: Vec<info_dock::Member<'_>> = if chat.is_group() {
                chat.subtitle
                    .split(", ")
                    .enumerate()
                    .map(|(index, name)| info_dock::Member {
                        index,
                        name,
                        subtitle: "",
                        admin: name == "You",
                        is_self: name == "You",
                        photo: crate::avatar::AvatarPhotoBytes::Absent,
                        avatar_seed: crate::avatar::seed_for(name),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            // Labelled group-management fixtures so the
            // settings, invite, add, requests and reported
            // sub-pages paint their rows, not empty states.
            let candidate_names = ["Sofia", "Noah"];
            let candidates: Vec<info_dock::Member<'_>> = candidate_names
                .iter()
                .enumerate()
                .map(|(index, name)| info_dock::Member {
                    index,
                    name,
                    subtitle: "",
                    admin: false,
                    is_self: false,
                    photo: crate::avatar::AvatarPhotoBytes::Absent,
                    avatar_seed: crate::avatar::seed_for(name),
                })
                .collect();
            let requests = [info_dock::JoinRequest {
                name: "Eka",
                photo: crate::avatar::AvatarPhotoBytes::Absent,
                avatar_seed: crate::avatar::seed_for("Eka"),
            }];
            let reported = [info_dock::ReportedEntry {
                snippet: Some(("Ben", "Shot fixture reported message.")),
                reporters: "Emma",
            }];
            // The groups in common paint from the demo
            // rule the backend reads: a demo group's
            // subtitle lists its members by first name,
            // so the contact stands in every group whose
            // list carries that name, captioned by its
            // community where the model names one.
            let first = chat.name.split_whitespace().next().unwrap_or("");
            let common_owned: Vec<(crate::model::ChatId, Option<String>, String)> =
                if chat.kind == crate::model::ChatKind::Direct && !first.is_empty() {
                    self.model
                        .chats()
                        .iter()
                        .filter(|standing| standing.is_group())
                        .filter(|standing| {
                            standing.subtitle.split(',').map(str::trim).any(|name| name == first)
                        })
                        .map(|standing| {
                            let caption = self
                                .model
                                .communities()
                                .iter()
                                .find(|community| {
                                    community.groups.contains(&standing.id)
                                        || community.announcement_chat == Some(standing.id)
                                })
                                .map(|community| community.name.clone());
                            (standing.id, caption, standing.subtitle.clone())
                        })
                        .collect()
                } else {
                    Vec::new()
                };
            let common_groups: Vec<info_dock::CommonGroup<'_>> = common_owned
                .iter()
                .filter_map(|(id, caption, members_line)| {
                    self.model.chat(*id).map(|standing| info_dock::CommonGroup {
                        chat: standing,
                        caption: caption.as_deref(),
                        members_line,
                    })
                })
                .collect();
            // The community section paints from the demo
            // standings, the shell rule whole: the first
            // demo group stands in Outdoor Club.
            let community_owned = info_dock::community_standing(
                self.model.communities(),
                self.model.chats(),
                chat.id,
            );
            let sibling_chats: Vec<&crate::model::Chat> = community_owned
                .as_ref()
                .map(|(_, siblings)| {
                    siblings.iter().filter_map(|id| self.model.chat(*id)).collect()
                })
                .unwrap_or_default();
            let mut props = info_dock::InfoDockProps::new(self.theme, chat);
            props.locale = self.locale;
            props.subpage = subpage;
            props.counts = counts;
            props.gallery_items = &gallery;
            props.starred = &starred;
            props.members = &members;
            props.common_groups = &common_groups;
            props.community = community_owned
                .as_ref()
                .map(|(name, _)| info_dock::CommunitySection { name, siblings: &sibling_chats });
            if group {
                props.group = Some(info_dock::GroupDock {
                    own_admin: true,
                    members_loaded: true,
                    member_count: members.len(),
                    invite_link: Some("https://chat.whatsapp.com/shot-fixture"),
                    permissions: info_dock::GroupPermissions {
                        approval: Some(true),
                        ..info_dock::GroupPermissions::default()
                    },
                    subject: &chat.name,
                    description_draft: "Shot fixture group description.",
                    focused_field: None,
                    add_candidates: &candidates,
                    has_photo: chat.photo.is_some(),
                    member_search_open: false,
                    member_search: "",
                    see_all_more: None,
                    share_history: false,
                    history_retry: false,
                    member_label_draft: "",
                    own_label: None,
                    member_label_open: false,
                    member_label_pending: false,
                    join_requests: Some(&requests),
                    reported: Some(&reported),
                    reported_error: None,
                });
            }
            info_dock::render(&props, cx, ignore_info).into_any_element()
        }
    }

    impl ShotView {
        /// The shared primitives on one sheet: context menu,
        /// open combobox, slider, the switch, checkbox and
        /// radio in both states, tooltip and toast, stacked
        /// in flow over the panel fill. The labels are the
        /// fixture wording the primitive tests already carry
        /// (the chat context menu rows); this shot proves the
        /// primitive anatomy paints, not a native surface.
        fn primitives_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let items = [
                primitives::MenuItem::new("Contact info"),
                primitives::MenuItem::separator(),
                primitives::MenuItem::new("Mute notifications").disabled(),
                primitives::MenuItem::new("Clear chat"),
                primitives::MenuItem::danger("Delete chat"),
            ];
            let mut menu_state = primitives::ContextMenuState::new();
            menu_state.open_at(0.0, 0.0);
            menu_state.menu.highlighted = Some(0);
            let options = vec!["Light".to_owned(), "Dark".to_owned()];
            let combobox_state = primitives::ComboboxState {
                open: true,
                query: String::new(),
                highlighted: 0,
                selected: Some(usize::from(theme.scheme == Scheme::Dark)),
            };
            let slider_state = primitives::SliderState::new(0.0, 100.0, 1.0, 50.0);
            let toast = primitives::Toast {
                kind: primitives::ToastKind::Info,
                text: "Chat archived".to_owned(),
                action_label: Some("Undo".to_owned()),
                created_ms: 0,
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(theme.spacing.s5))
                .p(px(theme.spacing.s5))
                .bg(theme.colors.bg_panel.gpui())
                .child(primitives::context_menu(
                    theme,
                    &menu_state,
                    &items,
                    256.0,
                    "shot-context-menu",
                    "Menu",
                    cx,
                    ignore_pick,
                ))
                .child(primitives::combobox(
                    theme,
                    &combobox_state,
                    &options,
                    "Select theme",
                    256.0,
                    "shot-combobox",
                    "Theme",
                    cx,
                    ignore_pick,
                ))
                .child(primitives::slider(
                    theme,
                    &slider_state,
                    256.0,
                    "shot-slider",
                    "Slider",
                    cx,
                    |_this, _fraction, _cx| {},
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s5))
                        .child(crate::settings_deep::switch(theme, true))
                        .child(crate::settings_deep::switch(theme, false))
                        .child(crate::settings_deep::checkbox(theme, true))
                        .child(crate::settings_deep::checkbox(theme, false))
                        .child(crate::settings_deep::radio(theme, true))
                        .child(crate::settings_deep::radio(theme, false)),
                )
                .child(primitives::tooltip(theme, "Archive chat"))
                .child(primitives::toast(
                    theme,
                    &toast,
                    primitives::ToastPaint {
                        close_label: "Close",
                        focused_stop: None,
                        now_ms: 0,
                        animated: false,
                    },
                    cx,
                    ignore_toast,
                    ignore_toast,
                ))
                .into_any_element()
        }

        /// The account switcher as the shell anchors it over
        /// the demo session: the demo profile in the header,
        /// no other stored accounts, exit-demo standing in
        /// for log out. The same snapshot mapping the shell
        /// applies, at panel width.
        fn account_switcher_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let strings = ConnectStrings::for_locale(Locale::En);
            let current = connect::AccountSlotView {
                id: "demo".to_owned(),
                label: self.model.settings.profile_name.clone(),
                subtitle: connect::phase_label(&self.connect_state.phase, &strings),
                initial: self.model.settings.profile_name.chars().next().unwrap_or('Y').to_string(),
                unread: 0,
            };
            let view = connect::AccountSwitcherView {
                current: &current,
                others: &[],
                can_log_out: false,
                demo_active: true,
                app_lock_enabled: false,
                window_width: 440.0,
                window_height: 900.0,
            };
            div()
                .size_full()
                .relative()
                .bg(theme.colors.bg_panel.gpui())
                .child(
                    div().absolute().left(px(theme.spacing.s3)).bottom(px(theme.spacing.s3)).child(
                        connect::account_switcher(theme, &view, &strings, cx, ignore_connect),
                    ),
                )
                .into_any_element()
        }

        /// The crash recovery dialog as the shell anchors
        /// it over the scrim, restart on offer (the spent
        /// supervisor budget state). The summary is the
        /// labelled fixture the bug center tests carry,
        /// scrubbed the same way.
        fn crash_dialog_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let strings = ConnectStrings::for_locale(Locale::En);
            let message = "worker stopped unexpectedly";
            let view = connect::CrashView { message, details: None, can_restart: true };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.colors.modal_backdrop.gpui())
                .child(connect::crash_recovery(theme, &view, &strings, cx, ignore_connect))
                .into_any_element()
        }

        /// The About dialog as the shell anchors it over
        /// the scrim, at the shell's dialog width, in the
        /// shot locale.
        fn about_dialog_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let mut props = SettingsDeepProps::new(theme, &self.settings_state);
            props.locale = self.locale;
            props.profile_name = &self.model.settings.profile_name;
            props.about = &self.model.settings.about;
            props.profile_editor = Some(&self.profile_editor);
            let about_duration = settings_deep::about_duration_line(
                self.profile_editor.about_expiry_secs,
                self.model.now_minutes(),
                self.locale,
            );
            props.about_duration = &about_duration;
            let dialog = settings_deep::render_about_dialog(&props, 460.0, cx, ignore_settings)
                .expect("about dialog paints");
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.colors.modal_backdrop.gpui())
                .child(dialog)
                .into_any_element()
        }

        /// The bug center panel as the shell anchors it,
        /// over an empty log, in the shot locale.
        fn bug_center_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let strings = ConnectStrings::for_locale(self.locale);
            let scroll = crate::r#virtual::StandingScroll::new();
            let view = connect::BugCenterView {
                log: &self.bug_log,
                filter: IssueFilter::All,
                query: "",
                visible: &[],
                expanded: None,
                now_unix: 0,
                locale: self.locale,
                width: 560.0,
                height: 520.0,
                scroll: &scroll,
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.colors.modal_backdrop.gpui())
                .child(connect::bug_center(theme, &view, &strings, cx, ignore_connect))
                .into_any_element()
        }

        /// The update dialog in the one state that needs no
        /// invented release: the running build is current, so
        /// the dialog paints its up-to-date wording over the
        /// scrim at conversation width. An offer shot would
        /// have to fabricate a version and notes.
        fn update_dialog_element(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
            let theme = self.theme;
            let strings = ConnectStrings::for_locale(Locale::En);
            let state = UpdateState { phase: UpdatePhase::UpToDate, ..UpdateState::default() };
            let view = connect::UpdateView {
                state: &state,
                current_version: env!("CARGO_PKG_VERSION"),
                notes: None,
                staged_installer: false,
                system_package: false,
                dialog_open: true,
            };
            let dialog = connect::update_dialog(theme, &view, &strings, cx, ignore_connect)
                .expect("up-to-date dialog paints");
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.colors.bg_panel.gpui())
                .child(dialog)
                .into_any_element()
        }
    }

    fn ignore_pick(_: &mut ShotView, _: usize, _: &mut Context<ShotView>) {}
    fn ignore_toast(_: &mut ShotView, _: &mut Context<ShotView>) {}
    fn ignore_chat(_: &mut ShotView, _: ChatListAction, _: &mut Context<ShotView>) {}
    fn ignore_conversation(_: &mut ShotView, _: ConversationAction, _: &mut Context<ShotView>) {}
    fn ignore_settings(_: &mut ShotView, _: SettingsAction, _: &mut Context<ShotView>) {}
    fn ignore_shortcuts_dialog(_: &mut ShotView, _: &mut Context<ShotView>) {}
    fn ignore_theme_dialog(
        _: &mut ShotView,
        _: settings_deep::ThemeDialogAction,
        _: &mut Context<ShotView>,
    ) {
    }
    fn ignore_status(_: &mut ShotView, _: StatusAction, _: &mut Context<ShotView>) {}
    fn ignore_channels(_: &mut ShotView, _: ChannelsAction, _: &mut Context<ShotView>) {}
    fn ignore_communities(_: &mut ShotView, _: CommunitiesAction, _: &mut Context<ShotView>) {}
    fn ignore_calls(_: &mut ShotView, _: CallsAction, _: &mut Context<ShotView>) {}
    fn ignore_new_chat(_: &mut ShotView, _: NewChatAction, _: &mut Context<ShotView>) {}
    fn ignore_search(_: &mut ShotView, _: SearchAction, _: &mut Context<ShotView>) {}
    fn ignore_media(_: &mut ShotView, _: MediaAction, _: &mut Context<ShotView>) {}
    fn ignore_editor(_: &mut ShotView, _: EditorAction, _: &mut Context<ShotView>) {}
    fn ignore_business(_: &mut ShotView, _: BusinessAction, _: &mut Context<ShotView>) {}
    fn ignore_connect(_: &mut ShotView, _: ConnectAction, _: &mut Context<ShotView>) {}
    fn ignore_info(_: &mut ShotView, _: InfoAction, _: &mut Context<ShotView>) {}

    impl Render for ShotView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = self.theme;
            let body: gpui::AnyElement = match self.kind {
                ShotKind::ChatList => {
                    chat_list::render(theme, &self.model, &self.chat_list_state, cx, ignore_chat)
                        .into_any_element()
                }
                ShotKind::Conversation
                | ShotKind::RichText
                | ShotKind::LatexMath
                | ShotKind::AlbumLink
                | ShotKind::VoiceRich => self.conversation_element(cx),
                ShotKind::Settings
                | ShotKind::SettingsPrivacy
                | ShotKind::SettingsChats
                | ShotKind::SettingsNotifications
                | ShotKind::SettingsStorage
                | ShotKind::SettingsHelp
                | ShotKind::SettingsAppLock
                | ShotKind::SettingsAdvanced
                | ShotKind::SettingsProfile
                | ShotKind::SettingsWallpaper
                | ShotKind::SettingsCustomTheme
                | ShotKind::SettingsAppearance
                | ShotKind::SettingsAppIcon
                | ShotKind::SettingsAccount => {
                    let mut props = SettingsDeepProps::new(theme, &self.settings_state);
                    props.locale = self.locale;
                    props.profile_name = &self.model.settings.profile_name;
                    props.about = &self.model.settings.about;
                    // The reserved username the shell hands
                    // the panel, so the capture paints the
                    // mobile root username line the live
                    // construction stands.
                    props.username = self.model.settings.username.as_deref();
                    props.username_reserved = self.model.settings.username_reserved;
                    props.version = Some(env!("CARGO_PKG_VERSION"));
                    props.root_scroll_offset = self.settings_scroll_offset;
                    settings_deep::render(&props, cx, ignore_settings).into_any_element()
                }
                ShotKind::ThemeDialog => settings_deep::theme_dialog(
                    theme,
                    self.locale,
                    settings_deep::ThemeChoice::Dark,
                    1,
                    1000.0,
                    cx,
                    ignore_theme_dialog,
                )
                .into_any_element(),
                ShotKind::ShortcutsDialog => settings_deep::shortcuts_dialog(
                    theme,
                    self.locale,
                    1000.0,
                    900.0,
                    cx,
                    ignore_shortcuts_dialog,
                )
                .into_any_element(),
                ShotKind::Status | ShotKind::StatusViewer | ShotKind::StatusComposer => {
                    let load = FeedLoad::Ready;
                    let props = StatusProps {
                        theme,
                        locale: self.locale,
                        state: &self.status_state,
                        mine: &self.status_mine,
                        feed: &self.status_feed,
                        contacts: &self.status_contacts,
                        audience: Some(&self.audience),
                        my_name: &self.model.settings.profile_name,
                        my_photo: None,
                        load: &load,
                        emoji: &self.status_emoji,
                        emoji_tabs: &[],
                        now_unix: demo_unix(self.model.now_minutes()),
                        tz_offset_minutes: 0,
                        width: if self.kind == ShotKind::Status { status::WIDTH } else { 1000.0 },
                        height: 900.0,
                    };
                    if self.kind == ShotKind::Status {
                        status::render(&props, cx, ignore_status).into_any_element()
                    } else {
                        status::render_overlay(&props, cx, ignore_status)
                    }
                }
                ShotKind::Channels
                | ShotKind::ChannelView
                | ShotKind::ChannelInfo
                | ShotKind::ChannelAdmin => {
                    let load = channels::LoadState::Ready;
                    let directory_load = channels::LoadState::Ready;
                    // The open channel stands on the demo
                    // entry and its last post, the same
                    // demo truth the followed list paints.
                    // The admin shot stands on the demo entry
                    // as its owner, the role the admin page
                    // exists for; labelled fixture standing.
                    let admin_entry = self.channel_entries.first().map(|entry| {
                        let mut entry = entry.clone();
                        entry.role = channels::Role::Owner;
                        entry
                    });
                    let open = if self.kind == ShotKind::ChannelAdmin {
                        admin_entry.as_ref()
                    } else {
                        self.channel_entries.first()
                    };
                    let posts: Vec<channels::Post> = open
                        .map(|entry| {
                            vec![channels::Post {
                                id: "shot-post-1".to_owned(),
                                kind: channels::PostKind::Text,
                                body: entry.last_post.clone(),
                                time_label: entry.last_time_label.clone(),
                                day_label: None,
                                media: None,
                                media_label: None,
                                duration_label: None,
                                reactions: Vec::new(),
                                my_reaction: None,
                                poll: None,
                                edited: false,
                                views: None,
                            }]
                        })
                        .unwrap_or_default();
                    let props = channels::ChannelsProps {
                        theme,
                        locale: self.locale,
                        state: &self.channels_state,
                        followed: &self.channel_entries,
                        followed_load: &load,
                        directory: &self.channel_entries,
                        directory_load: &directory_load,
                        directory_categories: &[],
                        directory_has_more: false,
                        open_channel: if self.kind == ShotKind::Channels { None } else { open },
                        posts: &posts,
                        posts_load: &load,
                        posts_has_older: false,
                        admins: &[],
                        admin_count: None,
                        followers: &[],
                        followers_is_sample: false,
                        info_load: &load,
                        media_count: 0,
                        live_mode: false,
                        report_available: false,
                        width: if self.kind == ShotKind::ChannelView {
                            1000.0
                        } else {
                            channels::WIDTH
                        },
                    };
                    channels::render(&props, cx, ignore_channels).into_any_element()
                }
                ShotKind::Communities | ShotKind::CommunityHome | ShotKind::CommunityCreate => {
                    let load = communities::LoadState::Ready;
                    let props = communities::CommunitiesProps {
                        theme,
                        locale: self.locale,
                        state: &self.communities_state,
                        communities: &self.community_rows,
                        load: &load,
                        own_addresses: &[],
                        live_mode: false,
                        create_photo: None,
                    };
                    communities::render(&props, cx, ignore_communities).into_any_element()
                }
                ShotKind::Calls
                | ShotKind::CallDialpad
                | ShotKind::CallLinkCreate
                | ShotKind::CallLinkJoin
                | ShotKind::CallLinkSend => {
                    let load = calls::LoadState::Ready;
                    let props = calls::CallsProps {
                        theme,
                        locale: self.locale,
                        state: &self.calls_state,
                        contacts: &self.call_contacts,
                        history: &self.call_history,
                        history_load: &load,
                        portrait: self.portrait,
                        live_mode: false,
                        camera_available: false,
                        now_unix: demo_unix(self.model.now_minutes()),
                        tz_offset_minutes: 0,
                        e2ee_footer: !self.portrait,
                        width: if self.portrait { 405.0 } else { calls::WIDTH },
                    };
                    calls::render(&props, cx, ignore_calls).into_any_element()
                }
                ShotKind::CallStage | ShotKind::CallGroup => {
                    let load = calls::LoadState::Ready;
                    let props = calls::CallsProps {
                        theme,
                        locale: self.locale,
                        state: &self.calls_state,
                        contacts: &self.call_contacts,
                        history: &self.call_history,
                        history_load: &load,
                        portrait: false,
                        live_mode: false,
                        camera_available: true,
                        now_unix: demo_unix(self.model.now_minutes()),
                        tz_offset_minutes: 0,
                        e2ee_footer: true,
                        width: if self.portrait { 405.0 } else { 1000.0 },
                    };
                    calls::render_overlay(&props, cx, ignore_calls)
                        .expect("an active call paints its stage")
                        .into_any_element()
                }
                ShotKind::NewChat => new_chat::render(
                    theme,
                    Locale::default(),
                    &self.new_chat_state,
                    &self.new_chat_props,
                    cx,
                    ignore_new_chat,
                )
                .into_any_element(),
                ShotKind::Search
                | ShotKind::Starred
                | ShotKind::Labels
                | ShotKind::Blocked
                | ShotKind::Archived => search::render(
                    theme,
                    self.locale,
                    &self.search_state,
                    &self.search_props,
                    cx,
                    ignore_search,
                )
                .into_any_element(),
                ShotKind::MediaGallery => {
                    let mut props =
                        media::GalleryProps::new(theme, &self.gallery_state, &self.media_items);
                    props.width = 440.0;
                    props.locale = self.locale;
                    media::render_gallery(&props, cx, ignore_media)
                }
                ShotKind::MediaViewer => {
                    let item = self.media_items.first().expect("demo model carries a media item");
                    let viewer = media::ViewerState::open(item.id);
                    let strip: Vec<&media::MediaItem> = self.media_items.iter().collect();
                    let props = media::ViewerProps {
                        theme,
                        state: &viewer,
                        item,
                        strip: &strip,
                        width: 1000.0,
                        playback: None,
                        locale: self.locale,
                    };
                    media::render_viewer(&props, cx, ignore_media)
                }
                ShotKind::Business
                | ShotKind::BusinessCatalog
                | ShotKind::BusinessProduct
                | ShotKind::BusinessCart
                | ShotKind::BusinessOrders
                | ShotKind::BusinessQuick
                | ShotKind::BusinessLabels
                | ShotKind::BusinessPayments
                | ShotKind::BusinessProfile
                | ShotKind::BusinessHours => {
                    // Labelled fixture rows for the list
                    // sub-pages, shot evidence only.
                    let orders = vec![business::OrderSummary {
                        id: "shot-order-1".to_owned(),
                        peer_name: "Emma".to_owned(),
                        item_count: 2,
                        total_amount_1000: 50_000,
                        currency: "USD".to_owned(),
                        status: business::OrderStatus::Accepted,
                        placed_label: "Today".to_owned(),
                    }];
                    let quick_replies = vec![business::QuickReply {
                        id: "shot-quick-1".to_owned(),
                        shortcut: "thanks".to_owned(),
                        message: "Thank you for your order.".to_owned(),
                        keywords: Vec::new(),
                        count: 0,
                    }];
                    let labels = vec![business::Label {
                        id: "shot-label-1".to_owned(),
                        name: "New customer".to_owned(),
                        color: 1,
                        chat_count: 3,
                    }];
                    let order_placement = business::BusinessActionAvailability::Unavailable(
                        "Placing an order is not available in WhatNext yet.".to_owned(),
                    );
                    let order_update = business::BusinessActionAvailability::Unavailable(
                        "Updating an order is not available in WhatNext yet.".to_owned(),
                    );
                    let catalog_edit = business::BusinessActionAvailability::Unavailable(
                        "Editing the catalog is not available in WhatNext yet".to_owned(),
                    );
                    let automatic_messages = business::BusinessActionAvailability::Unavailable(
                        "Automatic messages are not available in WhatNext yet".to_owned(),
                    );
                    let category_directory = business::CategoryDirectory {
                        names: vec!["Cafe".to_owned(), "Bakery".to_owned()],
                        landed: true,
                        ..business::CategoryDirectory::default()
                    };
                    let props = business::BusinessProps {
                        theme,
                        state: &self.business_state,
                        own: true,
                        business_name: &self.model.settings.profile_name,
                        business_chat: None,
                        profile: &self.business_profile,
                        catalog: &self.business_catalog,
                        orders: &orders,
                        order_load: None,
                        quick_replies: &quick_replies,
                        labels: &labels,
                        category_directory: &category_directory,
                        lists_roster: &[],
                        payments: &self.business_payments,
                        payment_methods: &[],
                        payment_history: &[],
                        order_placement: &order_placement,
                        order_update: &order_update,
                        catalog_edit: &catalog_edit,
                        automatic_messages: &automatic_messages,
                        now: None,
                        width: business::WIDTH.min(theme.layout.chat_list),
                        locale: self.locale,
                    };
                    business::render(&props, cx, ignore_business).into_any_element()
                }
                ShotKind::Connect
                | ShotKind::ConnectCode
                | ShotKind::ConnectPasskey
                | ShotKind::ConnectAccounts => {
                    let strings = ConnectStrings::for_locale(self.locale);
                    let view = connect::ConnectView {
                        state: &self.connect_state,
                        qr: None,
                        phone: &self.phone_form,
                        ceremony: &self.ceremony,
                        start_error: None,
                        demo: true,
                        can_go_back: true,
                        // The connect-accounts shot stands
                        // the brand-bar switcher pill the
                        // way a live shell with another
                        // stored account paints it, so the
                        // surface carries visual proof.
                        has_other_accounts: self.kind == ShotKind::ConnectAccounts,
                        window_width: self.window_width,
                        window_height: self.window_height,
                    };
                    connect::connect_screen(theme, &view, &strings, cx, ignore_connect)
                        .into_any_element()
                }
                ShotKind::InfoDock => self.info_dock_element(info_dock::InfoSubpage::Root, cx),
                ShotKind::InfoDockMedia => self.info_dock_element(
                    info_dock::InfoSubpage::Media(info_dock::MediaTab::Media),
                    cx,
                ),
                ShotKind::DrawerPush => {
                    // The desktop anatomy the critic checks:
                    // fixed 440 pt list, conversation flexing
                    // narrower, drawer as a push column on
                    // the right, never an overlay.
                    let list = chat_list::render(
                        theme,
                        &self.model,
                        &self.chat_list_state,
                        cx,
                        ignore_chat,
                    );
                    let dock = self.info_dock_element(info_dock::InfoSubpage::Root, cx);
                    div()
                        .size_full()
                        .flex()
                        .child(
                            div().w(px(440.0)).h_full().flex_none().overflow_hidden().child(list),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .overflow_hidden()
                                .bg(theme.colors.bg_chat.gpui())
                                .child(self.conversation_element(cx)),
                        )
                        .child(
                            div()
                                .w(px(info_dock::WIDTH))
                                .h_full()
                                .flex_none()
                                .overflow_hidden()
                                .child(dock),
                        )
                        .into_any_element()
                }
                ShotKind::ComposerEmoji => self.composer_overlay_element(true, cx),
                ShotKind::ComposerAttach => self.composer_overlay_element(false, cx),
                ShotKind::InfoDockGroup => {
                    self.info_dock_for(info_dock::InfoSubpage::Root, true, cx)
                }
                ShotKind::InfoDockStarred => {
                    self.info_dock_element(info_dock::InfoSubpage::Starred, cx)
                }
                ShotKind::Primitives => self.primitives_element(cx),
                ShotKind::AccountSwitcher => self.account_switcher_element(cx),
                ShotKind::CrashDialog => self.crash_dialog_element(cx),
                ShotKind::UpdateDialog => self.update_dialog_element(cx),
                ShotKind::AboutDialog => self.about_dialog_element(cx),
                ShotKind::BugCenter => self.bug_center_element(cx),
                // The deep location picker over its empty
                // state: no pin, no places, no tile image, so
                // the shot paints the search field, the map
                // ground with its pin seat and the disabled
                // send row exactly as an unloaded picker
                // stands. The generic location slicing this
                // shot used to paint is a stand-in no door
                // should route to (see
                // `surfaces::Surface::deep_route`).
                ShotKind::Location => {
                    let location_state = media::LocationState::default();
                    let props = media::LocationProps {
                        theme,
                        state: &location_state,
                        places: &[],
                        map: None,
                        width: 440.0,
                        locale: self.locale,
                    };
                    media::render_location(&props, cx, ignore_media)
                }
                ShotKind::LockDial => {
                    fn ignore_lock(
                        _: &mut ShotView,
                        _: crate::app_lock::LockAction,
                        _: &mut Context<ShotView>,
                    ) {
                    }
                    let gate = crate::app_lock::GateState::new(crate::app_lock::GatePurpose::App);
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.colors.bg_panel.gpui())
                        .child(crate::app_lock::render_gate(
                            theme,
                            &gate,
                            self.locale,
                            cx,
                            ignore_lock,
                        ))
                        .into_any_element()
                }
                ShotKind::StagedTray => {
                    // Labelled staged fixtures: one photo
                    // and one document in the tray over the
                    // conversation ground.
                    let items = vec![
                        media::StagedItem {
                            id: 1,
                            name: "weekend.jpg".into(),
                            kind: media::StagedKind::Photo,
                            thumb: None,
                            size_label: "1.2 MB".into(),
                            view_once: false,
                            hd: true,
                        },
                        media::StagedItem {
                            id: 2,
                            name: "weekend-plan.pdf".into(),
                            kind: media::StagedKind::Document,
                            thumb: None,
                            size_label: "240 KB".into(),
                            view_once: false,
                            hd: false,
                        },
                    ];
                    let entries: Vec<StagedFixtureEntry> =
                        items.into_iter().map(|item| StagedFixtureEntry { item }).collect();
                    let props = media::StagedProps {
                        theme,
                        locale: self.locale,
                        items: &entries[..],
                        caption: "Weekend plans",
                        sending: false,
                        caption_focused: false,
                        focused_stop: None,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_staged(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PickerPoll => {
                    let draft = media::PollDraft {
                        question: "Saturday or Sunday?".to_owned(),
                        options: vec!["Saturday".to_owned(), "Sunday".to_owned()],
                        allow_multiple: false,
                    };
                    let props = media::PollProps {
                        theme,
                        locale: self.locale,
                        draft: &draft,
                        focused: None,
                        width: 440.0,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_poll(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PickerEvent => {
                    let draft = media::EventDraft {
                        name: "Weekend plans".to_owned(),
                        ..media::EventDraft::default()
                    };
                    let props = media::EventProps {
                        theme,
                        draft: &draft,
                        focused: None,
                        width: 440.0,
                        editing: false,
                        can_submit: true,
                        locale: self.locale,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_event(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::VideoTransport => {
                    // A labelled video fixture with a
                    // standing player, so the transport
                    // chrome paints its real bar; no frame
                    // stands behind it and none is claimed.
                    let mut item =
                        media::MediaItem::photo(970, "You".to_owned(), "Today".to_owned());
                    item.kind = media::MediaKind::Video { duration_secs: 48 };
                    let viewer = media::ViewerState::open(item.id);
                    let strip: Vec<&media::MediaItem> = vec![&item];
                    let playback = status::VideoPlayback {
                        frame: None,
                        playing: true,
                        position_secs: 12.0,
                        duration_secs: 48.0,
                        muted: Some(false),
                        fullscreen: false,
                        failed: None,
                        audio_note: None,
                        gif_loop: false,
                    };
                    let props = media::ViewerProps {
                        theme,
                        state: &viewer,
                        item: &item,
                        strip: &strip,
                        width: 1000.0,
                        playback: Some(&playback),
                        locale: self.locale,
                    };
                    media::render_viewer(&props, cx, ignore_media)
                }
                ShotKind::InfoDockMediaLinks => self.info_dock_element(
                    info_dock::InfoSubpage::Media(info_dock::MediaTab::Links),
                    cx,
                ),
                ShotKind::InfoDockMediaDocs => self.info_dock_element(
                    info_dock::InfoSubpage::Media(info_dock::MediaTab::Docs),
                    cx,
                ),
                ShotKind::InfoDockNotifications => {
                    self.info_dock_element(info_dock::InfoSubpage::Notifications, cx)
                }
                ShotKind::InfoDockDisappearing => {
                    self.info_dock_element(info_dock::InfoSubpage::Disappearing, cx)
                }
                ShotKind::InfoDockEncryption => {
                    self.info_dock_element(info_dock::InfoSubpage::Encryption, cx)
                }
                ShotKind::InfoDockChatLock => {
                    self.info_dock_element(info_dock::InfoSubpage::ChatLock, cx)
                }
                ShotKind::InfoDockGroupSettings => {
                    self.info_dock_for(info_dock::InfoSubpage::GroupSettings, true, cx)
                }
                ShotKind::InfoDockGroupInvite => {
                    self.info_dock_for(info_dock::InfoSubpage::GroupInvite, true, cx)
                }
                ShotKind::InfoDockAddParticipants => {
                    self.info_dock_for(info_dock::InfoSubpage::AddParticipants, true, cx)
                }
                ShotKind::InfoDockGroupRequests => {
                    self.info_dock_for(info_dock::InfoSubpage::GroupRequests, true, cx)
                }
                ShotKind::InfoDockGroupReported => {
                    self.info_dock_for(info_dock::InfoSubpage::GroupReported, true, cx)
                }
                ShotKind::ToastStates => {
                    // Every toast kind on one sheet over the
                    // panel fill, with and without its action:
                    // the primitive anatomy in each state.
                    let toasts = [
                        primitives::Toast {
                            kind: primitives::ToastKind::Info,
                            text: "Chat archived".to_owned(),
                            action_label: Some("Undo".to_owned()),
                            created_ms: 0,
                        },
                        primitives::Toast {
                            kind: primitives::ToastKind::Busy,
                            text: "Sending message".to_owned(),
                            action_label: None,
                            created_ms: 0,
                        },
                        primitives::Toast {
                            kind: primitives::ToastKind::Error,
                            text: "Message could not be sent".to_owned(),
                            action_label: Some("Retry".to_owned()),
                            created_ms: 0,
                        },
                    ];
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(theme.spacing.s5))
                        .p(px(theme.spacing.s5))
                        .bg(theme.colors.bg_panel.gpui())
                        .children(toasts.iter().map(|toast| {
                            primitives::toast(
                                theme,
                                toast,
                                primitives::ToastPaint {
                                    close_label: "Close",
                                    focused_stop: None,
                                    now_ms: 0,
                                    animated: false,
                                },
                                cx,
                                ignore_toast,
                                ignore_toast,
                            )
                        }))
                        .into_any_element()
                }
                ShotKind::PickerEmoji | ShotKind::PickerSticker | ShotKind::PickerGif => {
                    // The emoji, sticker and GIF tabs standing
                    // alone at picker width; sticker and GIF
                    // lists are empty on this device, so those
                    // tabs paint their honest empty states.
                    let mut props =
                        media::PickerProps::new(theme, &self.picker_state, &self.emojis, &[], &[]);
                    props.locale = self.locale;
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_picker(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PickerContacts => {
                    let contacts: Vec<media::ContactEntry> = self
                        .model
                        .chats()
                        .iter()
                        .filter(|chat| !chat.is_group())
                        .take(6)
                        .enumerate()
                        .map(|(index, chat)| media::ContactEntry {
                            id: index as u64 + 1,
                            name: chat.name.clone(),
                            subtitle: chat.subtitle.clone(),
                            avatar: None,
                            avatar_loading: false,
                            avatar_seed: chat.avatar_seed,
                        })
                        .collect();
                    let state = media::ContactState::default();
                    let props = media::ContactProps {
                        theme,
                        locale: self.locale,
                        state: &state,
                        contacts: &contacts,
                        width: 440.0,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_contacts(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PickerForward => {
                    let targets: Vec<media::ForwardTarget> = self
                        .model
                        .chats()
                        .iter()
                        .take(6)
                        .map(|chat| media::ForwardTarget {
                            chat_id: chat.id,
                            name: chat.name.clone(),
                            kind: crate::avatar::AvatarKind::for_chat(chat),
                            avatar: None,
                            avatar_loading: false,
                            avatar_seed: chat.avatar_seed,
                        })
                        .collect();
                    let state = media::ForwardState::default();
                    let props = media::ForwardProps {
                        theme,
                        locale: self.locale,
                        state: &state,
                        targets: &targets,
                        width: 440.0,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_forward(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PickerCamera => {
                    // No camera stands behind the headless
                    // shot; the dialog paints its honest
                    // unavailable state, never a fake preview.
                    let props = media::CameraProps {
                        theme,
                        locale: self.locale,
                        preview: None,
                        ready: false,
                        error: Some(crate::i18n::t("attach.camera_capture_failed", self.locale)),
                        width: 440.0,
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .bg(theme.colors.bg_chat.gpui())
                        .child(media::render_camera(&props, cx, ignore_media))
                        .into_any_element()
                }
                ShotKind::PhotoEditor | ShotKind::PhotoEditorNarrow => {
                    let width =
                        if self.kind == ShotKind::PhotoEditorNarrow { 320.0 } else { 1440.0 };
                    let sticker_scroll = gpui::ScrollHandle::new();
                    let props = photo_editor::EditorProps {
                        theme,
                        locale: self.locale,
                        editor: &self.photo_editor,
                        hd: true,
                        text_focused: false,
                        focused_stop: Some("photo-editor-close"),
                        sticker_thumbs: &[],
                        sticker_scroll: &sticker_scroll,
                        window: (width, 900.0),
                    };
                    photo_editor::render(&props, cx, ignore_editor).into_any_element()
                }
            };
            // The shell root's text style, whole: the
            // bundled Roboto family and the emoji fallback
            // list, so a standalone surface capture shapes
            // the same faces at the same weights as the
            // window instead of the capture box's generic.
            let mut root = div()
                .size_full()
                .flex()
                .bg(theme.colors.bg_panel.gpui())
                .text_color(theme.colors.text_primary.gpui())
                .font_family(crate::text_font::TEXT_FAMILY);
            root.text_style().font_fallbacks = Some(crate::emoji_font::font_fallbacks());
            root.child(body)
        }
    }

    fn capture_one<V: Render + 'static>(
        out_dir: &Path,
        name: &str,
        width: f32,
        height: f32,
        build_root: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> gpui::Result<ShotReport> {
        let stats = Arc::new(Mutex::new(SceneStats::default()));
        let factory_stats = Arc::clone(&stats);
        // The same text system and fallback family the Linux
        // platform constructs (gpui_ce_linux platform.rs),
        // so glyph shaping matches the real window.
        let text_system = Arc::new(gpui_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), move || {
            Some(Box::new(CpuHeadlessRenderer {
                atlas: Arc::new(CpuAtlas::new()),
                stats: Arc::clone(&factory_stats),
            }) as Box<dyn gpui::PlatformHeadlessRenderer>)
        });
        // The main window's startup order, whole: the
        // bundled weighted text faces and the device
        // color emoji font register before any window
        // lays out text, then the shell bindings.
        // Without the emoji half the capture shaped
        // against a text system that never held the
        // color face and never remembered its family, so
        // the reaction chip painted a monochrome heart
        // beside a tofu box while the real window, which
        // registers in main, painted the emoji. Without
        // the text half the capture shaped weight tokens
        // against the generic family behind this box,
        // which carries no bold face, so the mobile
        // title painted thin at its bold token.
        cx.update(|cx| {
            crate::text_font::register(cx);
            crate::emoji_font::register(cx);
            shell::register(cx);
        });
        let scene_started = std::time::Instant::now();
        let window = cx.open_window(size(px(width), px(height)), build_root)?;
        // Let the first frame paint, then a second frame so
        // virtual lists measure their rows before capture.
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(32));
        cx.run_until_parked();
        let _ = cx.update_window(window.into(), |_, window, _| window.refresh());
        cx.run_until_parked();
        let scene_build = scene_started.elapsed();
        let raster_started = std::time::Instant::now();
        let image = cx.capture_screenshot(window.into())?;
        let pixels = pixel_stats(&image);
        let path: PathBuf = out_dir.join(format!("{name}.png"));
        image.save(&path)?;
        let raster = raster_started.elapsed();
        let file_bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let scene = stats.lock().map(|slot| *slot).unwrap_or_default();
        Ok(ShotReport {
            name: name.to_owned(),
            path,
            file_bytes,
            scene,
            pixels,
            scene_build,
            raster,
        })
    }

    /// Capture every surface at fixed sizes: the shell
    /// (light and dark, desktop and mobile framing), each
    /// module surface in light and dark, and the eleven deep
    /// settings pages plus the connect screen, the About
    /// dialog, the bug center, the three info drawer
    /// surfaces and the composer emoji picker, attach
    /// menu, location picker, media gallery and media
    /// viewer again in Indonesian at
    /// the same framing, so the Indonesian paint stands
    /// beside its English pair instead of resting on
    /// catalog tests alone. Writes one PNG per shot into
    /// `out_dir` and returns the measured report for each:
    /// 4 shell shots, the message menu, reply bar, poll
    /// and event cards (desktop and mobile portrait),
    /// Message info, Select messages, chat row menu and
    /// Select chats in both schemes, 97
    /// surfaces times 2 schemes, the communities
    /// overview in the mobile portrait framing in both
    /// schemes, and 48 Indonesian
    /// repaints times 2 schemes: 312 shots.
    pub fn capture_core_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(out_dir, "shell-dark-desktop", 1440.0, 900.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        reports.push(capture_one(out_dir, "shell-dark-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        reports.push(capture_one(out_dir, "shell-light-desktop", 1440.0, 900.0, |window, cx| {
            cx.new(|cx| {
                let mut shell = shell::Shell::new(window, cx);
                shell.set_scheme(Scheme::Light, cx);
                shell
            })
        })?);
        reports.push(capture_one(out_dir, "shell-light-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| {
                let mut shell = shell::Shell::new(window, cx);
                shell.set_scheme(Scheme::Light, cx);
                shell
            })
        })?);
        for (scheme, scheme_slug) in [(Scheme::Light, "light"), (Scheme::Dark, "dark")] {
            // The mobile communities overview stands
            // through the real shell, not the bare panel:
            // Communities is a top-level tab destination,
            // so the portrait bottom navigation bar paints
            // under it with the Communities pill filled,
            // the same construction the mobile home shot
            // paints. The bare panel left the bottom band
            // plain ground with no divider, pill or labels.
            reports.push(capture_one(
                out_dir,
                &format!("communities-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.show_communities_for_shot(cx);
                        shell
                    })
                },
            )?);
        }
        for (scheme, scheme_slug) in [(Scheme::Light, "light"), (Scheme::Dark, "dark")] {
            reports.push(capture_one(
                out_dir,
                &format!("shell-message-menu-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.open_message_menu(crate::model::MessageId(3), cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-poll-event-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // The labelled demo group carries
                        // the poll and event fixtures, the
                        // poll's voters expanded.
                        shell.show_conversation(
                            crate::model::ChatId(2),
                            Some(crate::model::MessageId(14)),
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-row-menu-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.open_row_menu_for_shot(crate::model::ChatId(1), cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-poll-event-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // The same labelled fixtures in
                        // the portrait framing: the
                        // cards cap at the pane instead
                        // of outrunning it.
                        shell.show_conversation(
                            crate::model::ChatId(2),
                            Some(crate::model::MessageId(14)),
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-carousel-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // The seeded carousel stands
                        // two cards per row, each card
                        // painting its image tile over
                        // its title, body and label.
                        shell.show_conversation(
                            crate::model::ChatId(2),
                            Some(crate::model::MessageId(18)),
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-carousel-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // The same carousel in the
                        // portrait framing: the cards
                        // and their image tiles yield
                        // with the pane together.
                        shell.show_conversation(
                            crate::model::ChatId(2),
                            Some(crate::model::MessageId(18)),
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-select-chats-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.start_selection_for_shot(
                            &[crate::model::ChatId(1), crate::model::ChatId(3)],
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-message-info-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // The seeded own read message and
                        // its labelled demo receipt
                        // history, the panel's sections
                        // standing over the conversation.
                        shell.open_message_info_for_shot(crate::model::MessageId(2), cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-select-messages-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        // Picks on the bubbles the tail
                        // framing actually shows, so the
                        // filled discs and wash paint in
                        // the shot, not above the fold.
                        shell.start_message_selection_for_shot(
                            &[crate::model::MessageId(4), crate::model::MessageId(5)],
                            cx,
                        );
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("shell-reply-bar-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.arm_reply(crate::model::MessageId(3), cx);
                        shell
                    })
                },
            )?);
        }
        for (kind, slug, width) in ShotKind::ALL {
            for (scheme, scheme_slug) in [(Scheme::Light, "light"), (Scheme::Dark, "dark")] {
                let name = format!("{slug}-{scheme_slug}-desktop");
                reports.push(capture_one(out_dir, &name, width, 900.0, move |_, cx| {
                    cx.new(|cx| ShotView::new(kind, scheme, cx))
                })?);
            }
        }
        for (kind, slug, width) in ShotKind::ALL {
            if !kind.is_id_repaint() {
                continue;
            }
            for (scheme, scheme_slug) in [(Scheme::Light, "light"), (Scheme::Dark, "dark")] {
                let name = format!("{slug}-id-{scheme_slug}-desktop");
                reports.push(capture_one(out_dir, &name, width, 900.0, move |_, cx| {
                    cx.new(|cx| ShotView::with_locale(kind, scheme, Locale::Id, cx))
                })?);
            }
        }
        Ok(reports)
    }

    /// The settings family at the mobile 9:16 framing
    /// (405x720, dark): archived, the settings root, the
    /// scrolled settings root, the chats page and the
    /// profile editor, the five surfaces the frozen
    /// mobile reference frames pair against. The core set paints these at the 440 pt
    /// panel framing only, which cannot answer how the
    /// anatomy stands at phone width, so this set stands
    /// beside it without changing the core count. Each
    /// shot stands in the mobile framing the shell
    /// hands the panel in portrait mode, the portrait
    /// ground under the 405 pt list measure, never the
    /// desktop panel theme in a phone-sized window.
    /// The connect screen at the fullscreen and laptop
    /// matrix the Windows crop report named, light
    /// scheme, so each height tier paints at its real
    /// framing instead of the 1440x900 desktop shot.
    pub fn capture_connect_matrix_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (width, height) in
            [(1920.0, 1080.0), (1536.0, 864.0), (1280.0, 720.0), (1366.0, 768.0), (800.0, 600.0)]
        {
            let name = format!("connect-{}x{}", width as u32, height as u32);
            reports.push(capture_one(out_dir, &name, width, height, move |_, cx| {
                cx.new(|cx| {
                    let mut view = ShotView::new(ShotKind::Connect, Scheme::Light, cx);
                    view.window_width = width;
                    view.window_height = height;
                    view
                })
            })?);
        }
        Ok(reports)
    }

    pub fn capture_settings_mobile_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::Archived, "archived"),
            (ShotKind::Settings, "settings"),
            (ShotKind::SettingsChats, "settings-chats"),
            (ShotKind::SettingsProfile, "settings-profile"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(
            out_dir,
            "settings-scrolled-dark-mobile",
            405.0,
            720.0,
            |_, cx| cx.new(|cx| ShotView::mobile_settings_scrolled(Scheme::Dark, cx)),
        )?);
        Ok(reports)
    }

    /// The batch 143 near-item set at the mobile 9:16
    /// framing, dark: the Indonesian home and settings
    /// family for the anatomy diff against the frozen
    /// Indonesian reference frames, plus the English
    /// notifications page, the appearance door page and
    /// the primitives sheet, which carry no frozen pair
    /// and stand as paint proof only. Demo wording stays
    /// English; the Indonesian set paints the catalog
    /// chrome in Indonesian over the same demo rows.
    pub fn capture_near143_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(out_dir, "shell-id-dark-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| {
                let mut shell = shell::Shell::new(window, cx);
                shell.set_locale_for_shot(Locale::Id, cx);
                shell
            })
        })?);
        for (kind, slug) in [
            (ShotKind::Settings, "settings-id"),
            (ShotKind::SettingsChats, "settings-chats-id"),
            (ShotKind::Archived, "archived-id"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| {
                    cx.new(|cx| ShotView::mobile_locale(kind, Scheme::Dark, Locale::Id, cx))
                },
            )?);
        }
        for (kind, slug) in [
            (ShotKind::SettingsNotifications, "settings-notifications"),
            (ShotKind::SettingsCustomTheme, "settings-custom-theme"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(out_dir, "primitives-dark-desktop", 440.0, 900.0, |_, cx| {
            cx.new(|cx| ShotView::new(ShotKind::Primitives, Scheme::Dark, cx))
        })?);
        Ok(reports)
    }

    /// The shell and row state set at narrow windows:
    /// the English demo home with a parked draft row
    /// standing through the real shell at the window
    /// minimum, the single-pane band, just under the
    /// two-pane breakpoint and in the yielded two-pane
    /// band, then the emoji picker and a long toast at
    /// the window minimum. Paint proof for the narrow
    /// reflow rule, no frozen native pair.
    pub fn capture_shell_row144_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (name, width, height) in [
            ("shell-draft-dark-320", 320.0, 480.0),
            ("shell-draft-dark-480", 480.0, 600.0),
            ("shell-draft-dark-803", 803.0, 600.0),
            ("shell-draft-dark-900", 900.0, 700.0),
        ] {
            reports.push(capture_one(out_dir, name, width, height, |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_draft_for_shot(crate::model::ChatId(2), "Half typed weekend plans", cx);
                    shell
                })
            })?);
        }
        reports.push(capture_one(
            out_dir,
            "shell-emoji-picker-dark-320",
            320.0,
            480.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_conversation(crate::model::ChatId(1), None, cx);
                    shell.show_emoji_picker_for_shot(cx);
                    shell
                })
            },
        )?);
        reports.push(capture_one(out_dir, "shell-toast-dark-320", 320.0, 480.0, |window, cx| {
            cx.new(|cx| {
                let mut shell = shell::Shell::new(window, cx);
                shell.show_toast_for_shot(
                    "That action is not available in this session yet. \
                     Try again after reconnecting.",
                    cx,
                );
                shell
            })
        })?);
        Ok(reports)
    }

    /// The batch 144 appearance and glyph set at the
    /// mobile 9:16 framing, dark, English demo: the
    /// native Appearance page behind its root door, the
    /// app icon door page and the notifications page,
    /// none of which carries a frozen pair, plus the
    /// settings root and scrolled root whose row glyph
    /// ink stands unmasked against the frozen frames,
    /// and the scrolled root at a taller framing so the
    /// accessibility, language, help and advanced row
    /// glyphs past the 720 pt fold paint too. Paint
    /// proof only; no surface here ticks a parity item.
    pub fn capture_appearance144_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::SettingsAppearance, "settings-appearance"),
            (ShotKind::SettingsAppIcon, "settings-app-icon"),
            (ShotKind::SettingsNotifications, "settings-notifications"),
            (ShotKind::Settings, "settings"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(
            out_dir,
            "settings-scrolled-dark-mobile",
            405.0,
            720.0,
            |_, cx| cx.new(|cx| ShotView::mobile_settings_scrolled(Scheme::Dark, cx)),
        )?);
        reports.push(capture_one(
            out_dir,
            "settings-scrolled-tall-dark-mobile",
            405.0,
            1080.0,
            |_, cx| cx.new(|cx| ShotView::mobile_settings_scrolled(Scheme::Dark, cx)),
        )?);
        Ok(reports)
    }

    /// The batch 145 wired-door and reaction-row set
    /// at the mobile 9:16 framing, dark, English
    /// demo, painted through the real shell: the
    /// Lists, Broadcasts, QR code and Account doors
    /// behind their mobile root rows, and the home
    /// roster whose reacted last message keeps its
    /// preview line whole. Paint proof only; no
    /// surface here carries a frozen pair and no
    /// parity item ticks from it.
    pub fn capture_doors145_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (settings_deep::RootDoorKind::Lists, "settings-lists-door"),
            (settings_deep::RootDoorKind::Broadcasts, "settings-broadcasts-door"),
            (settings_deep::RootDoorKind::QrCode, "settings-qr-door"),
            (settings_deep::RootDoorKind::Account, "settings-account-door"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.show_settings_door_for_shot(kind, cx);
                        shell
                    })
                },
            )?);
        }
        reports.push(capture_one(
            out_dir,
            "home-reacted-row-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_reacted_row_for_shot(crate::model::ChatId(3), cx);
                    shell
                })
            },
        )?);
        Ok(reports)
    }

    /// The batch 146 near-item set at the mobile 9:16
    /// framing, dark, English demo: the communities
    /// home, and the home whose reacted
    /// last message keeps its preview line whole, the
    /// reaction row form. Paint proof beside the unit
    /// tests; no surface here ticks a parity item by
    /// itself.
    pub fn capture_near146_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(
            out_dir,
            "communities-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_communities_for_shot(cx);
                    shell
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "home-reacted-row-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_reacted_row_for_shot(crate::model::ChatId(3), cx);
                    shell
                })
            },
        )?);
        Ok(reports)
    }

    /// The batch 145 notifications and navbar glyph
    /// set at the mobile 9:16 framing, dark, English
    /// demo: the notifications page in its mobile row
    /// anatomy, and the two bottom navigation surfaces
    /// whose glyph zones the unmasked manifest diff
    /// reads per path against the frozen frames (home
    /// with the chats pill filled, communities with
    /// its own pill filled). Paint proof for the
    /// anatomy diff; no surface here ticks a parity
    /// item by itself.
    pub fn capture_notif145_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(
            out_dir,
            "settings-notifications-dark-mobile",
            405.0,
            720.0,
            |_, cx| {
                cx.new(|cx| ShotView::mobile(ShotKind::SettingsNotifications, Scheme::Dark, cx))
            },
        )?);
        reports.push(capture_one(out_dir, "shell-dark-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        reports.push(capture_one(
            out_dir,
            "communities-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_communities_for_shot(cx);
                    shell
                })
            },
        )?);
        Ok(reports)
    }

    /// The batch 146 shell pair, dark, English demo:
    /// the desktop frame whose reaction pill, rail badge
    /// and focus ring the lane repairs, and the mobile
    /// frame whose chip strip edge fade it repairs.
    /// Paint proof for the lane; no surface here ticks a
    /// parity item by itself.
    pub fn capture_shell146_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(out_dir, "shell-dark-desktop", 1440.0, 900.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        reports.push(capture_one(out_dir, "shell-dark-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        Ok(reports)
    }

    /// The batch 147 item 44 and 96 set at the mobile
    /// 9:16 framing, dark, English demo: the chat theme
    /// page drilled from Appearance, whose doodle and
    /// choose a photo rows now stand the mobile row
    /// anatomy, beside the Appearance, notifications
    /// and app icon pages, and the two bottom
    /// navigation surfaces whose updates and
    /// communities glyph zones the unmasked manifest
    /// diff reads per path against the frozen frames.
    /// Paint proof only; no surface here carries a
    /// frozen pair of its own and no parity item ticks
    /// from it.
    pub fn capture_lane147_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::SettingsWallpaper, "settings-wallpaper"),
            (ShotKind::SettingsAppearance, "settings-appearance"),
            (ShotKind::SettingsNotifications, "settings-notifications"),
            (ShotKind::SettingsAppIcon, "settings-app-icon"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(out_dir, "shell-dark-mobile", 405.0, 720.0, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?);
        reports.push(capture_one(
            out_dir,
            "communities-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_communities_for_shot(cx);
                    shell
                })
            },
        )?);
        Ok(reports)
    }

    /// The batch 147 chat row state set at the mobile
    /// 9:16 framing, dark, English demo, painted
    /// through the real shell: the plain home whose
    /// pinned rows, unread and mention badges and read
    /// ticks stand as the roster carries them, the
    /// home standing every row state at once (draft,
    /// pin, mute bell, grey muted badge, mention
    /// circle and a reacted last message with no row
    /// form), and the home standing one outgoing row
    /// per delivery rung (sending clock, sent,
    /// delivered, read and the failed cancel mark).
    /// Paint proof beside the row state tests; the
    /// frozen home frame carries the badge and tick
    /// seats alone, so no surface here ticks a parity
    /// item by itself.
    pub fn capture_rowstate147_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(
            out_dir,
            "shell-dark-mobile",
            405.0,
            720.0,
            |window, cx| cx.new(|cx| shell::Shell::new(window, cx)),
        )?);
        reports.push(capture_one(
            out_dir,
            "home-row-states-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_row_states_for_shot(cx);
                    shell
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "home-row-ticks-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_row_ticks_for_shot(cx);
                    shell
                })
            },
        )?);
        Ok(reports)
    }

    /// The batch 148 panel and emoji set, dark,
    /// English demo, painted through the real shell:
    /// the same seeded conversation, one message
    /// carrying a heart, a thumbs up and a joy face in
    /// its text with a heart and thumbs up reaction
    /// tally under it, at a medium 1100 pt window, the
    /// desktop 1440 pt window and a wide 1920 pt
    /// window. The list panel stands at the fixed
    /// native 440 pt in all three, so the conversation
    /// zone alone grows; the emoji in the bubble text
    /// and the pill paint from the color face.
    pub fn capture_lane148_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, width) in [
            ("shell-emoji-dark-medium", 1100.0),
            ("shell-emoji-dark-desktop", 1440.0),
            ("shell-emoji-dark-wide", 1920.0),
        ] {
            reports.push(capture_one(out_dir, slug, width, 900.0, |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_emoji_text_for_shot(cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }


    /// Batch 149 composer proof: the seeded draft stands
    /// three lines tall in the mobile pill and five lines
    /// tall on desktop, English dark, painted through the
    /// real shell so the grown pill and the send seat read
    /// as the conversation paints them.
    pub fn capture_lane149_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, width, height, draft) in [
            (
                "composer-multiline-dark-mobile",
                405.0,
                720.0,
                "Weekend plans are set\nBring the camera along\nSee you at seven",
            ),
            (
                "composer-multiline-dark-desktop",
                1440.0,
                900.0,
                "Weekend plans are set\nBring the camera along\nThe trail starts early\nPack water and snacks\nSee you at seven",
            ),
        ] {
            reports.push(capture_one(out_dir, slug, width, height, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_draft_for_shot(crate::model::ChatId(1), draft, cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 151 status and channels proof, items
    /// 50 to 58: the status feed, viewer, text
    /// composer and privacy page, then the channels
    /// list, directory, channel view, create page,
    /// admin page and report page, English dark at
    /// the mobile framing through the real shell, so
    /// each page paints the rows its backend read
    /// answers. The report frame paints its honest
    /// unavailable notice: no channel report stands
    /// in the backend contract.
    pub fn capture_status151_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, surface) in [
            ("status-list-dark-mobile", "feed"),
            ("status-viewer-dark-mobile", "viewer"),
            ("status-composer-dark-mobile", "composer"),
            ("status-privacy-dark-mobile", "privacy"),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_status_for_shot(surface, cx);
                    shell
                })
            })?);
        }
        for (slug, surface) in [
            ("channels-list-dark-mobile", "followed"),
            ("channels-directory-dark-mobile", "directory"),
            ("channel-view-dark-mobile", "view"),
            ("channel-create-dark-mobile", "create"),
            ("channel-admin-dark-mobile", "admin"),
            ("channel-report-dark-mobile", "report"),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_channels_for_shot(surface, cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 150 drawer proof: the contact root with
    /// its About section, the group root with its
    /// member rows and the group settings drill, English
    /// dark on desktop, painted through the real shell
    /// so the push drawer reads as the conversation
    /// paints it.
    pub fn capture_drawer150_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, chat, subpage) in [
            (
                "drawer-contact-dark-desktop",
                crate::model::ChatId(1),
                info_dock::InfoSubpage::Root,
            ),
            (
                "drawer-group-dark-desktop",
                crate::model::ChatId(2),
                info_dock::InfoSubpage::Root,
            ),
            (
                "drawer-group-settings-dark-desktop",
                crate::model::ChatId(2),
                info_dock::InfoSubpage::GroupSettings,
            ),
        ] {
            reports.push(capture_one(out_dir, slug, 1440.0, 900.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_info_drawer_for_shot(chat, subpage, cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 150 search and new-chat proof: global
    /// search results, the in-chat bar with its counter
    /// and steppers, the contact picker, the group
    /// participant picker, and the labels, starred and
    /// blocked pages, English dark at the mobile
    /// framing through the real shell, so each page
    /// paints the rows its backend read answers.
    pub fn capture_search150_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(
            out_dir,
            "global-search-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_search_page_for_shot(
                        crate::search::SearchPage::Global,
                        "Saturday",
                        cx,
                    );
                    shell
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "in-chat-search-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.open_in_chat_search_for_shot("the", cx);
                    shell
                })
            },
        )?);
        for (slug, page) in [
            ("new-chat-dark-mobile", crate::new_chat::NewChatPage::Picker),
            (
                "new-group-dark-mobile",
                crate::new_chat::NewChatPage::GroupParticipants,
            ),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_new_chat_page_for_shot(page.clone(), cx);
                    shell
                })
            })?);
        }
        for (slug, page) in [
            ("labels-dark-mobile", crate::search::SearchPage::Labels),
            ("starred-dark-mobile", crate::search::SearchPage::Starred),
            ("blocked-dark-mobile", crate::search::SearchPage::Blocked),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    if page == crate::search::SearchPage::Blocked {
                        shell.seed_blocked_for_shot(cx);
                    }
                    shell.show_search_page_for_shot(page.clone(), "", cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// The batch 150 settings set, items 43 to 45,
    /// dark, English demo: the account door, privacy
    /// and blocked pages, the chats, notifications
    /// and appearance pages, and the storage and
    /// help pages at the mobile 9:16 framing, plus
    /// the shortcuts dialog at its desktop framing.
    /// Paint proof beside the preference round-trip
    /// test; none of these pages carries a paired
    /// frozen surface, so no shot here ticks a parity
    /// item by itself.
    pub fn capture_settings150_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::SettingsAccount, "settings-account"),
            (ShotKind::SettingsPrivacy, "settings-privacy"),
            (ShotKind::Blocked, "settings-blocked"),
            (ShotKind::SettingsChats, "settings-chats"),
            (ShotKind::SettingsNotifications, "settings-notifications"),
            (ShotKind::SettingsAppearance, "settings-appearance"),
            (ShotKind::SettingsStorage, "settings-storage"),
            (ShotKind::SettingsHelp, "settings-help"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(
            out_dir,
            "settings-shortcuts-dark-desktop",
            1000.0,
            900.0,
            |_, cx| cx.new(|cx| ShotView::new(ShotKind::ShortcutsDialog, Scheme::Dark, cx)),
        )?);
        Ok(reports)
    }

    /// The batch 152 settings set, items 43 to 45
    /// and 101, dark English demo: the account,
    /// privacy and blocked pages, notifications,
    /// appearance and the chat theme wallpaper page
    /// the batch 150 set never stood, storage and
    /// help, each at the mobile 9:16 framing and the
    /// desktop 440 pt panel, the shortcuts dialog at
    /// its desktop framing, and the Advanced page
    /// with increase contrast standing, the theme
    /// strengthened the way the shell paints it when
    /// the switch stands on.
    pub fn capture_settings152_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::SettingsAccount, "settings-account152"),
            (ShotKind::SettingsPrivacy, "settings-privacy152"),
            (ShotKind::Blocked, "settings-blocked152"),
            (ShotKind::SettingsNotifications, "settings-notifications152"),
            (ShotKind::SettingsAppearance, "settings-appearance152"),
            (ShotKind::SettingsWallpaper, "settings-chat-theme152"),
            (ShotKind::SettingsStorage, "settings-storage152"),
            (ShotKind::SettingsHelp, "settings-help152"),
        ] {
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-mobile"),
                405.0,
                720.0,
                move |_, cx| cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx)),
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("{slug}-dark-desktop"),
                440.0,
                900.0,
                move |_, cx| cx.new(|cx| ShotView::new(kind, Scheme::Dark, cx)),
            )?);
        }
        reports.push(capture_one(
            out_dir,
            "settings-shortcuts152-dark-desktop",
            1000.0,
            900.0,
            |_, cx| cx.new(|cx| ShotView::new(ShotKind::ShortcutsDialog, Scheme::Dark, cx)),
        )?);
        for (slug, width, height, mobile) in [
            ("settings-advanced-contrast152-dark-mobile", 405.0, 720.0, true),
            ("settings-advanced-contrast152-dark-desktop", 440.0, 900.0, false),
        ] {
            reports.push(capture_one(out_dir, slug, width, height, move |_, cx| {
                cx.new(|cx| {
                    let mut view = if mobile {
                        ShotView::mobile(ShotKind::SettingsAdvanced, Scheme::Dark, cx)
                    } else {
                        ShotView::new(ShotKind::SettingsAdvanced, Scheme::Dark, cx)
                    };
                    view.settings_state.high_contrast = true;
                    view.theme = crate::a11y::high_contrast_theme(view.theme);
                    view
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 151 business and shell proof: the whole
    /// shell at desktop and narrow single-pane widths
    /// with its rail, the chat row menu and the list
    /// kebab standing over the list, a search matching
    /// nothing naming its query in the empty state,
    /// and the business tools, profile, catalog,
    /// product, cart, hours, away message and quick
    /// replies pages, English dark through the real
    /// shell so each page paints the rows its backend
    /// read answers.
    pub fn capture_business151_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, width) in [
            ("shell151-dark-desktop", 1440.0),
            ("shell151-dark-narrow", 700.0),
        ] {
            reports.push(capture_one(out_dir, slug, width, 900.0, |window, cx| {
                cx.new(|cx| shell::Shell::new(window, cx))
            })?);
        }
        reports.push(capture_one(
            out_dir,
            "row-menu151-dark-desktop",
            1440.0,
            900.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.open_row_menu_for_shot(crate::model::ChatId(1), cx);
                    shell
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "kebab151-dark-desktop",
            1440.0,
            900.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.open_kebab_for_shot(cx);
                    shell
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "empty-search151-dark-mobile",
            405.0,
            720.0,
            |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_empty_search_for_shot("zzzz-no-match", cx);
                    shell
                })
            },
        )?);
        for (slug, page) in [
            ("business-tools151-dark-desktop", business::BusinessPage::Tools),
            (
                "business-profile151-dark-desktop",
                business::BusinessPage::Profile,
            ),
            (
                "business-catalog151-dark-desktop",
                business::BusinessPage::Catalog,
            ),
            (
                "business-product151-dark-desktop",
                business::BusinessPage::ProductDetail,
            ),
            ("business-cart151-dark-desktop", business::BusinessPage::Cart),
            ("business-hours151-dark-desktop", business::BusinessPage::Hours),
            (
                "business-away151-dark-desktop",
                business::BusinessPage::AwayMessage,
            ),
            (
                "business-quick151-dark-desktop",
                business::BusinessPage::QuickReplies,
            ),
        ] {
            reports.push(capture_one(out_dir, slug, 1440.0, 900.0, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_business_page_for_shot(page, cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 153 report and orders proof, items 58
    /// and 83: the channel report page with its notice
    /// over the resting reason anatomy and the block
    /// and unfollow recourse, then the payments empty
    /// anatomy, the cart with its placement notice over
    /// the disabled pill, the orders list, and one
    /// order detail read whole, English dark at the
    /// mobile and desktop framings through the real
    /// shell. The frames paint the demo fixture; the
    /// contract audit behind them stands in PARITY,
    /// never on these pixels alone.
    pub fn capture_report_orders153_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (slug, width, height) in [
            ("channel-report153-dark-mobile", 405.0, 720.0),
            ("channel-report153-dark-desktop", 1440.0, 900.0),
        ] {
            reports.push(capture_one(out_dir, slug, width, height, |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_channels_for_shot("report", cx);
                    shell
                })
            })?);
        }
        for (slug, page, width, height) in [
            (
                "business-payments153-dark-mobile",
                business::BusinessPage::Payments,
                405.0,
                720.0,
            ),
            (
                "business-payments153-dark-desktop",
                business::BusinessPage::Payments,
                1440.0,
                900.0,
            ),
            (
                "business-cart153-dark-mobile",
                business::BusinessPage::Cart,
                405.0,
                720.0,
            ),
            (
                "business-orders153-dark-mobile",
                business::BusinessPage::Orders,
                405.0,
                720.0,
            ),
            (
                "business-order-detail153-dark-mobile",
                business::BusinessPage::OrderDetail,
                405.0,
                720.0,
            ),
        ] {
            reports.push(capture_one(out_dir, slug, width, height, move |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.show_business_page_for_shot(page, cx);
                    shell
                })
            })?);
        }
        Ok(reports)
    }

    /// Batch 152 live proof, items 28, 103, 105, 106
    /// and 109: the roster chat list, one conversation
    /// and the archived page at the mobile framing,
    /// then the row delivery ticks the receipt rungs
    /// settle at the mobile and desktop framings and
    /// the whole shell roster on desktop, English
    /// dark through the real shell and shot views.
    /// The frames paint the demo fixture; the live
    /// backing behind them stands on the recorded
    /// wire proof and the adapter tests, never on
    /// these pixels alone.
    pub fn capture_live152_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::ChatList, "chat-list152-dark-mobile"),
            (ShotKind::Conversation, "conversation152-dark-mobile"),
            (ShotKind::Archived, "archived152-dark-mobile"),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |_, cx| {
                cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx))
            })?);
        }
        for (slug, width, height) in [
            ("row-ticks152-dark-mobile", 405.0, 720.0),
            ("row-ticks152-dark-desktop", 1440.0, 900.0),
        ] {
            reports.push(capture_one(out_dir, slug, width, height, |window, cx| {
                cx.new(|cx| {
                    let mut shell = shell::Shell::new(window, cx);
                    shell.seed_row_ticks_for_shot(cx);
                    shell
                })
            })?);
        }
        reports.push(capture_one(
            out_dir,
            "roster152-dark-desktop",
            1440.0,
            900.0,
            |window, cx| cx.new(|cx| shell::Shell::new(window, cx)),
        )?);
        Ok(reports)
    }

    /// Batch 152 platform proof, items 86 to 99:
    /// the whole shell at desktop and mobile widths
    /// (the light scheme, the doodle ground, the
    /// avatar seats and the icon set painting
    /// together), then the connect card, the pair
    /// code tiles, the passkey gate, the account
    /// switcher, the crash dialog, the bug center,
    /// the update dialog and the floating primitives
    /// with their native shadow layers, English in
    /// both schemes so the light half stands beside
    /// the dark, never inferred from it.
    pub fn capture_platform152_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (scheme, scheme_slug) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
            reports.push(capture_one(
                out_dir,
                &format!("platform152-shell-{scheme_slug}-desktop"),
                1440.0,
                900.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("platform152-shell-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell
                    })
                },
            )?);
            for (kind, slug) in [
                (ShotKind::Connect, "connect"),
                (ShotKind::ConnectCode, "pair-code"),
                (ShotKind::ConnectPasskey, "passkey"),
                (ShotKind::AccountSwitcher, "accounts"),
                (ShotKind::CrashDialog, "crash"),
                (ShotKind::BugCenter, "bug-center"),
                (ShotKind::UpdateDialog, "update"),
            ] {
                reports.push(capture_one(
                    out_dir,
                    &format!("platform152-{slug}-{scheme_slug}-desktop"),
                    1440.0,
                    900.0,
                    move |_, cx| cx.new(|cx| ShotView::new(kind, scheme, cx)),
                )?);
            }
            reports.push(capture_one(
                out_dir,
                &format!("platform152-primitives-{scheme_slug}-desktop"),
                440.0,
                900.0,
                move |_, cx| cx.new(|cx| ShotView::new(ShotKind::Primitives, scheme, cx)),
            )?);
        }
        Ok(reports)
    }

    /// Batch 153 lane C proof, items 96 and 97: the
    /// shell at the mobile framing in both schemes,
    /// where the bottom bar stands the updates and
    /// communities glyphs at their measured seats, the
    /// communities surface beside it, and the demo
    /// group conversation with the poll's View votes
    /// expansion open, where the voter seats paint
    /// through the avatar facade whole. English dark
    /// and light through the real shell. The frames
    /// paint the demo fixture; the live voter identity
    /// and photo fetch behind the seat stand on the
    /// adapter and stamp tests, never on these pixels
    /// alone, and no frame here claims the phone icon
    /// forms item 96 still lacks an asset for.
    pub fn capture_icons153_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (scheme, scheme_slug) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
            reports.push(capture_one(
                out_dir,
                &format!("icons153-shell-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("icons153-communities-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.show_communities_for_shot(cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("icons153-poll-voters-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.show_conversation(
                            crate::model::ChatId(2),
                            Some(crate::model::MessageId(14)),
                            cx,
                        );
                        shell
                    })
                },
            )?);
        }
        Ok(reports)
    }

    /// Batch 154 proof, item 96: the shell and the
    /// communities surface at the mobile framing in both
    /// schemes, where the bottom bar stands the Updates
    /// and Communities marks through the phone glyph
    /// slots. Both slots stand empty after the shape
    /// search over the repo, frozen WDS and official
    /// Material assets, so the frames paint the measured
    /// best fallback, the standing WDS asset whole, at
    /// the batch 145 seats: Communities resting on the
    /// shell frame and filled on its own surface, Updates
    /// resting on both. English demo fixture; no frame
    /// here claims the phone forms item 96 still lacks an
    /// asset for.
    pub fn capture_icons154_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (scheme, scheme_slug) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
            reports.push(capture_one(
                out_dir,
                &format!("icons154-shell-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell
                    })
                },
            )?);
            reports.push(capture_one(
                out_dir,
                &format!("icons154-communities-{scheme_slug}-mobile"),
                405.0,
                720.0,
                move |window, cx| {
                    cx.new(|cx| {
                        let mut shell = shell::Shell::new(window, cx);
                        shell.set_scheme(scheme, cx);
                        shell.show_communities_for_shot(cx);
                        shell
                    })
                },
            )?);
        }
        Ok(reports)
    }

    /// CPU headless frame proxy for the mobile home
    /// surface: one shell window at the 405x720
    /// framing, warmed up, then repainted and
    /// rasterized on the CPU for `samples` frames.
    /// Each report carries the scene build (element
    /// build, layout, paint into the headless
    /// renderer) and the CPU raster of the captured
    /// scene, PNG encoding left out of the raster
    /// leg and paid once on the last frame, which
    /// lands in `out_dir` for a byte comparison
    /// against the standing capture. This is a CPU
    /// proxy only: no GPU adapter, display tick or
    /// presented cadence stands behind it, and a
    /// real GPU frame time stays UNVERIFIED until a
    /// window on GPU hardware runs the frame probe.

    /// Batch 151 communities and calls proof, items
    /// 61 to 66, English dark at the mobile 9:16
    /// framing: the community home, create page and
    /// join dialog, the calls list in its portrait
    /// construction with the favorites section over
    /// recent, the full favorites page, one peer's
    /// history detail, the dialpad, the call-link
    /// create, join and send dialogs, and the call
    /// stage incoming, outgoing ringing and active.
    /// The stage frames paint the demo fixture call;
    /// they prove the stage anatomy paints, never
    /// that live call media flows.
    pub fn capture_community151_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        for (kind, slug) in [
            (ShotKind::CommunityHome, "community-home-dark-mobile"),
            (ShotKind::CommunityCreate, "community-create-dark-mobile"),
            (ShotKind::Calls, "calls-dark-mobile"),
            (ShotKind::CallDialpad, "call-dialpad-dark-mobile"),
            (ShotKind::CallLinkCreate, "call-link-create-dark-mobile"),
            (ShotKind::CallLinkJoin, "call-link-join-dark-mobile"),
            (ShotKind::CallLinkSend, "call-link-send-dark-mobile"),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |_, cx| {
                cx.new(|cx| ShotView::mobile(kind, Scheme::Dark, cx))
            })?);
        }
        reports.push(capture_one(
            out_dir,
            "community-join-dark-mobile",
            405.0,
            720.0,
            |_, cx| {
                cx.new(|cx| {
                    let mut view = ShotView::mobile(ShotKind::Communities, Scheme::Dark, cx);
                    view.communities_state.sheet = communities::Sheet::JoinLink;
                    view.communities_state.join_link =
                        "https://chat.whatsapp.com/shot-fixture".to_owned();
                    view
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "calls-favorites-dark-mobile",
            405.0,
            720.0,
            |_, cx| {
                cx.new(|cx| {
                    let mut view = ShotView::mobile(ShotKind::Calls, Scheme::Dark, cx);
                    view.calls_state.page = calls::CallsPage::FavoritesAll;
                    view
                })
            },
        )?);
        reports.push(capture_one(
            out_dir,
            "calls-history-detail-dark-mobile",
            405.0,
            720.0,
            |_, cx| {
                cx.new(|cx| {
                    let mut view = ShotView::mobile(ShotKind::Calls, Scheme::Dark, cx);
                    if let Some(entry) = view.call_history.first() {
                        view.calls_state.page = calls::CallsPage::HistoryDetail {
                            peer_id: entry.peer_id.clone(),
                        };
                    }
                    view
                })
            },
        )?);
        for (slug, phase, outgoing) in [
            ("call-stage-incoming-dark-mobile", calls::CallPhase::Incoming, false),
            ("call-stage-ringing-dark-mobile", calls::CallPhase::Ringing, true),
            ("call-stage-active-dark-mobile", calls::CallPhase::Active, true),
        ] {
            reports.push(capture_one(out_dir, slug, 405.0, 720.0, move |_, cx| {
                cx.new(|cx| {
                    let mut view = ShotView::mobile(ShotKind::CallStage, Scheme::Dark, cx);
                    if let Some(call) = view.calls_state.active.as_mut() {
                        call.phase = phase;
                        call.shape.outgoing = outgoing;
                        if phase != calls::CallPhase::Active {
                            call.seconds = 0;
                            call.connected = false;
                        }
                    }
                    view
                })
            })?);
        }
        Ok(reports)
    }

    /// CPU headless frame proxy for the mobile home
    /// surface: one shell window at the 405x720
    /// framing, warmed up, then repainted and
    /// rasterized on the CPU for `samples` frames.
    /// Each report carries the scene build (element
    /// build, layout, paint into the headless
    /// renderer) and the CPU raster of the captured
    /// scene, PNG encoding left out of the raster
    /// leg and paid once on the last frame, which
    /// lands in `out_dir` for a byte comparison
    /// against the standing capture. This is a CPU
    /// proxy only: no GPU adapter, display tick or
    /// presented cadence stands behind it, and a
    /// real GPU frame time stays UNVERIFIED until a
    /// window on GPU hardware runs the frame probe.

    pub fn capture_mobile_frame_proxy(
        out_dir: &Path,
        samples: usize,
    ) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let stats = Arc::new(Mutex::new(SceneStats::default()));
        let factory_stats = Arc::clone(&stats);
        let text_system = Arc::new(gpui_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), move || {
            Some(Box::new(CpuHeadlessRenderer {
                atlas: Arc::new(CpuAtlas::new()),
                stats: Arc::clone(&factory_stats),
            }) as Box<dyn gpui::PlatformHeadlessRenderer>)
        });
        cx.update(|cx| {
            crate::text_font::register(cx);
            crate::emoji_font::register(cx);
            shell::register(cx);
        });
        let window = cx.open_window(size(px(405.0), px(720.0)), |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })?;
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(32));
        cx.run_until_parked();
        let mut reports = Vec::new();
        for frame in 0..samples + 3 {
            let scene_started = std::time::Instant::now();
            let _ = cx.update_window(window.into(), |_, window, _| window.refresh());
            cx.run_until_parked();
            let scene_build = scene_started.elapsed();
            let raster_started = std::time::Instant::now();
            let image = cx.capture_screenshot(window.into())?;
            let raster = raster_started.elapsed();
            if frame < 3 {
                continue;
            }
            let pixels = pixel_stats(&image);
            let path = out_dir.join("shell-dark-mobile-proxy.png");
            if frame == samples + 2 {
                image.save(&path)?;
            }
            let file_bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            let scene = stats.lock().map(|slot| *slot).unwrap_or_default();
            reports.push(ShotReport {
                name: format!("shell-dark-mobile-proxy-{frame}"),
                path,
                file_bytes,
                scene,
                pixels,
                scene_build,
                raster,
            });
        }
        Ok(reports)
    }

    /// The business tools home dark in English at the
    /// mobile 9:16 framing (405x720) and the desktop
    /// 440 pt panel (440x900): the frozen
    /// business-home pair stood prepared without a
    /// capture while the core set painted the surface
    /// at the panel framing only, so the phone-width
    /// construction had no shot at all. The mobile
    /// shot stands in the framing the shell hands the
    /// panel in portrait mode, the portrait ground
    /// under the 405 pt list measure.
    pub fn capture_business_home_shots(out_dir: &Path) -> gpui::Result<Vec<ShotReport>> {
        std::fs::create_dir_all(out_dir)?;
        let mut reports = Vec::new();
        reports.push(capture_one(
            out_dir,
            "business-dark-mobile",
            405.0,
            720.0,
            |_, cx| cx.new(|cx| ShotView::mobile(ShotKind::Business, Scheme::Dark, cx)),
        )?);
        reports.push(capture_one(
            out_dir,
            "business-dark-desktop",
            440.0,
            900.0,
            |_, cx| cx.new(|cx| ShotView::new(ShotKind::Business, Scheme::Dark, cx)),
        )?);
        Ok(reports)
    }
    /// A probe entity that paints the editor once and
    /// records the focus stops that paint registered,
    /// so a test can lock the painted Tab order itself
    /// instead of a hand-built stop list.
    #[cfg(test)]
    struct EditorProbe {
        editor: photo_editor::PhotoEditor,
        stops: Arc<Mutex<Vec<(String, String)>>>,
    }

    #[cfg(test)]
    impl Render for EditorProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let sticker_scroll = gpui::ScrollHandle::new();
            let props = photo_editor::EditorProps {
                theme: Theme::for_scheme(Scheme::Dark),
                locale: Locale::En,
                editor: &self.editor,
                hd: false,
                text_focused: false,
                focused_stop: Some("photo-editor-close"),
                sticker_thumbs: &[],
                sticker_scroll: &sticker_scroll,
                window: (1440.0, 900.0),
            };
            fn ignore(_: &mut EditorProbe, _: EditorAction, _: &mut Context<EditorProbe>) {}
            let (element, stops) =
                photo_editor::collect_focus_stops(|| photo_editor::render(&props, cx, ignore));
            *self.stops.lock().expect("probe stops") =
                stops
                    .into_iter()
                    .map(|stop| (stop.id.to_string(), stop.label.to_string()))
                    .collect();
            element
        }
    }

    /// Paint `editor` in a headless window and answer
    /// the focus stops the paint registered, in order.
    #[cfg(test)]
    pub(crate) fn editor_painted_focus_stops(
        editor: photo_editor::PhotoEditor,
    ) -> Vec<(String, String)> {
        let stops = Arc::new(Mutex::new(Vec::new()));
        let probe_stops = Arc::clone(&stops);
        let text_system = Arc::new(gpui_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), move || {
            Some(Box::new(CpuHeadlessRenderer {
                atlas: Arc::new(CpuAtlas::new()),
                stats: Arc::new(Mutex::new(SceneStats::default())),
            }) as Box<dyn gpui::PlatformHeadlessRenderer>)
        });
        cx.update(shell::register);
        let window = cx
            .open_window(size(px(1440.0), px(900.0)), move |_, cx| {
                cx.new(|_| EditorProbe { editor, stops: probe_stops })
            })
            .expect("probe window opens");
        cx.run_until_parked();
        let _ = cx.update_window(window.into(), |_, window, _| window.refresh());
        cx.run_until_parked();
        let painted = stops.lock().expect("probe stops").clone();
        painted
    }

    /// A probe entity that paints the staged tray once
    /// and records the focus stops that paint
    /// registered, so a test can lock the painted Tab
    /// order itself instead of a hand-built stop list.
    #[cfg(test)]
    struct TrayProbe {
        items: Vec<media::StagedItem>,
        sending: bool,
        stops: Arc<Mutex<Vec<media::StagedFocusStop>>>,
    }

    #[cfg(test)]
    impl Render for TrayProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entries: Vec<StagedFixtureEntry> = self
                .items
                .iter()
                .cloned()
                .map(|item| StagedFixtureEntry { item })
                .collect();
            let props = media::StagedProps {
                theme: Theme::for_scheme(Scheme::Dark),
                locale: Locale::En,
                items: &entries[..],
                caption: "",
                sending: self.sending,
                caption_focused: false,
                focused_stop: None,
            };
            fn ignore(_: &mut TrayProbe, _: MediaAction, _: &mut Context<TrayProbe>) {}
            let (element, stops) =
                media::collect_staged_focus_stops(|| media::render_staged(&props, cx, ignore));
            *self.stops.lock().expect("probe stops") = stops;
            element
        }
    }

    /// Paint the staged tray in a headless window and
    /// answer the focus stops the paint registered, in
    /// order.
    #[cfg(test)]
    pub(crate) fn tray_painted_focus_stops(
        items: Vec<media::StagedItem>,
        sending: bool,
    ) -> Vec<media::StagedFocusStop> {
        let stops = Arc::new(Mutex::new(Vec::new()));
        let probe_stops = Arc::clone(&stops);
        let text_system = Arc::new(gpui_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), move || {
            Some(Box::new(CpuHeadlessRenderer {
                atlas: Arc::new(CpuAtlas::new()),
                stats: Arc::new(Mutex::new(SceneStats::default())),
            }) as Box<dyn gpui::PlatformHeadlessRenderer>)
        });
        cx.update(shell::register);
        let window = cx
            .open_window(size(px(800.0), px(600.0)), move |_, cx| {
                cx.new(|_| TrayProbe { items, sending, stops: probe_stops })
            })
            .expect("probe window opens");
        cx.run_until_parked();
        let _ = cx.update_window(window.into(), |_, window, _| window.refresh());
        cx.run_until_parked();
        let painted = stops.lock().expect("probe stops").clone();
        painted
    }
}

#[cfg(all(feature = "headless-shots", target_os = "linux"))]
pub use driver::{
    capture_appearance144_shots, capture_business_home_shots, capture_connect_matrix_shots,
    capture_core_shots, capture_doors145_shots, capture_drawer150_shots, capture_lane147_shots,
    capture_business151_shots, capture_lane148_shots, capture_lane149_shots,
    capture_status151_shots, capture_platform152_shots,
    capture_community151_shots, capture_icons153_shots, capture_icons154_shots,
    capture_live152_shots, capture_mobile_frame_proxy, capture_report_orders153_shots,
    capture_near143_shots, capture_near146_shots, capture_notif145_shots,
    capture_rowstate147_shots, capture_search150_shots, capture_settings150_shots, capture_settings152_shots,
    capture_settings_mobile_shots, capture_shell146_shots, capture_shell_row144_shots,
};
#[cfg(all(test, feature = "headless-shots", target_os = "linux"))]
use driver::{editor_painted_focus_stops, tray_painted_focus_stops};

#[cfg(all(test, feature = "headless-shots", target_os = "linux"))]
mod capture_tests {
    use super::{
        capture_appearance144_shots, capture_business_home_shots, capture_connect_matrix_shots,
        capture_core_shots, capture_doors145_shots, capture_drawer150_shots, capture_lane147_shots,
        capture_business151_shots, capture_lane148_shots, capture_lane149_shots,
        capture_status151_shots, capture_platform152_shots, capture_mobile_frame_proxy,
        capture_community151_shots, capture_icons153_shots, capture_icons154_shots,
        capture_live152_shots,
        capture_report_orders153_shots,
        capture_near143_shots, capture_near146_shots, capture_notif145_shots,
        capture_rowstate147_shots, capture_search150_shots, capture_settings150_shots, capture_settings152_shots,
        capture_settings_mobile_shots, capture_shell146_shots, capture_shell_row144_shots,
        editor_painted_focus_stops, tray_painted_focus_stops,
    };

    /// The editor's painted focus stops in painted
    /// order, collected from a real render per tool:
    /// toolbar (disabled undo and redo absent), tools,
    /// Delete for a selected element, then the active
    /// tool's controls. A registration reorder in the
    /// render fails here, not in a hand-built list.
    #[test]
    fn editor_painted_focus_stops_walk_in_painted_order() {
        use crate::photo_editor::{EditorTool, PhotoEditor};
        let bare = |stickers: Vec<(std::path::PathBuf, f32)>| {
            PhotoEditor::new(
                1,
                crate::model::ChatId(1),
                image::DynamicImage::new_rgb8(8, 8),
                stickers,
            )
        };
        let ids = |editor: PhotoEditor| {
            editor_painted_focus_stops(editor).into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        };
        let toolbar = [
            "photo-editor-close",
            "photo-editor-hd",
            "photo-editor-rotate",
            "photo-editor-cancel",
            "photo-editor-apply",
            "photo-editor-tool-0",
            "photo-editor-tool-1",
            "photo-editor-tool-2",
            "photo-editor-tool-3",
        ];
        let mut crop: Vec<String> = toolbar.iter().map(|id| (*id).to_owned()).collect();
        crop.extend((0..7).map(|index| format!("photo-editor-aspect-{index}")));
        assert_eq!(ids(bare(Vec::new())), crop, "crop stops, undo and redo disabled absent");

        let mut pen = bare(Vec::new());
        pen.rotate();
        pen.select_tool(EditorTool::Pen);
        let mut want: Vec<String> = toolbar.iter().map(|id| (*id).to_owned()).collect();
        want.insert(2, "photo-editor-undo".to_owned());
        want.extend((0..8).map(|index| format!("photo-editor-color-{index}")));
        want.extend((0..3).map(|index| format!("photo-editor-pen-width-{index}")));
        assert_eq!(ids(pen), want, "pen stops with undo standing");

        let mut text = bare(Vec::new());
        text.select_tool(EditorTool::Text);
        text.text_draft = "hi".to_owned();
        assert!(text.add_text());
        let mut want: Vec<String> = toolbar.iter().map(|id| (*id).to_owned()).collect();
        want.insert(2, "photo-editor-undo".to_owned());
        want.push("photo-editor-delete-element".to_owned());
        want.extend((0..8).map(|index| format!("photo-editor-color-{index}")));
        want.extend((0..3).map(|index| format!("photo-editor-text-size-{index}")));
        want.push("photo-editor-text-draft".to_owned());
        want.push("photo-editor-add-text".to_owned());
        assert_eq!(ids(text), want, "text stops in painted order, field before Add");

        let mut sticker = bare(vec![
            (std::path::PathBuf::from("/packs/wave.png"), 1.0),
            (std::path::PathBuf::from("/packs/nod.png"), 1.0),
        ]);
        sticker.select_tool(EditorTool::Sticker);
        let stops = editor_painted_focus_stops(sticker);
        let mut want: Vec<String> = toolbar.iter().map(|id| (*id).to_owned()).collect();
        want.push("photo-editor-sticker-0".to_owned());
        want.push("photo-editor-sticker-1".to_owned());
        assert_eq!(
            stops.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            want,
            "sticker stops after the tools"
        );
        assert_eq!(stops[9].1, "wave", "tiles announce by file stem");
        assert_eq!(stops[10].1, "nod");
    }

    /// The mobile home CPU frame proxy: twenty
    /// warmed repaint and CPU raster frames at
    /// 810x1440 device pixels, median and p95
    /// printed per leg. Ignored by default for the
    /// same reason as the capture runs; the numbers
    /// are a CPU headless proxy, never a GPU frame
    /// time, which stays UNVERIFIED without GPU
    /// hardware behind a real window.
    #[test]
    #[ignore = "writes a parity PNG; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_mobile_cpu_frame_proxy() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_mobile_frame_proxy(&out_dir, 20).expect("mobile frame proxy");
        assert_eq!(reports.len(), 20);
        for report in &reports {
            assert_eq!((report.pixels.width, report.pixels.height), (810, 1440));
            assert!(report.pixels.looks_painted(), "blank frame: {}", report.summary());
        }
        let leg = |pick: fn(&super::ShotReport) -> f64| {
            let mut ms: Vec<f64> = reports.iter().map(pick).collect();
            ms.sort_by(f64::total_cmp);
            (ms[ms.len() / 2], ms[(ms.len() * 95).div_ceil(100) - 1], ms[ms.len() - 1])
        };
        let (scene_med, scene_p95, scene_max) =
            leg(|report| report.scene_build.as_secs_f64() * 1000.0);
        let (raster_med, raster_p95, raster_max) =
            leg(|report| report.raster.as_secs_f64() * 1000.0);
        let (total_med, total_p95, total_max) = leg(|report| {
            (report.scene_build + report.raster).as_secs_f64() * 1000.0
        });
        println!(
            "cpu_frame_proxy samples=20 scene_build_ms median={scene_med:.3} p95={scene_p95:.3} max={scene_max:.3}"
        );
        println!(
            "cpu_frame_proxy samples=20 raster_ms median={raster_med:.3} p95={raster_p95:.3} max={raster_max:.3}"
        );
        println!(
            "cpu_frame_proxy samples=20 total_ms median={total_med:.3} p95={total_p95:.3} max={total_max:.3}"
        );
        println!("cpu_frame_proxy gpu=UNVERIFIED no GPU adapter behind the headless renderer");
    }

    /// The settings family at the mobile 9:16 framing,
    /// the frozen-reference diff pair set. Ignored by
    /// default for the same reason as the core run; every
    /// shot must prove it painted at 810x1440 device
    /// pixels.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_settings_mobile_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_settings_mobile_shots(&out_dir).expect("settings mobile capture");
        assert_eq!(reports.len(), 5);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "mobile framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 143 near-item set. Ignored by default
    /// for the same reason as the core run; the mobile
    /// shots prove 810x1440 and the primitives sheet
    /// its 880x1800 panel framing, every shot painted
    /// with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_near143_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_near143_shots(&out_dir).expect("near143 capture");
        assert_eq!(reports.len(), 7);
        for report in &reports {
            println!("{}", report.summary());
            let want = if report.name == "primitives-dark-desktop" {
                (880, 1800)
            } else {
                (810, 1440)
            };
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                want,
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The shell and draft row set at narrow windows.
    /// Ignored by default for the same reason as the
    /// core run; each shot must prove it painted at
    /// twice its declared logical framing.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_shell_row144_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_shell_row144_shots(&out_dir).expect("shell row144 capture");
        assert_eq!(reports.len(), 6);
        let want = [
            ("shell-draft-dark-320", 640, 960),
            ("shell-draft-dark-480", 960, 1200),
            ("shell-draft-dark-803", 1606, 1200),
            ("shell-draft-dark-900", 1800, 1400),
            ("shell-emoji-picker-dark-320", 640, 960),
            ("shell-toast-dark-320", 640, 960),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 144 appearance and glyph set, ignored
    /// by default for the same reason as the core run;
    /// the mobile shots prove 810x1440 and the tall
    /// scrolled root its 810x2160 framing, every shot
    /// painted with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_appearance144_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_appearance144_shots(&out_dir).expect("appearance144 capture");
        assert_eq!(reports.len(), 6);
        for report in &reports {
            println!("{}", report.summary());
            let want = if report.name == "settings-scrolled-tall-dark-mobile" {
                (810, 2160)
            } else {
                (810, 1440)
            };
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                want,
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 145 wired-door and reaction-row
    /// set, ignored by default for the same reason
    /// as the core run; the five mobile shots prove
    /// 810x1440, every shot painted with no missing
    /// tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_doors145_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_doors145_shots(&out_dir).expect("doors145 capture");
        assert_eq!(reports.len(), 5);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 146 near-item set, ignored by
    /// default for the same reason as the core run;
    /// both mobile shots prove 810x1440, painted,
    /// with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_near146_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_near146_shots(&out_dir).expect("near146 capture");
        assert_eq!(reports.len(), 2);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 145 notifications and navbar glyph
    /// set, ignored by default for the same reason as
    /// the core run; every shot proves its 810x1440
    /// framing, painted, with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_notif145_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_notif145_shots(&out_dir).expect("notif145 capture");
        assert_eq!(reports.len(), 3);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 146 shell pair, ignored by default for
    /// the same reason as the core run; each shot proves
    /// its framing, painted, with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_shell146_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_shell146_shots(&out_dir).expect("shell146 capture");
        assert_eq!(reports.len(), 2);
        let want = [("shell-dark-desktop", 2880, 1800), ("shell-dark-mobile", 810, 1440)];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 147 item 44 and 96 set, ignored by
    /// default for the same reason as the core run;
    /// every shot proves its 810x1440 framing, painted,
    /// with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_lane147_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_lane147_shots(&out_dir).expect("lane147 capture");
        assert_eq!(reports.len(), 6);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 147 chat row state set, ignored by
    /// default for the same reason as the core run;
    /// every shot proves its 810x1440 framing,
    /// painted, with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_rowstate147_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_rowstate147_shots(&out_dir).expect("rowstate147 capture");
        assert_eq!(reports.len(), 3);
        for report in &reports {
            println!("{}", report.summary());
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 148 panel and emoji set at the medium,
    /// desktop and wide framings, dark, English demo.
    /// Ignored by default for the same reason as the
    /// core run; each shot proves its framing, painted,
    /// with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_lane148_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_lane148_shots(&out_dir).expect("lane148 capture");
        assert_eq!(reports.len(), 3);
        let want = [
            ("shell-emoji-dark-medium", 2200, 1800),
            ("shell-emoji-dark-desktop", 2880, 1800),
            ("shell-emoji-dark-wide", 3840, 1800),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }


    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_lane149_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_lane149_shots(&out_dir).expect("lane149 capture");
        assert_eq!(reports.len(), 2);
        let want = [
            ("composer-multiline-dark-mobile", 810, 1440),
            ("composer-multiline-dark-desktop", 2880, 1800),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_status151_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_status151_shots(&out_dir).expect("lane151 capture");
        assert_eq!(reports.len(), 10);
        let want = [
            "status-list-dark-mobile",
            "status-viewer-dark-mobile",
            "status-composer-dark-mobile",
            "status-privacy-dark-mobile",
            "channels-list-dark-mobile",
            "channels-directory-dark-mobile",
            "channel-view-dark-mobile",
            "channel-create-dark-mobile",
            "channel-admin-dark-mobile",
            "channel-report-dark-mobile",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }


    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_business151_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_business151_shots(&out_dir).expect("lane151 capture");
        assert_eq!(reports.len(), 13);
        let want = [
            ("shell151-dark-desktop", 2880, 1800),
            ("shell151-dark-narrow", 1400, 1800),
            ("row-menu151-dark-desktop", 2880, 1800),
            ("kebab151-dark-desktop", 2880, 1800),
            ("empty-search151-dark-mobile", 810, 1440),
            ("business-tools151-dark-desktop", 2880, 1800),
            ("business-profile151-dark-desktop", 2880, 1800),
            ("business-catalog151-dark-desktop", 2880, 1800),
            ("business-product151-dark-desktop", 2880, 1800),
            ("business-cart151-dark-desktop", 2880, 1800),
            ("business-hours151-dark-desktop", 2880, 1800),
            ("business-away151-dark-desktop", 2880, 1800),
            ("business-quick151-dark-desktop", 2880, 1800),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }


    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_report_orders153_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_report_orders153_shots(&out_dir).expect("lane153 capture");
        assert_eq!(reports.len(), 7);
        let want = [
            ("channel-report153-dark-mobile", 810, 1440),
            ("channel-report153-dark-desktop", 2880, 1800),
            ("business-payments153-dark-mobile", 810, 1440),
            ("business-payments153-dark-desktop", 2880, 1800),
            ("business-cart153-dark-mobile", 810, 1440),
            ("business-orders153-dark-mobile", 810, 1440),
            ("business-order-detail153-dark-mobile", 810, 1440),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }


    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_platform152_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_platform152_shots(&out_dir).expect("platform152 capture");
        assert_eq!(reports.len(), 20);
        let mut want = Vec::new();
        for scheme in ["dark", "light"] {
            want.push((format!("platform152-shell-{scheme}-desktop"), 2880, 1800));
            want.push((format!("platform152-shell-{scheme}-mobile"), 810, 1440));
            for slug in [
                "connect",
                "pair-code",
                "passkey",
                "accounts",
                "crash",
                "bug-center",
                "update",
            ] {
                want.push((format!("platform152-{slug}-{scheme}-desktop"), 2880, 1800));
            }
            want.push((format!("platform152-primitives-{scheme}-desktop"), 880, 1800));
        }
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_drawer150_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_drawer150_shots(&out_dir).expect("drawer150 capture");
        assert_eq!(reports.len(), 3);
        let want = [
            "drawer-contact-dark-desktop",
            "drawer-group-dark-desktop",
            "drawer-group-settings-dark-desktop",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (2880, 1800),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_search150_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_search150_shots(&out_dir).expect("search150 capture");
        assert_eq!(reports.len(), 7);
        let want = [
            "global-search-dark-mobile",
            "in-chat-search-dark-mobile",
            "new-chat-dark-mobile",
            "new-group-dark-mobile",
            "labels-dark-mobile",
            "starred-dark-mobile",
            "blocked-dark-mobile",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 150 settings surfaces, items 43 to
    /// 45, dark English: the account, privacy,
    /// blocked, chats, notifications, appearance,
    /// storage and help pages at the mobile framing
    /// and the shortcuts dialog at its desktop
    /// framing. Ignored by default for the same
    /// reason as the core run; each shot must prove
    /// it painted at its declared device pixels.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_settings150_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_settings150_shots(&out_dir).expect("settings150 capture");
        assert_eq!(reports.len(), 9);
        let want = [
            ("settings-account-dark-mobile", 810, 1440),
            ("settings-privacy-dark-mobile", 810, 1440),
            ("settings-blocked-dark-mobile", 810, 1440),
            ("settings-chats-dark-mobile", 810, 1440),
            ("settings-notifications-dark-mobile", 810, 1440),
            ("settings-appearance-dark-mobile", 810, 1440),
            ("settings-storage-dark-mobile", 810, 1440),
            ("settings-help-dark-mobile", 810, 1440),
            ("settings-shortcuts-dark-desktop", 2000, 1800),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 152 settings surfaces, items 43
    /// to 45 and 101, dark English: account,
    /// privacy, blocked, notifications, appearance,
    /// chat theme, storage and help at the mobile
    /// and desktop panel framings, the shortcuts
    /// dialog on desktop, and Advanced with
    /// increase contrast standing at both framings.
    /// Ignored by default for the same reason as
    /// the core run; each shot must prove it
    /// painted at its declared device pixels.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_settings152_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_settings152_shots(&out_dir).expect("settings152 capture");
        assert_eq!(reports.len(), 19);
        let mut want: Vec<(String, u32, u32)> = Vec::new();
        for slug in [
            "settings-account152",
            "settings-privacy152",
            "settings-blocked152",
            "settings-notifications152",
            "settings-appearance152",
            "settings-chat-theme152",
            "settings-storage152",
            "settings-help152",
        ] {
            want.push((format!("{slug}-dark-mobile"), 810, 1440));
            want.push((format!("{slug}-dark-desktop"), 880, 1800));
        }
        want.push(("settings-shortcuts152-dark-desktop".to_owned(), 2000, 1800));
        want.push((
            "settings-advanced-contrast152-dark-mobile".to_owned(),
            810,
            1440,
        ));
        want.push((
            "settings-advanced-contrast152-dark-desktop".to_owned(),
            880,
            1800,
        ));
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 151 communities and calls set,
    /// items 61 to 66, English dark at the mobile
    /// framing. Ignored by default for the same
    /// reason as the core run; each shot must prove
    /// it painted at 810x1440 device pixels with no
    /// missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_community151_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_community151_shots(&out_dir).expect("lane151 capture");
        assert_eq!(reports.len(), 13);
        let want = [
            "community-home-dark-mobile",
            "community-create-dark-mobile",
            "calls-dark-mobile",
            "call-dialpad-dark-mobile",
            "call-link-create-dark-mobile",
            "call-link-join-dark-mobile",
            "call-link-send-dark-mobile",
            "community-join-dark-mobile",
            "calls-favorites-dark-mobile",
            "calls-history-detail-dark-mobile",
            "call-stage-incoming-dark-mobile",
            "call-stage-ringing-dark-mobile",
            "call-stage-active-dark-mobile",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The batch 152 live set, items 28, 103, 105,
    /// 106 and 109, English dark. Ignored by default
    /// for the same reason as the core run; each shot
    /// must prove it painted at its declared device
    /// pixels with no missing tiles.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_live152_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_live152_shots(&out_dir).expect("live152 capture");
        assert_eq!(reports.len(), 6);
        let want = [
            ("chat-list152-dark-mobile", 810, 1440),
            ("conversation152-dark-mobile", 810, 1440),
            ("archived152-dark-mobile", 810, 1440),
            ("row-ticks152-dark-mobile", 810, 1440),
            ("row-ticks152-dark-desktop", 2880, 1800),
            ("roster152-dark-desktop", 2880, 1800),
        ];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_icons153_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_icons153_shots(&out_dir).expect("icons153 capture");
        assert_eq!(reports.len(), 6);
        let want = [
            "icons153-shell-dark-mobile",
            "icons153-communities-dark-mobile",
            "icons153-poll-voters-dark-mobile",
            "icons153-shell-light-mobile",
            "icons153-communities-light-mobile",
            "icons153-poll-voters-light-mobile",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_icons154_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_icons154_shots(&out_dir).expect("icons154 capture");
        assert_eq!(reports.len(), 4);
        let want = [
            "icons154-shell-dark-mobile",
            "icons154-communities-dark-mobile",
            "icons154-shell-light-mobile",
            "icons154-communities-light-mobile",
        ];
        for (report, name) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (810, 1440),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The business tools home at the mobile and
    /// desktop framings, the frozen business-home
    /// diff pair set. Ignored by default for the same
    /// reason as the core run; each shot must prove
    /// it painted at its declared device pixels.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_business_home_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_business_home_shots(&out_dir).expect("business home capture");
        assert_eq!(reports.len(), 2);
        let want = [("business-dark-mobile", 810, 1440), ("business-dark-desktop", 880, 1800)];
        for (report, (name, width, height)) in reports.iter().zip(want) {
            println!("{}", report.summary());
            assert_eq!(report.name, name);
            assert_eq!(
                (report.pixels.width, report.pixels.height),
                (width, height),
                "framing drifted: {}",
                report.summary()
            );
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The connect matrix capture: the five fullscreen
    /// and laptop sizes, each painted, for the layout
    /// tier proof. Ignored like the core run.
    #[test]
    #[ignore = "writes connect matrix PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_connect_matrix() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_connect_matrix_shots(&out_dir).expect("connect matrix capture");
        assert_eq!(reports.len(), 5);
        for report in &reports {
            println!("{}", report.summary());
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
    }

    /// The parity shot run. Ignored by default because it
    /// writes files and needs system fonts; run it on the
    /// worker box with WHATNEXT_SHOTS_DIR set. Every shot
    /// must prove it painted: real palette, not black, and
    /// glyphs in the scene.
    #[test]
    #[ignore = "writes parity PNGs; run on the worker box with WHATNEXT_SHOTS_DIR set"]
    fn capture_core_surface_shots() {
        let out_dir = std::env::var_os("WHATNEXT_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("evidence/gpui"));
        let reports = capture_core_shots(&out_dir).expect("core shots capture");
        assert_eq!(reports.len(), 316);
        let mut lines = Vec::new();
        for report in &reports {
            println!("{}", report.summary());
            lines.push(report.summary());
            assert!(report.pixels.looks_painted(), "blank shot: {}", report.summary());
            assert!(report.scene.quads > 0, "no quads: {}", report.summary());
            assert!(report.scene.monochrome_sprites > 0, "no glyphs: {}", report.summary());
            assert_eq!(report.scene.missing_tiles, 0, "missing tiles: {}", report.summary());
        }
        // The call shots must paint the decoded fixture
        // frame, not an avatar placeholder: a polychrome
        // image sprite stands in the scene and its tile
        // resolved (the generic loop already refused
        // missing tiles and blank pixels).
        for slug in ["call-stage", "call-group", "latex-math"] {
            for scheme in ["light", "dark"] {
                let report = reports
                    .iter()
                    .find(|report| report.name == format!("{slug}-{scheme}-desktop"))
                    .unwrap_or_else(|| panic!("missing shot {slug}-{scheme}-desktop"));
                assert!(
                    report.scene.polychrome_sprites > 0,
                    "no image sprite painted: {}",
                    report.summary()
                );
            }
        }
        // Every Indonesian repaint shot must paint
        // different pixels from its English pair at the
        // same framing: identical bytes would mean the
        // locale never reached the paint and the English
        // fallback stood in its place.
        let by_name = |name: &str| {
            reports
                .iter()
                .find(|report| report.name == name)
                .unwrap_or_else(|| panic!("missing shot {name}"))
        };
        for slug in [
            "settings",
            "settings-privacy",
            "settings-chats",
            "settings-notifications",
            "settings-storage",
            "shortcuts-dialog",
            "settings-help",
            "theme-dialog",
            "settings-app-lock",
            "connect",
            "info-dock",
            "info-dock-media",
            "info-dock-group",
            "composer-emoji",
            "composer-attach",
            "location",
            "media-gallery",
            "media-viewer",
            "status-viewer",
            "status-composer",
            "channel-info",
            "community-home",
            "community-create",
            "starred",
            "labels",
            "blocked",
            "archived",
            "settings-profile",
            "settings-wallpaper",
            "settings-custom-theme",
            "channel-admin",
            "call-link-create",
            "call-link-join",
            "call-link-send",
            "info-dock-notifications",
            "info-dock-disappearing",
            "info-dock-encryption",
            "info-dock-chat-lock",
            "info-dock-group-settings",
            "info-dock-group-invite",
            "info-dock-add-participants",
            "info-dock-group-requests",
            "info-dock-group-reported",
        ] {
            for scheme in ["light", "dark"] {
                let english = by_name(&format!("{slug}-{scheme}-desktop"));
                let indonesian = by_name(&format!("{slug}-id-{scheme}-desktop"));
                assert_eq!(
                    (english.pixels.width, english.pixels.height),
                    (indonesian.pixels.width, indonesian.pixels.height),
                    "{slug} id framing drifted from its english pair"
                );
                assert_ne!(
                    english.file_bytes, indonesian.file_bytes,
                    "{slug} id shot painted identical bytes to english"
                );
                assert_ne!(
                    english.pixels.mean_rgb, indonesian.pixels.mean_rgb,
                    "{slug} id shot painted identical pixels to english"
                );
            }
        }
        std::fs::write(out_dir.join("shots-report.txt"), lines.join("\n") + "\n")
            .expect("write shots report");
    }

    /// The staged tray's painted focus stops in painted
    /// order, collected from a real render: tile
    /// controls, then caption, view-once on a single
    /// photo, and Send; an album drops view-once and a
    /// standing send drops the disabled Sending stop.
    /// The painted list equals the registry list, so a
    /// registration reorder in the render fails here.
    #[test]
    fn tray_painted_focus_stops_walk_in_painted_order() {
        use crate::i18n::Locale;
        use crate::media::{staged_focus_stops, MediaAction, StagedItem, StagedKind};
        let item = |id: u64, kind: StagedKind| StagedItem {
            id,
            name: format!("{id}.png").into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let single = vec![item(3, StagedKind::Photo)];
        let painted = tray_painted_focus_stops(single.clone(), false);
        assert_eq!(&painted[..], &staged_focus_stops(&single, Locale::En, false)[..]);
        assert_eq!(
            painted.iter().map(|stop| &*stop.id).collect::<Vec<_>>(),
            [
                "staged-edit-3",
                "staged-remove-3",
                "staged-hd-3",
                "media-staged-caption",
                "media-staged-view-once",
                "media-staged-send",
            ]
        );
        assert_eq!(painted[3].action, MediaAction::FocusField(crate::media::FieldId::Caption));
        assert_eq!(painted[4].action, MediaAction::ToggleStagedViewOnce);
        assert_eq!(painted[5].action, MediaAction::SendStaged);

        let album = vec![item(3, StagedKind::Photo), item(4, StagedKind::Gif)];
        let painted = tray_painted_focus_stops(album.clone(), false);
        assert_eq!(&painted[..], &staged_focus_stops(&album, Locale::En, false)[..]);
        assert!(
            !painted.iter().any(|stop| &*stop.id == "media-staged-view-once"),
            "an album paints no view-once stop"
        );

        let painted = tray_painted_focus_stops(single.clone(), true);
        assert_eq!(&painted[..], &staged_focus_stops(&single, Locale::En, true)[..]);
        assert!(
            !painted.iter().any(|stop| &*stop.id == "media-staged-send"),
            "disabled Sending paints no stop"
        );
    }
}
