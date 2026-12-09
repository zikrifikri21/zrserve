//! Thin GDI+ wrapper: everything is drawn on the CPU, no graphics driver involved.

use std::ptr::null_mut;
use windows_sys::Win32::Graphics::GdiPlus::*;
use zrserve::desktop::logo_rgba;
use zrserve::i18n::{is_japanese, t};

/// Phosphor Icons v2.1.1 (MIT), see assets/phosphor/LICENSE.
const PHOSPHOR: &[u8] = include_bytes!("../../../../assets/phosphor/Phosphor.ttf");

// ARGB palette
pub const BG: u32 = 0xFFFFFFFF;
pub const S50: u32 = 0xFFF8FAFC;
pub const S100: u32 = 0xFFF1F5F9;
pub const S200: u32 = 0xFFE2E8F0;
pub const S300: u32 = 0xFFCBD5E1;
pub const S400: u32 = 0xFF94A3B8;
pub const S500: u32 = 0xFF64748B;
pub const S700: u32 = 0xFF334155;
pub const S800: u32 = 0xFF1E293B;
pub const S900: u32 = 0xFF0F172A;
pub const SKY: u32 = 0xFF0284C7;
pub const GREEN: u32 = 0xFF10B981;
pub const AMBER: u32 = 0xFFD97706;
pub const ROSE: u32 = 0xFFF43F5E;

#[derive(Clone, Copy, PartialEq)]
pub enum Font {
    Regular,
    Semibold,
    Mono,
}

pub type Rect = RectF;

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    RectF {
        X: x,
        Y: y,
        Width: w,
        Height: h,
    }
}

pub fn contains(r: &Rect, (x, y): (f32, f32)) -> bool {
    x >= r.X && x < r.X + r.Width && y >= r.Y && y < r.Y + r.Height
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Objects created once per process.
#[derive(Clone, Copy)]
pub struct Assets {
    regular: *mut GpFontFamily,
    semibold: *mut GpFontFamily,
    mono: *mut GpFontFamily,
    japanese: [*mut GpFontFamily; 2],
    icons: *mut GpFontFamily,
    line: *mut GpStringFormat,
    wrap: *mut GpStringFormat,
    logo: *mut GpBitmap,
}

impl Assets {
    pub fn load() -> Self {
        // SAFETY: GDI+ is started; font and pixel buffers live as long as the process
        unsafe {
            let family = |name: &str, collection: *mut GpFontCollection| {
                let mut family = null_mut();
                GdipCreateFontFamilyFromName(wide(name).as_ptr(), collection, &mut family);
                family
            };
            let mut collection = null_mut();
            GdipNewPrivateFontCollection(&mut collection);
            GdipPrivateAddMemoryFont(collection, PHOSPHOR.as_ptr().cast(), PHOSPHOR.len() as i32);

            let mut generic = null_mut();
            GdipStringFormatGetGenericTypographic(&mut generic);
            let copy = |flags: i32| {
                let mut format = null_mut();
                GdipCloneStringFormat(generic, &mut format);
                GdipSetStringFormatFlags(format, flags);
                format
            };
            // NoFitBlackBox | MeasureTrailingSpaces | NoClip, with or without NoWrap
            let (line, wrap) = (copy(0x0004 | 0x0800 | 0x1000 | 0x4000), copy(0x0004 | 0x4000));

            let mut logo = null_mut();
            if let Some((w, h, mut pixels)) = logo_rgba() {
                // GDI+ expects BGRA
                pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
                let pixels = Box::leak(pixels.into_boxed_slice());
                GdipCreateBitmapFromScan0(w as i32, h as i32, w as i32 * 4, 0x26200A, pixels.as_ptr(), &mut logo);
            }
            Assets {
                regular: family("Segoe UI", null_mut()),
                semibold: family("Segoe UI Semibold", null_mut()),
                mono: family("Consolas", null_mut()),
                japanese: [
                    family("Yu Gothic UI", null_mut()),
                    family("Yu Gothic UI Semibold", null_mut()),
                ],
                icons: family("Phosphor", collection),
                line,
                wrap,
                logo,
            }
        }
    }
}

/// Canvas for one paint, in logical units (already scaled for DPI).
#[derive(Clone, Copy)]
pub struct Canvas {
    pub g: *mut GpGraphics,
    pub assets: Assets,
}

impl Canvas {
    unsafe fn brush(&self, color: u32) -> *mut GpBrush {
        unsafe {
            let mut brush: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            brush.cast()
        }
    }

    unsafe fn path(&self, r: Rect, radius: f32) -> *mut GpPath {
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(0, &mut path);
            let d = (radius * 2.0).min(r.Width).min(r.Height);
            // zero diameter arcs are invalid, use a plain rectangle
            if d <= 0.0 {
                GdipAddPathRectangle(path, r.X, r.Y, r.Width, r.Height);
                return path;
            }
            let (right, bottom) = (r.X + r.Width - d, r.Y + r.Height - d);
            GdipAddPathArc(path, r.X, r.Y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, right, r.Y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, right, bottom, d, d, 0.0, 90.0);
            GdipAddPathArc(path, r.X, bottom, d, d, 90.0, 90.0);
            GdipClosePathFigure(path);
            path
        }
    }

    pub fn fill(&self, r: Rect, radius: f32, color: u32) {
        // SAFETY: GDI+ objects are created and destroyed here
        unsafe {
            let (path, brush) = (self.path(r, radius), self.brush(color));
            GdipFillPath(self.g, brush, path);
            GdipDeleteBrush(brush);
            GdipDeletePath(path);
        }
    }

    pub fn outline(&self, r: Rect, radius: f32, color: u32) {
        // SAFETY: same as fill
        unsafe {
            let path = self.path(rect(r.X + 0.5, r.Y + 0.5, r.Width - 1.0, r.Height - 1.0), radius);
            let mut pen = null_mut();
            GdipCreatePen1(color, 1.0, 2, &mut pen);
            GdipDrawPath(self.g, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }

    fn family(&self, font: Font) -> *mut GpFontFamily {
        match font {
            // Segoe UI has no Japanese glyphs
            Font::Regular if is_japanese() => self.assets.japanese[0],
            Font::Semibold if is_japanese() => self.assets.japanese[1],
            Font::Regular => self.assets.regular,
            Font::Semibold => self.assets.semibold,
            Font::Mono => self.assets.mono,
        }
    }

    unsafe fn font(&self, font: Font, size: f32) -> *mut GpFont {
        unsafe {
            let mut out = null_mut();
            GdipCreateFont(self.family(font), size, 0, 2, &mut out);
            out
        }
    }

    // NOTE: any text equal to a table key is translated here,
    // so a user defined name such as "Add" is translated too
    fn layout(&self, text: &str, font: Font, size: f32, width: f32, format: *mut GpStringFormat) -> (f32, f32) {
        let text = wide(t(text));
        let mut bound = rect(0.0, 0.0, 0.0, 0.0);
        // SAFETY: the text is NUL terminated; -1 lets GDI+ measure it
        unsafe {
            let font = self.font(font, size);
            let area = rect(0.0, 0.0, width, 100_000.0);
            GdipMeasureString(
                self.g,
                text.as_ptr(),
                -1,
                font,
                &area,
                format,
                &mut bound,
                null_mut(),
                null_mut(),
            );
            GdipDeleteFont(font);
        }
        (bound.Width, bound.Height)
    }

    pub fn width(&self, text: &str, font: Font, size: f32) -> f32 {
        self.layout(text, font, size, 100_000.0, self.assets.line).0
    }

    fn draw_string(&self, text: &str, font: Font, size: f32, color: u32, area: Rect, format: *mut GpStringFormat) {
        let text = wide(t(text));
        // SAFETY: same as layout
        unsafe {
            let (font, brush) = (self.font(font, size), self.brush(color));
            GdipDrawString(self.g, text.as_ptr(), -1, font, &area, format, brush);
            GdipDeleteBrush(brush);
            GdipDeleteFont(font);
        }
    }

    /// One line starting at x, vertically centred on cy. Returns its width.
    pub fn text(&self, text: &str, font: Font, size: f32, color: u32, x: f32, cy: f32) -> f32 {
        let (w, h) = self.layout(text, font, size, 100_000.0, self.assets.line);
        self.draw_string(
            text,
            font,
            size,
            color,
            rect(x, cy - h / 2.0, w + 4.0, h),
            self.assets.line,
        );
        w
    }

    /// Height of the text when wrapped to a width.
    pub fn height(&self, text: &str, font: Font, size: f32, width: f32) -> f32 {
        self.layout(text, font, size, width, self.assets.wrap).1
    }

    /// Text wrapped to a width. Returns its height.
    #[allow(clippy::too_many_arguments)] // a plain drawing call; a struct would only add noise
    pub fn paragraph(&self, text: &str, font: Font, size: f32, color: u32, x: f32, y: f32, width: f32) -> f32 {
        let (_, h) = self.layout(text, font, size, width, self.assets.wrap);
        self.draw_string(text, font, size, color, rect(x, y, width, h + 2.0), self.assets.wrap);
        h
    }

    /// Icon as a vector path; Phosphor's em box is square, so centring is enough.
    pub fn icon(&self, glyph: &str, size: f32, color: u32, cx: f32, cy: f32) {
        let text = wide(glyph);
        let area = rect(cx - size / 2.0, cy - size / 2.0, size * 2.0, size * 2.0);
        // SAFETY: the text is NUL terminated; objects are created and destroyed here
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(0, &mut path);
            GdipAddPathString(
                path,
                text.as_ptr(),
                -1,
                self.assets.icons,
                0,
                size,
                &area,
                self.assets.line,
            );
            let brush = self.brush(color);
            GdipFillPath(self.g, brush, path);
            GdipDeleteBrush(brush);
            GdipDeletePath(path);
        }
    }

    pub fn logo(&self, r: Rect) {
        // SAFETY: the bitmap is created at startup and lives as long as the process
        unsafe { GdipDrawImageRect(self.g, self.assets.logo.cast(), r.X, r.Y, r.Width, r.Height) };
    }

    pub fn clip(&self, area: Option<Rect>) {
        // SAFETY: the graphics object is alive
        unsafe {
            match area {
                Some(r) => GdipSetClipRect(self.g, r.X, r.Y, r.Width, r.Height, 0),
                None => GdipResetClip(self.g),
            };
        }
    }

    /// Set rendering quality on a new graphics object.
    pub fn prepare(g: *mut GpGraphics, scale: f32) {
        // SAFETY: the caller just created the graphics object
        unsafe {
            GdipScaleWorldTransform(g, scale, scale, 0);
            GdipSetSmoothingMode(g, 4);
            GdipSetPixelOffsetMode(g, 4);
            GdipSetTextRenderingHint(g, 5);
            GdipSetInterpolationMode(g, 7);
        }
    }

    pub fn start() {
        let mut token = 0;
        // SAFETY: the struct is filled for version 1; GDI+ is used until exit
        unsafe {
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..std::mem::zeroed()
            };
            GdiplusStartup(&mut token, &input, null_mut());
        }
    }
}
