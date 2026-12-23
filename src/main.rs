// ============================================================================
// main.rs — Studio Vulkan Cinema V3.0 (GTK 4 + libadwaita Edition)
//   ממשק Wayland נייטיב מודרני (AdwHeaderBar + PopoverMenuBar מתקפל)
//   • 10 ערכות צבעים Studio Cinema (ברירת מחדל: Midnight Cinema)
//   • 4-Edge Ambilight + 5 Real-Time Shaders + Split-Screen Compare + 3.5× Loupe
//   • Live Studio Deck דו-כרטיסי (Color Grading + 32-Bit Audio EQ & Cinema Punch)
//   • סרגל Playlist מודרני עם חיפוש חי, גודל קובץ ופורמט
//   • מנוע כתוביות SRT (UTF-8 ועברית CP1255), Step, A–B Loop, Scope/Vectorscope
// ============================================================================

mod shaders;
mod subtitles;

use std::cell::RefCell;
use std::f64::consts::PI;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;

use adw::prelude::*;
use gtk::cairo::{
    Context, Filter, FontSlant, FontWeight, Format, ImageSurface, LineCap, LineJoin,
    LinearGradient, RadialGradient, SurfacePattern,
};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::{
    Align, Box as GtkBox, Button, CssProvider, DrawingArea, DropTarget, EventControllerKey,
    EventControllerMotion, EventControllerScroll, EventControllerScrollFlags, FileDialog,
    FileFilter, GestureClick, GestureDrag, Grid, Justification, Label, ListBox, MenuButton,
    Orientation, Overlay, PolicyType, PopoverMenu, PopoverMenuBar, PopoverMenuFlags, Revealer,
    RevealerTransitionType, Scale, ScrolledWindow, SearchEntry, SelectionMode, Separator,
};

use crate::shaders::{
    process_video_frame, AmbilightEdges, ProcessedFrame, ShaderConfig, VulkanShaderMode,
};
use crate::subtitles::{find_companion_srt, find_cue_at, parse_srt_file, SubtitleCue};

const APP_ID: &str = "io.github.shaykadosh.StudioVulkanCinema";
const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "m4v", "flv", "ts", "mpg", "mpeg", "ogv",
];

// ==================== ASPECT RATIO & HUD MODES ====================

#[derive(Clone, Copy, PartialEq, Eq)]
enum AspectMode {
    Fit,
    FillCrop,
    Force16x9,
}

impl AspectMode {
    fn next(self) -> Self {
        match self {
            Self::Fit => Self::FillCrop,
            Self::FillCrop => Self::Force16x9,
            Self::Force16x9 => Self::Fit,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::FillCrop => "Fill",
            Self::Force16x9 => "16:9",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HudMode {
    Scope,
    Vector,
    Off,
}

impl HudMode {
    fn next(self) -> Self {
        match self {
            Self::Scope => Self::Vector,
            Self::Vector => Self::Off,
            Self::Off => Self::Scope,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Scope => "HUD: Scope",
            Self::Vector => "HUD: Vector",
            Self::Off => "HUD: OFF",
        }
    }
}

struct RawFrame {
    width: i32,
    height: i32,
    stride: usize,
    bgra: Vec<u8>,
}

struct PlaylistItem {
    path: PathBuf,
    size_bytes: u64,
}

// ==================== STUDIO THEMES ====================

#[derive(Clone, Copy)]
struct VideoTheme {
    name: &'static str,
    bg: &'static str,
    gutter: &'static str,
    card: &'static str,
    text: &'static str,
    muted: &'static str,
    accent: &'static str,
    accent_rgb: (f64, f64, f64),
    accent_u8: (u8, u8, u8),
    pill: &'static str,
    border: &'static str,
    is_dark: bool,
}

// 10 ערכות צבעים בסגנון Studio Cinema (ברירת מחדל: Midnight Cinema כהה ומודרני)
const THEMES: &[VideoTheme] = &[
    VideoTheme {
        name: "Midnight Cinema",
        bg: "#0b0f17",
        gutter: "#121826",
        card: "#1b2436",
        text: "#eef4fc",
        muted: "#8b9bb4",
        accent: "#2584ff",
        accent_rgb: (0.15, 0.52, 1.0),
        accent_u8: (37, 132, 255),
        pill: "rgba(37, 132, 255, 0.20)",
        border: "rgba(148, 163, 184, 0.16)",
        is_dark: true,
    },
    VideoTheme {
        name: "Catppuccin Mocha",
        bg: "#11111b",
        gutter: "#181825",
        card: "#1e1e2e",
        text: "#cdd6f4",
        muted: "#9399b2",
        accent: "#89b4fa",
        accent_rgb: (0.54, 0.71, 0.98),
        accent_u8: (137, 180, 250),
        pill: "rgba(137, 180, 250, 0.20)",
        border: "rgba(205, 214, 244, 0.12)",
        is_dark: true,
    },
    VideoTheme {
        name: "Tokyo Night Cinema",
        bg: "#0f1016",
        gutter: "#16161e",
        card: "#1f2335",
        text: "#c0caf5",
        muted: "#7884b2",
        accent: "#7aa2f7",
        accent_rgb: (0.48, 0.64, 0.97),
        accent_u8: (122, 162, 247),
        pill: "rgba(122, 162, 247, 0.18)",
        border: "rgba(255, 255, 255, 0.11)",
        is_dark: true,
    },
    VideoTheme {
        name: "Cyberpunk Neon",
        bg: "#090710",
        gutter: "#120d1d",
        card: "#1c142d",
        text: "#e2f1ff",
        muted: "#9b8bc2",
        accent: "#00f0ff",
        accent_rgb: (0.0, 0.94, 1.0),
        accent_u8: (0, 240, 255),
        pill: "rgba(0, 240, 255, 0.16)",
        border: "rgba(0, 240, 255, 0.24)",
        is_dark: true,
    },
    VideoTheme {
        name: "Matrix Emerald",
        bg: "#060d09",
        gutter: "#0a160f",
        card: "#11261a",
        text: "#d1fae5",
        muted: "#6cb894",
        accent: "#10b981",
        accent_rgb: (0.06, 0.73, 0.51),
        accent_u8: (16, 185, 129),
        pill: "rgba(16, 185, 129, 0.18)",
        border: "rgba(16, 185, 129, 0.24)",
        is_dark: true,
    },
    VideoTheme {
        name: "Dracula Cinema",
        bg: "#191a24",
        gutter: "#21222c",
        card: "#282a36",
        text: "#f8f8f2",
        muted: "#8f9bc4",
        accent: "#bd93f9",
        accent_rgb: (0.74, 0.58, 0.98),
        accent_u8: (189, 147, 249),
        pill: "rgba(189, 147, 249, 0.20)",
        border: "rgba(248, 248, 242, 0.12)",
        is_dark: true,
    },
    VideoTheme {
        name: "Warm Vintage Studio",
        bg: "#18120e",
        gutter: "#211a14",
        card: "#2d231b",
        text: "#fef3c7",
        muted: "#c4a07e",
        accent: "#f59e0b",
        accent_rgb: (0.96, 0.62, 0.04),
        accent_u8: (245, 158, 11),
        pill: "rgba(245, 158, 11, 0.18)",
        border: "rgba(245, 158, 11, 0.22)",
        is_dark: true,
    },
    VideoTheme {
        name: "Pioneer Silver",
        bg: "#18191c",
        gutter: "#202226",
        card: "#2a2d33",
        text: "#e4e6eb",
        muted: "#959ca8",
        accent: "#38bdf8",
        accent_rgb: (0.22, 0.74, 0.97),
        accent_u8: (56, 189, 248),
        pill: "rgba(56, 189, 248, 0.18)",
        border: "rgba(255, 255, 255, 0.12)",
        is_dark: true,
    },
    VideoTheme {
        name: "Frost Light",
        bg: "#edf1f7",
        gutter: "#e2e8f0",
        card: "#ffffff",
        text: "#0f172a",
        muted: "#64748b",
        accent: "#2563eb",
        accent_rgb: (0.15, 0.39, 0.92),
        accent_u8: (37, 99, 235),
        pill: "rgba(37, 99, 235, 0.14)",
        border: "rgba(15, 23, 42, 0.12)",
        is_dark: false,
    },
    VideoTheme {
        name: "Rose Pine Dawn",
        bg: "#faf4ed",
        gutter: "#f2e9de",
        card: "#fffaf3",
        text: "#575279",
        muted: "#8983a0",
        accent: "#907aa9",
        accent_rgb: (0.56, 0.48, 0.66),
        accent_u8: (144, 122, 169),
        pill: "rgba(144, 122, 169, 0.16)",
        border: "rgba(15, 23, 42, 0.12)",
        is_dark: false,
    },
];

struct AppState {
    theme_idx: usize,
    shader_cfg: ShaderConfig,
    aspect_mode: AspectMode,
    hud_mode: HudMode,
    ambilight_on: bool,
    cinema_punch: bool,
    loop_single: bool,
    loupe_pinned: bool,
    shift_held: bool,
    deck_open: bool,
    show_menubar: bool,
    subtitles_on: bool,
    muted: bool,
    volume_pct: f64,
    prev_volume_pct: f64,
    playback_rate: f64,
    is_playing: bool,
    at_eos: bool,
    seeking_lock: bool,
    dragging_seek: bool,
    deck_lock: bool,
    show_playlist: bool,
    playlist: Vec<PlaylistItem>,
    playlist_query: String,
    current_idx: Option<usize>,
    video_res: String,
    last_mouse_move: Instant,
    last_global_mouse_pos: (f64, f64),
    chrome_hover_count: usize,
    osd_until: Instant,
    chrome_visible: bool,

    // Interactive Canvas Geometry, Split Drag & Magnifier Loupe
    video_rect: (f64, f64, f64, f64),    // (vx, vy, draw_w, draw_h)
    img_transform: (f64, f64, f64, f64), // (img_x, img_y, scale_x, scale_y)
    dragging_split: bool,
    drag_start_x: f64,
    mouse_pos: (f64, f64),
    mouse_inside: bool,

    // A–B Repeat Loop & Subtitles
    ab_start_ms: Option<u64>,
    ab_end_ms: Option<u64>,
    last_ab_seek: Option<Instant>,
    subtitles: Vec<SubtitleCue>,
    last_sub_text: String,

    // Live Performance Telemetry
    last_frame_instant: Option<Instant>,
    measured_fps: f64,
    shader_ms_smooth: f32,

    // GStreamer & Off-Thread Shared Channels
    pipeline: gst::Element,
    equalizer: Option<gst::Element>,
    audiodynamic: Option<gst::Element>,
    punch_boost: gst::Element,
    volume_elem: gst::Element,
    shared_shader_cfg: Arc<Mutex<ShaderConfig>>,
    latest_processed: Arc<Mutex<Option<ProcessedFrame>>>,
    last_raw_frame: Arc<Mutex<Option<RawFrame>>>,
    frame_duration_ns: Arc<AtomicU64>,

    // Live Rendered Video Surface & Visualizers
    current_surface: Option<ImageSurface>,
    ambilight_smooth: AmbilightEdges,
    r_bins: [f32; 32],
    g_bins: [f32; 32],
    b_bins: [f32; 32],
    luma_bins: [f32; 32],
    vector_bins: [[u8; 32]; 32],
    audio_spectrum: [f32; 32],
    audio_peaks: [f32; 32],
    audio_hold: [u8; 32],

    // GTK4 / libadwaita UI Widgets
    css_provider: CssProvider,
    window: adw::ApplicationWindow,
    toolbar_view: adw::ToolbarView,
    hdr_title: adw::WindowTitle,
    menubar_revealer: Revealer,
    deck_revealer: Revealer,
    playlist_revealer: Revealer,
    video_canvas: DrawingArea,
    osd_lbl: Label,
    sub_lbl: Label,
    playlist_box: ListBox,
    playlist_count_lbl: Label,
    playlist_footer_lbl: Label,
    time_lbl: Label,
    dur_lbl: Label,
    seek_scale: Scale,
    vol_scale: Scale,
    vol_lbl: Label,
    btn_play: Button,
    btn_mute: Button,
    btn_cc: Button,
    btn_shader: Button,
    btn_split: Button,
    btn_loupe: Button,
    btn_deck: Button,
    btn_ambilight: Button,
    btn_hud: Button,
    btn_punch: Button,
    btn_loop: Button,
    btn_ab: Button,
    btn_aspect: Button,
    btn_speed: Button,
    btn_playlist: Button,
    main_menu_btn: MenuButton,
    btn_theme_menu: MenuButton,
    deck_shader_pill: Label,
    status_left: Label,
    status_res_pill: Label,
    status_vk_pill: Label,
    status_theme_pill: Label,

    // Studio Deck Sliders & Value Labels
    sl_bright: Scale,
    sl_contrast: Scale,
    sl_sat: Scale,
    sl_sharp: Scale,
    sl_bass: Scale,
    sl_vocal: Scale,
    sl_treble: Scale,
    lbl_bright: Label,
    lbl_contrast: Label,
    lbl_sat: Label,
    lbl_sharp: Label,
    lbl_bass: Label,
    lbl_vocal: Label,
    lbl_treble: Label,
}

fn is_video_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|s| VIDEO_EXTS.contains(&s.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn is_srt_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("srt"))
        .unwrap_or(false)
}

fn format_time(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

fn set_btn_active(btn: &Button, active: bool) {
    btn.remove_css_class("studio-btn");
    btn.remove_css_class("studio-btn-active");
    btn.add_css_class(if active {
        "studio-btn-active"
    } else {
        "studio-btn"
    });
}

/// מחליף מצב פעיל לכפתורי HeaderBar בסגנון Pill
fn set_pill_active(btn: &Button, active: bool) {
    btn.remove_css_class("header-pill");
    btn.remove_css_class("header-pill-active");
    btn.add_css_class(if active {
        "header-pill-active"
    } else {
        "header-pill"
    });
}

/// מחליף מצב פעיל לכפתור אייקון שטוח ב-HeaderBar
fn set_header_icon_active(btn: &Button, active: bool) {
    btn.remove_css_class("header-tool-btn");
    btn.remove_css_class("header-tool-btn-active");
    btn.add_css_class(if active {
        "header-tool-btn-active"
    } else {
        "header-tool-btn"
    });
}

/// המרת גודל קובץ לפורמט קריא (KB / MB / GB) לכרטיסיות ה-Playlist
fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// מנרמל מקשי עברית (פריסת מקלדת ישראלית) לאותיות אנגליות כדי שכל הקיצורים יעבדו תמיד!
fn normalize_key(key: gdk::Key) -> gdk::Key {
    match key {
        gdk::Key::hebrew_kaph => gdk::Key::f,
        gdk::Key::hebrew_dalet => gdk::Key::s,
        gdk::Key::hebrew_samekh => gdk::Key::x,
        gdk::Key::hebrew_ayin => gdk::Key::g,
        gdk::Key::hebrew_gimel => gdk::Key::d,
        gdk::Key::hebrew_shin => gdk::Key::a,
        gdk::Key::hebrew_yod => gdk::Key::h,
        gdk::Key::hebrew_finalkaph => gdk::Key::l,
        gdk::Key::hebrew_nun => gdk::Key::b,
        gdk::Key::hebrew_he => gdk::Key::v,
        gdk::Key::hebrew_zain => gdk::Key::z,
        gdk::Key::hebrew_bet => gdk::Key::c,
        gdk::Key::hebrew_zadi => gdk::Key::m,
        gdk::Key::hebrew_taw => gdk::Key::comma,
        gdk::Key::hebrew_finalzadi => gdk::Key::period,
        other => other,
    }
}

fn is_widget_or_descendant_focused(
    win: &adw::ApplicationWindow,
    target: &impl IsA<gtk::Widget>,
) -> bool {
    let mut cur = gtk::prelude::RootExt::focus(win);
    let target_w = target.upcast_ref::<gtk::Widget>();
    while let Some(w) = cur {
        if &w == target_w {
            return true;
        }
        cur = w.parent();
    }
    false
}

fn set_chrome_cursor_hidden(s: &AppState, hidden: bool) {
    let name = if hidden { Some("none") } else { None };
    s.window.set_cursor_from_name(name);
    s.video_canvas.set_cursor_from_name(name);
}

fn update_overlay_margins(s: &AppState) {
    if s.window.is_fullscreen() {
        let top_h = s.toolbar_view.top_bar_height();
        let bot_h = s.toolbar_view.bottom_bar_height();
        s.osd_lbl.set_margin_top(18 + top_h);
        s.sub_lbl.set_margin_bottom(24 + bot_h);
    } else {
        s.osd_lbl.set_margin_top(18);
        s.sub_lbl.set_margin_bottom(24);
    }
}

fn reveal_fullscreen_chrome(s: &mut AppState) {
    s.chrome_visible = true;
    s.toolbar_view.set_reveal_top_bars(true);
    s.toolbar_view.set_reveal_bottom_bars(true);
    if s.deck_open {
        s.deck_revealer.set_visible(true);
        s.deck_revealer.set_reveal_child(true);
    }
    set_chrome_cursor_hidden(s, false);
    update_overlay_margins(s);
    s.video_canvas.queue_draw();
}

fn seek_with_rate_mode(pipeline: &gst::Element, target: gst::ClockTime, rate: f64, accurate: bool) {
    let flags = if accurate {
        gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE
    } else {
        gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT
    };
    let _ = pipeline.seek(
        rate,
        flags,
        gst::SeekType::Set,
        target,
        gst::SeekType::None,
        gst::ClockTime::NONE,
    );
}

fn seek_with_rate(pipeline: &gst::Element, target: gst::ClockTime, rate: f64) {
    seek_with_rate_mode(pipeline, target, rate, false);
}

fn show_osd(s: &mut AppState, text: impl Into<String>) {
    let msg = text.into();
    s.osd_lbl.set_text(&msg);
    s.osd_lbl.set_visible(true);
    s.osd_until = Instant::now() + Duration::from_millis(1450);
}

fn sync_shader_cfg(s: &mut AppState) {
    if let Ok(mut g) = s.shared_shader_cfg.lock() {
        *g = s.shader_cfg;
    }
    if !s.is_playing {
        reprocess_paused_frame(s);
    } else {
        s.video_canvas.queue_draw();
    }
}

/// Re-runs the Vulkan Shader & Studio Color Grading instantaneously on the cached raw
/// frame while paused so Split-Screen dragging & sliders feel like DaVinci Resolve!
fn reprocess_paused_frame(s: &mut AppState) {
    let pf_opt = {
        let raw_guard = s.last_raw_frame.lock().ok();
        raw_guard.and_then(|g| {
            g.as_ref().and_then(|rf| {
                process_video_frame(rf.width, rf.height, rf.stride, &rf.bgra, s.shader_cfg)
            })
        })
    };
    if let Some(pf) = pf_opt {
        s.shader_ms_smooth = pf.shader_ms;
        s.ambilight_smooth = pf.ambilight;
        s.r_bins = pf.r_bins;
        s.g_bins = pf.g_bins;
        s.b_bins = pf.b_bins;
        s.luma_bins = pf.luma_bins;
        s.vector_bins = pf.vector_bins;
        if let Ok(surf) =
            ImageSurface::create_for_data(pf.bgra, Format::Rgb24, pf.width, pf.height, pf.stride)
        {
            s.current_surface = Some(surf);
        }
        s.video_canvas.queue_draw();
    }
}

fn build_gstreamer_pipeline(
    shared_shader_cfg: Arc<Mutex<ShaderConfig>>,
    latest_processed: Arc<Mutex<Option<ProcessedFrame>>>,
    last_raw_frame: Arc<Mutex<Option<RawFrame>>>,
    frame_duration_ns: Arc<AtomicU64>,
) -> (
    gst::Element,
    Option<gst::Element>,
    Option<gst::Element>,
    gst::Element,
    gst::Element,
) {
    let playbin = gst::ElementFactory::make("playbin")
        .name("playbin")
        .build()
        .expect("Missing GStreamer 'playbin' plugin");

    // ── Custom Video Bin: videoconvert (multi-threaded) -> BGRA AppSink (off-thread Shader Engine)
    let video_bin = gst::Bin::with_name("vulkan_video_bin");
    let v_threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4) as u32)
        .unwrap_or(2);
    let v_convert = gst::ElementFactory::make("videoconvert")
        .build()
        .expect("videoconvert");
    if v_convert.has_property("n-threads") {
        v_convert.set_property("n-threads", v_threads);
    }
    let appsink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format(gst_video::VideoFormat::Bgra)
                .build(),
        )
        .max_buffers(2)
        .drop(true)
        .sync(true)
        .build();

    video_bin
        .add_many([&v_convert, appsink.upcast_ref()])
        .unwrap();
    v_convert.link(&appsink).unwrap();
    let v_sink_pad = v_convert.static_pad("sink").unwrap();
    video_bin
        .add_pad(&gst::GhostPad::with_target(&v_sink_pad).unwrap())
        .unwrap();

    let handle_sample = move |sample: gst::Sample| -> Result<gst::FlowSuccess, gst::FlowError> {
        let caps = sample.caps().ok_or(gst::FlowError::Error)?;
        let info = gst_video::VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::Error)?;
        let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
        let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;

        let w = info.width() as i32;
        let h = info.height() as i32;
        let stride = info.stride()[0] as usize;

        let fps = info.fps();
        if fps.numer() > 0 && fps.denom() > 0 {
            let dur_ns =
                (1_000_000_000u64 * fps.denom() as u64 / fps.numer() as u64).clamp(4_000_000, 200_000_000);
            frame_duration_ns.store(dur_ns, Ordering::Relaxed);
        }

        let cfg = shared_shader_cfg
            .lock()
            .map(|g| *g)
            .unwrap_or_default();

        // Keep one raw frame cached for instant live preview while paused!
        if let Ok(mut raw_g) = last_raw_frame.lock() {
            let need_len = stride * (h.max(1) as usize);
            let slice = map.as_slice();
            if slice.len() >= need_len {
                if let Some(ref mut rf) = *raw_g {
                    rf.width = w;
                    rf.height = h;
                    rf.stride = stride;
                    rf.bgra.clear();
                    rf.bgra.extend_from_slice(&slice[..need_len]);
                } else {
                    *raw_g = Some(RawFrame {
                        width: w,
                        height: h,
                        stride,
                        bgra: slice[..need_len].to_vec(),
                    });
                }
            }
        }

        if let Some(processed) = process_video_frame(w, h, stride, map.as_slice(), cfg) {
            if let Ok(mut guard) = latest_processed.lock() {
                *guard = Some(processed);
            }
        }
        Ok(gst::FlowSuccess::Ok)
    };
    let handle_preroll = handle_sample.clone();

    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                handle_sample(sample)
            })
            .new_preroll(move |sink| {
                let sample = sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?;
                handle_preroll(sample)
            })
            .build(),
    );

    // ── Custom 32-Bit Float Audio DSP Bin:
    //    audioconvert -> F32LE interleaved -> scaletempo -> equalizer-3bands ->
    //    audiodynamic (Soft-Knee Punch) -> punch_boost (+3.8dB Make-Up) ->
    //    spectrum (32-Band RTA) -> volume -> rglimiter -> audioconvert ->
    //    audioresample -> autoaudiosink
    let audio_bin = gst::Bin::with_name("studio_audio_bin");
    let a_convert = gst::ElementFactory::make("audioconvert")
        .build()
        .expect("audioconvert");
    let a_caps = gst::ElementFactory::make("capsfilter")
        .property(
            "caps",
            &gst::Caps::builder("audio/x-raw")
                .field("format", "F32LE")
                .field("layout", "interleaved")
                .build(),
        )
        .build()
        .expect("capsfilter");

    let scaletempo = gst::ElementFactory::make("scaletempo").build().ok();
    let equalizer = gst::ElementFactory::make("equalizer-3bands").build().ok();

    let audiodynamic = gst::ElementFactory::make("audiodynamic")
        .property("threshold", 0.42f32)
        .property("ratio", 1.0f32)
        .build()
        .ok();
    if let Some(ref dyn_el) = audiodynamic {
        if dyn_el.has_property("characteristics") {
            dyn_el.set_property_from_str("characteristics", "soft-knee");
        }
        if dyn_el.has_property("mode") {
            dyn_el.set_property_from_str("mode", "compressor");
        }
    }

    let punch_boost = gst::ElementFactory::make("volume")
        .property("volume", 1.0f64)
        .build()
        .expect("volume");

    let spectrum = gst::ElementFactory::make("spectrum")
        .property("bands", 32u32)
        .property("threshold", -72i32)
        .property("interval", 33_000_000u64)
        .property("post-messages", true)
        .build()
        .ok();

    let volume_elem = gst::ElementFactory::make("volume")
        .property("volume", 1.0f64)
        .property("mute", false)
        .build()
        .expect("volume");

    let limiter = gst::ElementFactory::make("rglimiter").build().ok();

    let a_convert_out = gst::ElementFactory::make("audioconvert")
        .build()
        .expect("audioconvert");
    let a_resample_out = gst::ElementFactory::make("audioresample")
        .build()
        .expect("audioresample");
    let a_sink = gst::ElementFactory::make("autoaudiosink")
        .build()
        .expect("autoaudiosink");

    let mut chain: Vec<gst::Element> = Vec::new();
    for el in [&a_convert, &a_caps] {
        audio_bin.add(el).unwrap();
        chain.push(el.clone());
    }
    if let Some(st_el) = scaletempo {
        audio_bin.add(&st_el).unwrap();
        chain.push(st_el);
    }
    if let Some(ref eq_el) = equalizer {
        audio_bin.add(eq_el).unwrap();
        chain.push(eq_el.clone());
    }
    if let Some(ref dyn_el) = audiodynamic {
        audio_bin.add(dyn_el).unwrap();
        chain.push(dyn_el.clone());
    }
    audio_bin.add(&punch_boost).unwrap();
    chain.push(punch_boost.clone());
    if let Some(sp) = spectrum {
        audio_bin.add(&sp).unwrap();
        chain.push(sp);
    }
    audio_bin.add(&volume_elem).unwrap();
    chain.push(volume_elem.clone());
    if let Some(lim) = limiter {
        audio_bin.add(&lim).unwrap();
        chain.push(lim);
    }
    for el in [&a_convert_out, &a_resample_out, &a_sink] {
        audio_bin.add(el).unwrap();
        chain.push(el.clone());
    }

    for pair in chain.windows(2) {
        pair[0].link(&pair[1]).unwrap();
    }

    let first_sink_pad = chain[0].static_pad("sink").unwrap();
    audio_bin
        .add_pad(&gst::GhostPad::with_target(&first_sink_pad).unwrap())
        .unwrap();

    playbin.set_property("video-sink", &video_bin);
    playbin.set_property("audio-sink", &audio_bin);

    (playbin, equalizer, audiodynamic, punch_boost, volume_elem)
}

fn apply_theme(s: &mut AppState) {
    let t = &THEMES[s.theme_idx];
    s.shader_cfg.accent_u8 = t.accent_u8;

    // סנכרון אוטומטי של מצב כהה/בהיר מול libadwaita (תפריטים, חלונות דו-שיח ו-Scrollbars)
    adw::StyleManager::default().set_color_scheme(if t.is_dark {
        adw::ColorScheme::ForceDark
    } else {
        adw::ColorScheme::ForceLight
    });

    let accent_fg = if t.is_dark { "#090d14" } else { "#ffffff" };
    let scroll_thumb = if t.is_dark {
        "rgba(255, 255, 255, 0.22)"
    } else {
        "rgba(15, 23, 42, 0.24)"
    };
    let hover_bg = if t.is_dark {
        "rgba(255, 255, 255, 0.08)"
    } else {
        "rgba(15, 23, 42, 0.06)"
    };

    let css = format!(
        r#"
        window.studio-window {{
            background-color: {bg};
            color: {text};
            font-family: "Heebo", "Inter", "Cantarell", "Noto Sans", sans-serif;
            font-size: 13px;
            font-weight: 500;
        }}
        headerbar.studio-header {{
            background-color: {gutter};
            background-image: none;
            color: {text};
            border-bottom: 1px solid {border};
            min-height: 46px;
            padding: 2px 8px;
            box-shadow: none;
        }}
        headerbar.studio-header windowtitle > box > label.title {{
            font-weight: 800;
            font-size: 14px;
            color: {text};
        }}
        headerbar.studio-header windowtitle > box > label.subtitle {{
            font-size: 11px;
            font-weight: 600;
            color: {muted};
        }}
        .header-tool-btn, .header-tool-btn > button {{
            background-color: transparent;
            background-image: none;
            color: {text};
            border: 1px solid transparent;
            border-radius: 9px;
            min-width: 34px;
            min-height: 34px;
            padding: 0 6px;
            box-shadow: none;
        }}
        .header-tool-btn:hover, .header-tool-btn > button:hover {{
            background-color: {card};
            border-color: {border};
            color: {accent};
        }}
        .header-tool-btn-active {{
            background-color: {pill};
            background-image: none;
            color: {accent};
            border: 1px solid {accent};
            border-radius: 9px;
            min-width: 34px;
            min-height: 34px;
            padding: 0 6px;
            box-shadow: none;
        }}
        .header-pill {{
            background-color: {card};
            background-image: none;
            color: {text};
            border: 1px solid {border};
            border-radius: 999px;
            min-height: 30px;
            padding: 2px 12px;
            font-size: 12px;
            font-weight: 700;
            box-shadow: none;
        }}
        .header-pill:hover {{
            border-color: {accent};
            color: {accent};
        }}
        .header-pill-active {{
            background-color: {pill};
            background-image: none;
            color: {accent};
            border: 1px solid {accent};
            border-radius: 999px;
            min-height: 30px;
            padding: 2px 12px;
            font-size: 12px;
            font-weight: 800;
            box-shadow: none;
        }}
        menubar {{
            background-color: {gutter};
            background-image: none;
            color: {text};
            border-bottom: 1px solid {border};
            padding: 2px 8px;
            font-weight: 600;
        }}
        menubar > item {{
            background-color: transparent;
            padding: 4px 10px;
            border-radius: 7px;
            color: {text};
        }}
        menubar > item:hover, menubar > item:selected {{
            background-color: {accent};
            color: {accent_fg};
        }}
        popover.menu contents, popover contents {{
            background-color: {card};
            color: {text};
            border: 1px solid {border};
            border-radius: 12px;
            padding: 6px;
        }}
        popover.menu modelbutton {{
            padding: 7px 12px;
            border-radius: 8px;
            color: {text};
            font-weight: 600;
        }}
        popover.menu modelbutton:hover {{
            background-color: {accent};
            color: {accent_fg};
        }}
        .deck-container {{
            background-color: {bg};
            border-top: 1px solid {border};
            padding: 10px 14px;
        }}
        .deck-card {{
            background-color: {gutter};
            border: 1px solid {border};
            border-radius: 12px;
            padding: 10px 14px;
        }}
        .deck-heading {{
            font-size: 11px;
            font-weight: 800;
            letter-spacing: 0.06em;
            color: {accent};
        }}
        .deck-lbl {{
            font-size: 12px;
            font-weight: 700;
            color: {muted};
        }}
        .deck-val {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 11.5px;
            font-weight: 700;
            color: {accent};
        }}
        .bottom-bar {{
            background-color: {gutter};
            border-top: 1px solid {border};
            padding: 8px 14px 6px 14px;
        }}
        .time-lbl {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 12px;
            font-weight: 700;
            color: {text};
        }}
        .time-muted {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 12px;
            font-weight: 600;
            color: {muted};
        }}
        .studio-btn {{
            background-color: {card};
            background-image: none;
            border: 1px solid {border};
            border-radius: 9px;
            min-height: 32px;
            min-width: 32px;
            padding: 2px 9px;
            color: {text};
            font-weight: 700;
            font-size: 12px;
            box-shadow: none;
        }}
        .studio-btn:hover {{
            background-color: {hover_bg};
            border-color: {accent};
            color: {accent};
        }}
        .studio-btn-active {{
            background-color: {pill};
            background-image: none;
            border: 1px solid {accent};
            border-radius: 9px;
            min-height: 32px;
            min-width: 32px;
            padding: 2px 9px;
            color: {accent};
            font-weight: 800;
            font-size: 12px;
            box-shadow: none;
        }}
        .play-hero-btn {{
            background-color: {accent};
            background-image: none;
            color: {accent_fg};
            border-radius: 999px;
            min-width: 40px;
            min-height: 40px;
            padding: 0;
            border: none;
            box-shadow: 0 3px 12px {pill};
        }}
        .play-hero-btn:hover {{
            opacity: 0.92;
        }}
        .playlist-panel {{
            background-color: {gutter};
            border-left: 1px solid {border};
            color: {text};
        }}
        .playlist-header {{
            padding: 10px 12px 6px 12px;
            border-bottom: 1px solid {border};
        }}
        .playlist-title {{
            font-size: 14px;
            font-weight: 800;
            color: {text};
        }}
        .playlist-count {{
            background-color: {pill};
            color: {accent};
            border-radius: 999px;
            padding: 1px 8px;
            font-size: 11px;
            font-weight: 800;
        }}
        entry.playlist-search {{
            background-color: {card};
            color: {text};
            border: 1px solid {border};
            border-radius: 9px;
            min-height: 32px;
            margin: 8px 10px 4px 10px;
            padding: 0 8px;
            font-size: 12.5px;
        }}
        entry.playlist-search:focus-within {{
            border-color: {accent};
        }}
        list.playlist-list {{
            background-color: transparent;
            padding: 4px 8px;
        }}
        list.playlist-list > row {{
            background-color: transparent;
            border-radius: 10px;
            padding: 8px 10px;
            margin: 2px 0;
            color: {text};
            border: 1px solid transparent;
            border-left: 3px solid transparent;
        }}
        list.playlist-list > row:hover {{
            background-color: {hover_bg};
        }}
        list.playlist-list > row:selected {{
            background-color: {pill};
            border-color: {border};
            border-left: 3px solid {accent};
            color: {text};
        }}
        .pl-row-title {{
            font-size: 12.5px;
            font-weight: 700;
            color: {text};
        }}
        .pl-row-meta {{
            font-size: 11px;
            font-weight: 500;
            color: {muted};
        }}
        .pl-row-idx {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 11px;
            font-weight: 800;
            color: {accent};
            min-width: 22px;
        }}
        .playlist-footer {{
            border-top: 1px solid {border};
            padding: 6px 12px;
            font-size: 11.5px;
            font-weight: 600;
            color: {muted};
        }}
        .osd-pill {{
            background-color: rgba(10, 14, 24, 0.86);
            border: 1.2px solid {accent};
            border-radius: 10px;
            padding: 6px 14px;
            color: #ffffff;
            font-weight: 800;
            font-size: 13px;
        }}
        .subtitle-pill {{
            background-color: rgba(8, 10, 18, 0.82);
            border: 1px solid rgba(255, 255, 255, 0.16);
            border-radius: 12px;
            padding: 8px 20px;
            color: #f8fafc;
            font-family: "Heebo", "Noto Sans", sans-serif;
            font-size: 20px;
            font-weight: 700;
            text-shadow: 0 2px 6px rgba(0, 0, 0, 0.92);
        }}
        .status-strip {{
            background-color: {bg};
            border-top: 1px solid {border};
            padding: 4px 14px;
            font-size: 11.5px;
            color: {muted};
        }}
        .status-pill {{
            background-color: {pill};
            border: 1px solid {accent};
            border-radius: 999px;
            padding: 1px 9px;
            font-size: 10.5px;
            font-weight: 700;
            color: {accent};
        }}
        scale {{
            padding: 3px 0;
        }}
        scale trough {{
            min-height: 6px;
            min-width: 56px;
            border-radius: 999px;
            background-color: {card};
            border: 1px solid {border};
        }}
        scale highlight {{
            border-radius: 999px;
            background-color: {accent};
        }}
        scale slider {{
            min-width: 14px;
            min-height: 14px;
            border-radius: 999px;
            background-color: #ffffff;
            border: 2.5px solid {accent};
            margin: -5px;
        }}
        scrollbar slider {{
            min-width: 6px;
            min-height: 24px;
            border: none;
            margin: 2px;
            border-radius: 999px;
            background-color: {scroll_thumb};
        }}
        "#,
        bg = t.bg,
        gutter = t.gutter,
        card = t.card,
        text = t.text,
        muted = t.muted,
        accent = t.accent,
        accent_fg = accent_fg,
        pill = t.pill,
        border = t.border,
        hover_bg = hover_bg,
        scroll_thumb = scroll_thumb,
    );
    s.css_provider.load_from_string(&css);
    s.status_theme_pill.set_text(t.name);
    sync_shader_cfg(s);
}

fn load_srt_into_state(s: &mut AppState, srt_path: &Path, announce: bool) {
    match parse_srt_file(srt_path) {
        Ok(cues) if !cues.is_empty() => {
            let n = cues.len();
            s.subtitles = cues;
            s.subtitles_on = true;
            s.last_sub_text.clear();
            set_btn_active(&s.btn_cc, true);
            if announce {
                let name = srt_path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or("subtitles.srt");
                show_osd(s, format!("💬 Subtitles: {name} ({n} cues)"));
            }
        }
        Ok(_) => {
            if announce {
                show_osd(s, "💬 SRT file had no valid cues");
            }
        }
        Err(e) => {
            if announce {
                show_osd(s, format!("💬 SRT error: {e}"));
            }
        }
    }
}

fn save_frame_snapshot(state: &Rc<RefCell<AppState>>) {
    let mut s = state.borrow_mut();
    let Some(ref surf) = s.current_surface else {
        show_osd(&mut s, "No active video frame to capture");
        return;
    };

    let mut out_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let pics = out_dir.join("Pictures");
    if pics.is_dir() {
        out_dir = pics;
    }

    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let file_path = out_dir.join(format!(
        "StudioVulkanCinema_Snap_{}_{:03}.png",
        dur.as_secs(),
        dur.subsec_millis()
    ));

    match File::create(&file_path) {
        Ok(mut f) => {
            if surf.write_to_png(&mut f).is_ok() {
                let msg = format!("📸 Snapshot saved: {}", file_path.display());
                s.status_left.set_text(&msg);
                show_osd(&mut s, "📸 Snapshot PNG Saved!");
            } else {
                s.status_left.set_text("Snapshot error: PNG encoding failed");
                show_osd(&mut s, "Snapshot PNG failed");
            }
        }
        Err(e) => {
            s.status_left.set_text(&format!("Snapshot error: {e}"));
        }
    }
}

fn load_and_play_video(state: &Rc<RefCell<AppState>>, idx: usize) {
    let path = {
        let s = state.borrow();
        let Some(item) = s.playlist.get(idx) else {
            return;
        };
        std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone())
    };

    let Ok(uri) = url::Url::from_file_path(&path) else {
        return;
    };

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Video")
        .to_string();

    let companion_srt = find_companion_srt(&path);

    let (playlist_box, row, seek_scale) = {
        let mut s = state.borrow_mut();
        let _ = s.pipeline.set_state(gst::State::Null);
        s.pipeline.set_property("uri", uri.as_str());
        let _ = s.pipeline.set_state(gst::State::Playing);
        s.is_playing = true;
        s.at_eos = false;
        s.current_idx = Some(idx);
        s.playback_rate = 1.0;
        s.seeking_lock = true;
        s.ab_start_ms = None;
        s.ab_end_ms = None;
        s.last_ab_seek = None;
        s.btn_ab.set_label("A–B");
        set_btn_active(&s.btn_ab, false);
        s.subtitles.clear();
        s.last_sub_text.clear();
        s.sub_lbl.set_visible(false);
        s.last_frame_instant = None;
        s.btn_speed.set_label("1.00x");
        s.btn_play.set_icon_name("media-playback-pause-symbolic");
        s.hdr_title.set_title(&stem);
        s.hdr_title.set_subtitle(s.shader_cfg.mode.label());
        s.window
            .set_title(Some(&format!("{stem} — Studio Vulkan Cinema V3.0")));
        s.status_left.set_text(&path.display().to_string());

        if let Some(ref srt) = companion_srt {
            load_srt_into_state(&mut s, srt, false);
            let n = s.subtitles.len();
            set_btn_active(&s.btn_cc, s.subtitles_on);
            show_osd(&mut s, format!("▶  {stem}  •  💬 {n} Subtitles"));
        } else {
            set_btn_active(&s.btn_cc, false);
            show_osd(&mut s, format!("▶  {stem}"));
        }

        let target_name = idx.to_string();
        let mut found_row = None;
        let mut i = 0;
        while let Some(r) = s.playlist_box.row_at_index(i) {
            if r.widget_name().as_str() == target_name {
                found_row = Some(r);
                break;
            }
            i += 1;
        }
        (s.playlist_box.clone(), found_row, s.seek_scale.clone())
    };
    if let Some(row) = row {
        playlist_box.select_row(Some(&row));
    }
    seek_scale.set_value(0.0);
    state.borrow_mut().seeking_lock = false;
    rebuild_playlist_ui(state);
}

fn rebuild_playlist_ui(state: &Rc<RefCell<AppState>>) {
    let s = state.borrow();
    while let Some(child) = s.playlist_box.first_child() {
        s.playlist_box.remove(&child);
    }
    let query = s.playlist_query.trim().to_lowercase();
    let mut total_bytes: u64 = 0;
    let mut selected_row: Option<gtk::ListBoxRow> = None;

    for (i, item) in s.playlist.iter().enumerate() {
        let p = &item.path;
        let size = item.size_bytes;
        total_bytes = total_bytes.saturating_add(size);

        let stem = p.file_stem().and_then(|n| n.to_str()).unwrap_or("Video");
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase())
            .unwrap_or_else(|| "VIDEO".to_string());
        if !query.is_empty() && !stem.to_lowercase().contains(&query) {
            continue;
        }

        let is_active = s.current_idx == Some(i);
        let row_box = GtkBox::new(Orientation::Horizontal, 8);
        let idx_lbl = Label::new(Some(&if is_active {
            "▶".to_string()
        } else {
            format!("{:02}", i + 1)
        }));
        idx_lbl.add_css_class("pl-row-idx");
        idx_lbl.set_xalign(0.5);

        let meta_col = GtkBox::new(Orientation::Vertical, 1);
        meta_col.set_hexpand(true);
        let title_lbl = Label::new(Some(stem));
        title_lbl.add_css_class("pl-row-title");
        title_lbl.set_xalign(0.0);
        title_lbl.set_max_width_chars(24);
        title_lbl.set_ellipsize(pango::EllipsizeMode::End);

        let info_lbl = Label::new(Some(&format!("{ext}  •  {}", format_file_size(size))));
        info_lbl.add_css_class("pl-row-meta");
        info_lbl.set_xalign(0.0);

        meta_col.append(&title_lbl);
        meta_col.append(&info_lbl);
        row_box.append(&idx_lbl);
        row_box.append(&meta_col);

        let row = gtk::ListBoxRow::new();
        // שומרים את האינדקס האמיתי ב-widget_name כדי שבחירה בזמן חיפוש תפעיל את הקובץ הנכון!
        row.set_widget_name(&i.to_string());
        row.set_child(Some(&row_box));
        s.playlist_box.append(&row);
        if is_active {
            selected_row = Some(row);
        }
    }

    if let Some(row) = selected_row {
        s.playlist_box.select_row(Some(&row));
    }
    let count = s.playlist.len();
    s.playlist_count_lbl.set_text(&count.to_string());
    s.playlist_footer_lbl.set_text(&format!(
        "{count} {}  •  {}",
        if count == 1 { "file" } else { "files" },
        format_file_size(total_bytes)
    ));
}

fn clear_playlist(state: &Rc<RefCell<AppState>>) {
    let seek_scale = {
        let mut s = state.borrow_mut();
        let _ = s.pipeline.set_state(gst::State::Null);
        if let Ok(mut raw_g) = s.last_raw_frame.lock() {
            *raw_g = None;
        }
        if let Ok(mut proc_g) = s.latest_processed.lock() {
            *proc_g = None;
        }
        s.playlist.clear();
        s.current_idx = None;
        s.is_playing = false;
        s.at_eos = false;
        s.playback_rate = 1.0;
        s.btn_speed.set_label("1.00x");
        s.ab_start_ms = None;
        s.ab_end_ms = None;
        s.last_ab_seek = None;
        s.btn_ab.set_label("A–B");
        set_btn_active(&s.btn_ab, false);
        s.current_surface = None;
        s.last_frame_instant = None;
        s.measured_fps = 0.0;
        s.shader_ms_smooth = 0.0;
        s.ambilight_smooth = AmbilightEdges::default();
        s.r_bins = [0.0; 32];
        s.g_bins = [0.0; 32];
        s.b_bins = [0.0; 32];
        s.luma_bins = [0.0; 32];
        s.vector_bins = [[0; 32]; 32];
        s.audio_spectrum = [0.0; 32];
        s.audio_peaks = [0.0; 32];
        s.audio_hold = [0; 32];
        s.video_res.clear();
        s.subtitles.clear();
        s.last_sub_text.clear();
        s.sub_lbl.set_visible(false);
        s.btn_play.set_icon_name("media-playback-start-symbolic");
        set_btn_active(&s.btn_cc, false);
        s.hdr_title.set_title("Studio Vulkan Cinema");
        s.hdr_title.set_subtitle("Vulkan GSK • 32-Bit Audio DSP");
        s.window.set_title(Some("Studio Vulkan Cinema V3.0"));
        s.time_lbl.set_text("00:00");
        s.dur_lbl.set_text("00:00");
        s.status_res_pill.set_text("Video: Idle");
        s.status_left.set_text("Playlist cleared — Drop Video or .SRT files");
        s.seeking_lock = true;
        s.video_canvas.queue_draw();
        s.seek_scale.clone()
    };
    seek_scale.set_value(0.0);
    state.borrow_mut().seeking_lock = false;
    rebuild_playlist_ui(state);
}

fn add_files_to_playlist(state: &Rc<RefCell<AppState>>, paths: Vec<PathBuf>) {
    let mut first_new: Option<usize> = None;
    let mut srt_dropped: Option<PathBuf> = None;
    {
        let mut s = state.borrow_mut();
        for raw_p in paths {
            let p = std::fs::canonicalize(&raw_p).unwrap_or(raw_p);
            if is_srt_file(&p) {
                srt_dropped = Some(p);
            } else if is_video_file(&p) && !s.playlist.iter().any(|it| it.path == p) {
                let size_bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                if first_new.is_none() {
                    first_new = Some(s.playlist.len());
                }
                s.playlist.push(PlaylistItem {
                    path: p,
                    size_bytes,
                });
            }
        }
    }
    rebuild_playlist_ui(state);
    if let Some(idx) = first_new {
        load_and_play_video(state, idx);
    }
    if let Some(srt) = srt_dropped {
        load_srt_into_state(&mut state.borrow_mut(), &srt, true);
    }
}

fn prompt_open_videos(state: &Rc<RefCell<AppState>>) {
    let filter = FileFilter::new();
    filter.set_name(Some("Video Files (MP4, MKV, WebM, AVI, MOV)"));
    for ext in VIDEO_EXTS {
        filter.add_suffix(ext);
    }
    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);

    let win = state.borrow().window.clone();
    let dlg = FileDialog::builder()
        .title("Open Video Files")
        .filters(&filters)
        .modal(true)
        .build();

    let st = Rc::clone(state);
    dlg.open_multiple(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(files) = res {
            let mut list = Vec::new();
            for i in 0..files.n_items() {
                if let Some(item) = files.item(i) {
                    if let Ok(gfile) = item.downcast::<gio::File>() {
                        if let Some(p) = gfile.path() {
                            list.push(p);
                        }
                    }
                }
            }
            add_files_to_playlist(&st, list);
        }
    });
}

fn prompt_open_subtitles(state: &Rc<RefCell<AppState>>) {
    let filter = FileFilter::new();
    filter.set_name(Some("SRT Subtitles (*.srt)"));
    filter.add_suffix("srt");
    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);

    let win = state.borrow().window.clone();
    let dlg = FileDialog::builder()
        .title("Load SRT Subtitles")
        .filters(&filters)
        .modal(true)
        .build();

    let st = Rc::clone(state);
    dlg.open(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(gfile) = res {
            if let Some(p) = gfile.path() {
                load_srt_into_state(&mut st.borrow_mut(), &p, true);
            }
        }
    });
}

fn draw_four_edge_ambilight(
    cr: &Context,
    vx: f64,
    vy: f64,
    dw: f64,
    dh: f64,
    edges: &AmbilightEdges,
    spread: f64,
) {
    let (tr, tg, tb) = edges.top;
    let (br, bg, bb) = edges.bottom;
    let (lr, lg, lb) = edges.left;
    let (rr, rg, rb) = edges.right;

    let mr = (tr + br + lr + rr) * 0.25;
    let mg = (tg + bg + lg + rg) * 0.25;
    let mb = (tb + bb + lb + rb) * 0.25;

    // 14 concentric Gaussian-weighted rounded rectangles painted with directional
    // Top↔Bottom and Left↔Right gradients: 100% seamless organic Philips Ambilight halo
    // with silky rounded corners and ZERO square corner artifacts in GSK Vulkan!
    const RINGS: usize = 14;
    for i in (1..=RINGS).rev() {
        let t = i as f64 / RINGS as f64;
        let d = t * spread;
        let a = 0.048 * (-t * t * 3.1).exp();
        let rad = 10.0 + d * 0.92;

        // Vertical directional glow (Top -> Bottom)
        let gv = LinearGradient::new(vx, vy - d, vx, vy + dh + d);
        gv.add_color_stop_rgba(0.0, tr, tg, tb, a);
        gv.add_color_stop_rgba(0.5, mr, mg, mb, a * 0.65);
        gv.add_color_stop_rgba(1.0, br, bg, bb, a);
        let _ = cr.set_source(&gv);
        rounded_rect(cr, vx - d, vy - d, dw + 2.0 * d, dh + 2.0 * d, rad);
        let _ = cr.fill();

        // Horizontal directional glow (Left -> Right)
        let gh = LinearGradient::new(vx - d, vy, vx + dw + d, vy);
        gh.add_color_stop_rgba(0.0, lr, lg, lb, a);
        gh.add_color_stop_rgba(0.5, mr, mg, mb, a * 0.65);
        gh.add_color_stop_rgba(1.0, rr, rg, rb, a);
        let _ = cr.set_source(&gh);
        rounded_rect(cr, vx - d, vy - d, dw + 2.0 * d, dh + 2.0 * d, rad);
        let _ = cr.fill();
    }
}

fn draw_split_divider(
    cr: &Context,
    vx: f64,
    vy: f64,
    dw: f64,
    dh: f64,
    ratio: f32,
    shader_name: &str,
    th: &VideoTheme,
) {
    let div_x = vx + dw * (ratio as f64);
    let (ar, ag, ab) = th.accent_rgb;

    // Soft neon glow behind vertical split line
    cr.set_source_rgba(ar, ag, ab, 0.28);
    cr.set_line_width(7.0);
    cr.move_to(div_x, vy);
    cr.line_to(div_x, vy + dh);
    let _ = cr.stroke();

    // Sharp neon divider core
    cr.set_source_rgba(ar, ag, ab, 0.96);
    cr.set_line_width(1.8);
    cr.move_to(div_x, vy);
    cr.line_to(div_x, vy + dh);
    let _ = cr.stroke();

    // Interactive circular drag grip in vertical center
    let cy = vy + dh * 0.5;
    cr.set_source_rgba(0.05, 0.06, 0.11, 0.92);
    cr.arc(div_x, cy, 15.0, 0.0, 2.0 * PI);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(ar, ag, ab, 0.95);
    cr.set_line_width(1.8);
    let _ = cr.stroke();

    // Left/Right chevron arrows inside grip
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
    cr.move_to(div_x - 3.0, cy - 4.0);
    cr.line_to(div_x - 8.0, cy);
    cr.line_to(div_x - 3.0, cy + 4.0);
    cr.close_path();
    let _ = cr.fill();

    cr.move_to(div_x + 3.0, cy - 4.0);
    cr.line_to(div_x + 8.0, cy);
    cr.line_to(div_x + 3.0, cy + 4.0);
    cr.close_path();
    let _ = cr.fill();

    // Compact "RAW" (left) and Shader Name (right) badges near top
    cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(10.0);
    let tag_y = vy + 12.0;

    // RAW badge (left of line)
    let raw_w = 42.0;
    if div_x - vx > raw_w + 14.0 {
        cr.set_source_rgba(0.04, 0.05, 0.09, 0.80);
        rounded_rect(cr, div_x - raw_w - 8.0, tag_y, raw_w, 20.0, 5.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        cr.set_source_rgba(0.95, 0.96, 1.0, 0.92);
        cr.move_to(div_x - raw_w + 2.0, tag_y + 13.5);
        let _ = cr.show_text("RAW");
    }

    // Shader badge (right of line)
    let sh_w = (shader_name.len() as f64 * 6.5 + 16.0).max(58.0);
    if vx + dw - div_x > sh_w + 14.0 {
        cr.set_source_rgba(0.04, 0.05, 0.09, 0.82);
        rounded_rect(cr, div_x + 8.0, tag_y, sh_w, 20.0, 5.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(ar, ag, ab, 0.78);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        cr.set_source_rgba(ar, ag, ab, 0.98);
        cr.move_to(div_x + 16.0, tag_y + 13.5);
        let _ = cr.show_text(shader_name);
    }

    // Compact split ratio pill underneath circular drag grip
    let pct_txt = format!("{}%", (ratio * 100.0).round() as i32);
    let pct_w = 38.0;
    let pct_y = (cy + 21.0).min(vy + dh - 22.0);
    cr.set_source_rgba(0.04, 0.05, 0.09, 0.84);
    rounded_rect(cr, div_x - pct_w * 0.5, pct_y, pct_w, 18.0, 5.0);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(ar, ag, ab, 0.72);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    cr.set_source_rgba(0.95, 0.97, 1.0, 0.95);
    if let Ok(ext) = cr.text_extents(&pct_txt) {
        cr.move_to(div_x - ext.width() * 0.5 - ext.x_bearing(), pct_y + 12.5);
    } else {
        cr.move_to(div_x - 12.0, pct_y + 12.5);
    }
    let _ = cr.show_text(&pct_txt);
}

#[allow(clippy::too_many_arguments)]
fn draw_magnifier_loupe(
    cr: &Context,
    surf: &ImageSurface,
    wf: f64,
    hf: f64,
    mx: f64,
    my: f64,
    px: i32,
    py: i32,
    rgb: (u8, u8, u8),
    scale_x: f64,
    scale_y: f64,
    th: &VideoTheme,
) {
    let radius = 108.0;
    let lx = mx.clamp(radius + 14.0, (wf - radius - 14.0).max(radius + 14.0));
    let ly = my.clamp(radius + 14.0, (hf - radius - 42.0).max(radius + 14.0));
    let (ar, ag, ab) = th.accent_rgb;

    // 1. Zoomed circular lens (3.5x display magnification centered on (px, py))
    let _ = cr.save();
    cr.arc(lx, ly, radius, 0.0, 2.0 * PI);
    cr.clip();

    cr.set_source_rgb(0.02, 0.02, 0.04);
    cr.rectangle(lx - radius, ly - radius, radius * 2.0, radius * 2.0);
    let _ = cr.fill();

    let zoom_x = (scale_x * 3.5).clamp(2.5, 10.0);
    let zoom_y = (scale_y * 3.5).clamp(2.5, 10.0);
    cr.translate(lx - (px as f64 + 0.5) * zoom_x, ly - (py as f64 + 0.5) * zoom_y);
    cr.scale(zoom_x, zoom_y);
    let pat = SurfacePattern::create(surf);
    pat.set_filter(Filter::Nearest);
    let _ = cr.set_source(&pat);
    let _ = cr.paint();
    let _ = cr.restore();

    // 2. Center precision crosshair reticle
    cr.set_source_rgba(ar, ag, ab, 0.90);
    cr.set_line_width(1.2);
    cr.move_to(lx - 13.0, ly);
    cr.line_to(lx - 4.0, ly);
    cr.move_to(lx + 4.0, ly);
    cr.line_to(lx + 13.0, ly);
    cr.move_to(lx, ly - 13.0);
    cr.line_to(lx, ly - 4.0);
    cr.move_to(lx, ly + 4.0);
    cr.line_to(lx, ly + 13.0);
    let _ = cr.stroke();
    cr.rectangle(lx - 2.5, ly - 2.5, 5.0, 5.0);
    let _ = cr.stroke();

    // 3. Glowing neon ring around lens
    cr.set_source_rgba(ar, ag, ab, 0.25);
    cr.set_line_width(6.0);
    cr.arc(lx, ly, radius + 1.0, 0.0, 2.0 * PI);
    let _ = cr.stroke();

    cr.set_source_rgba(ar, ag, ab, 0.95);
    cr.set_line_width(2.0);
    cr.arc(lx, ly, radius, 0.0, 2.0 * PI);
    let _ = cr.stroke();

    // 4. Pixel Inspector Info Pill underneath lens: Color Swatch + XY + HEX + RGB
    let (r, g, b) = rgb;
    let info = format!(
        "3.5x  ({px},{py})  #{r:02X}{g:02X}{b:02X}  RGB({r},{g},{b})"
    );
    cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(10.0);
    let pill_w = (info.len() as f64 * 6.2 + 30.0).max(210.0);
    let pill_h = 24.0;
    let pill_x = (lx - pill_w * 0.5).clamp(8.0, (wf - pill_w - 8.0).max(8.0));
    let pill_y = (ly + radius + 8.0).min(hf - pill_h - 6.0);

    cr.set_source_rgba(0.04, 0.05, 0.09, 0.88);
    rounded_rect(cr, pill_x, pill_y, pill_w, pill_h, 7.0);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(ar, ag, ab, 0.72);
    cr.set_line_width(1.1);
    let _ = cr.stroke();

    // Live color swatch box
    cr.set_source_rgb(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    rounded_rect(cr, pill_x + 7.0, pill_y + 5.0, 14.0, 14.0, 3.0);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.65);
    cr.set_line_width(0.9);
    let _ = cr.stroke();

    cr.set_source_rgba(0.96, 0.98, 1.0, 0.95);
    cr.move_to(pill_x + 26.0, pill_y + 15.5);
    let _ = cr.show_text(&info);
}

fn draw_studio_hud(cr: &Context, wf: f64, s: &AppState, th: &VideoTheme) {
    let hud_w = 256.0;
    let hud_h = 154.0;
    let hx = (wf - hud_w - 16.0).max(12.0);
    let top_inset = if s.window.is_fullscreen() {
        s.toolbar_view.top_bar_height() as f64
    } else {
        0.0
    };
    let hy = 16.0 + top_inset;

    cr.set_source_rgba(0.04, 0.05, 0.09, 0.82);
    rounded_rect(cr, hx, hy, hud_w, hud_h, 11.0);
    let _ = cr.fill_preserve();

    let (ar, ag, ab) = th.accent_rgb;
    cr.set_source_rgba(ar, ag, ab, 0.54);
    cr.set_line_width(1.1);
    let _ = cr.stroke();

    // Line 1: Mode + Shader Name
    cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(9.5);
    cr.set_source_rgba(ar, ag, ab, 0.95);
    cr.move_to(hx + 10.0, hy + 14.0);
    let title = match s.hud_mode {
        HudMode::Scope => format!("RGB SCOPE • {}", s.shader_cfg.mode.short_name()),
        HudMode::Vector => format!("VECTORSCOPE • {}", s.shader_cfg.mode.short_name()),
        HudMode::Off => String::new(),
    };
    let _ = cr.show_text(&title);

    // Line 2: Live Rust Performance Telemetry (FPS • X.Xms Shader)
    let ms = s.shader_ms_smooth;
    let (pr, pg, pb) = if ms < 4.0 {
        (0.16, 0.95, 0.62)
    } else if ms < 12.0 {
        (0.98, 0.78, 0.24)
    } else {
        (1.0, 0.36, 0.42)
    };
    cr.set_font_size(9.0);
    cr.set_source_rgba(pr, pg, pb, 0.95);
    cr.move_to(hx + 10.0, hy + 26.0);
    let _ = cr.show_text(&format!("{:.1} FPS • {:.2}ms Rust Shader", s.measured_fps, ms));

    let inner_x = hx + 10.0;
    let inner_w = hud_w - 20.0;
    let bar_w = inner_w / 32.0;

    // Top Visual Panel: RGB Waveform Parade OR Broadcast Chroma Vectorscope
    match s.hud_mode {
        HudMode::Scope => {
            let luma_base = hy + 78.0;
            let luma_h = 44.0;

            for (i, &v) in s.luma_bins.iter().enumerate() {
                let bh = (v as f64 * luma_h).clamp(1.0, luma_h);
                let bx = inner_x + i as f64 * bar_w;
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                cr.rectangle(bx, luma_base - bh, (bar_w - 1.0).max(1.0), bh);
                let _ = cr.fill();
            }

            cr.set_line_cap(LineCap::Round);
            cr.set_line_join(LineJoin::Round);
            cr.set_line_width(1.5);
            for (bins, col) in [
                (&s.r_bins, (1.0, 0.28, 0.36)),
                (&s.g_bins, (0.20, 0.95, 0.55)),
                (&s.b_bins, (0.20, 0.68, 1.0)),
            ] {
                cr.set_source_rgba(col.0, col.1, col.2, 0.86);
                for (i, &v) in bins.iter().enumerate() {
                    let x = inner_x + (i as f64 + 0.5) * bar_w;
                    let y = luma_base - (v as f64 * luma_h).clamp(1.0, luma_h);
                    if i == 0 {
                        cr.move_to(x, y);
                    } else {
                        cr.line_to(x, y);
                    }
                }
                let _ = cr.stroke();
            }
        }
        HudMode::Vector => {
            // Broadcast circular Chroma Vectorscope (Cb horizontal, Cr vertical)
            let vcx = hx + hud_w * 0.5;
            let vcy = hy + 58.0;
            let vr = 26.0;

            // Concentric graticule rings + crosshairs
            cr.set_source_rgba(ar, ag, ab, 0.22);
            cr.set_line_width(0.8);
            cr.arc(vcx, vcy, vr, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.arc(vcx, vcy, vr * 0.5, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.move_to(vcx - vr, vcy);
            cr.line_to(vcx + vr, vcy);
            cr.move_to(vcx, vcy - vr);
            cr.line_to(vcx, vcy + vr);
            let _ = cr.stroke();

            // Target color labels around perimeter (R, Mg, B, Cy, G, Yl)
            cr.set_font_size(7.5);
            for (lbl, ang_deg, col) in [
                ("R", -103.0f64, (1.0, 0.30, 0.35)),
                ("Mg", -61.0, (0.95, 0.32, 0.88)),
                ("B", 15.0, (0.25, 0.62, 1.0)),
                ("Cy", 77.0, (0.12, 0.94, 0.98)),
                ("G", 119.0, (0.20, 0.94, 0.48)),
                ("Yl", -165.0, (0.98, 0.90, 0.24)),
            ] {
                let rad = ang_deg.to_radians();
                let tx = vcx + rad.cos() * (vr + 9.0) - 4.0;
                let ty = vcy + rad.sin() * (vr + 7.0) + 2.5;
                cr.set_source_rgba(col.0, col.1, col.2, 0.82);
                cr.move_to(tx, ty);
                let _ = cr.show_text(lbl);
            }

            // Plot 32×32 Cb/Cr chroma cloud in hue-true RGB glow
            let cell = (vr * 2.0) / 32.0;
            for cr_i in 0..32 {
                for cb_i in 0..32 {
                    let dens = s.vector_bins[cr_i][cb_i];
                    if dens < 12 {
                        continue;
                    }
                    let u_raw = (cb_i as f64 - 15.5) / 15.5;
                    let v_raw = (cr_i as f64 - 15.5) / 15.5;
                    let u = u_raw * 0.88;
                    let v = v_raw * 0.88;
                    if u * u + v * v > 1.0 {
                        continue;
                    }
                    let px = vcx + u * vr;
                    let py = vcy - v * vr;
                    // Approximate YCbCr -> RGB with mid-luma for glowing chroma dot
                    let rf = (0.65 + 1.15 * v_raw).clamp(0.12, 1.0);
                    let gf = (0.65 - 0.30 * u_raw - 0.60 * v_raw).clamp(0.12, 1.0);
                    let bf = (0.65 + 1.40 * u_raw).clamp(0.12, 1.0);
                    let alpha = (dens as f64 / 255.0).clamp(0.22, 0.96);
                    cr.set_source_rgba(rf, gf, bf, alpha);
                    cr.rectangle(px - cell * 0.5, py - cell * 0.5, cell.max(1.6), cell.max(1.6));
                    let _ = cr.fill();
                }
            }
        }
        HudMode::Off => return,
    }

    // Divider line
    cr.set_source_rgba(ar, ag, ab, 0.25);
    cr.set_line_width(0.8);
    cr.move_to(hx + 10.0, hy + 88.0);
    cr.line_to(hx + hud_w - 10.0, hy + 88.0);
    let _ = cr.stroke();

    // Bottom Half: 32-Band Audio RTA with Peak Hold
    cr.set_font_size(9.0);
    cr.set_source_rgba(0.96, 0.50, 0.85, 0.92);
    cr.move_to(hx + 10.0, hy + 100.0);
    let _ = cr.show_text("32-BIT FLOAT AUDIO RTA");

    let rta_base = hy + 144.0;
    let rta_h = 38.0;
    let grad = LinearGradient::new(inner_x, 0.0, inner_x + inner_w, 0.0);
    grad.add_color_stop_rgba(0.0, ar, ag, ab, 0.94);
    grad.add_color_stop_rgba(1.0, 0.96, 0.36, 0.82, 0.94);

    for i in 0..32 {
        let val = s.audio_spectrum[i].clamp(0.0, 1.0) as f64;
        let bh = (val * rta_h).clamp(1.5, rta_h);
        let bx = inner_x + i as f64 * bar_w;
        let _ = cr.set_source(&grad);
        cr.rectangle(bx, rta_base - bh, (bar_w - 1.2).max(1.2), bh);
        let _ = cr.fill();

        let pk = s.audio_peaks[i].clamp(0.0, 1.0) as f64;
        if pk > 0.05 {
            let py = rta_base - pk * rta_h;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
            cr.rectangle(bx, py - 1.8, (bar_w - 1.2).max(1.2), 1.6);
            let _ = cr.fill();
        }
    }
}

fn show_about_dialog(win: &adw::ApplicationWindow) {
    let dlg = adw::AboutDialog::builder()
        .application_name("Studio Vulkan Cinema")
        .application_icon(APP_ID)
        .version("3.0.0")
        .developer_name("Shay Kadosh")
        .copyright("© 2000–2026 Shay Kadosh. All Rights Reserved.")
        .comments(
            "GTK 4 + libadwaita Native Wayland Vulkan Video Player\n\
             • 10 Studio Cinema Themes & toggleable Classic MenuBar\n\
             • 4-Edge Ambilight + 5 Real-Time Shaders (HDR, CRT, FLIR, Edge, Raw)\n\
             • Split-Screen Compare (Draggable Divider) & 3.5× Magnifier Loupe\n\
             • 2-Card Studio Deck: Color Grading + 32-Bit Float 3-Band EQ & Cinema Punch\n\
             • Hebrew CP1255 & UTF-8 .SRT Subtitles, Frame Step, A–B Loop & Vectorscope HUD",
        )
        .build();
    dlg.present(Some(win));
}

fn make_deck_slider(
    name: &str,
    min: f64,
    max: f64,
    step: f64,
    init: f64,
    init_txt: &str,
) -> (Label, Scale, Label) {
    let name_lbl = Label::new(Some(name));
    name_lbl.add_css_class("deck-lbl");
    name_lbl.set_xalign(0.0);
    let scale = Scale::with_range(Orientation::Horizontal, min, max, step);
    scale.set_draw_value(false);
    scale.set_value(init);
    scale.set_width_request(60);
    scale.set_hexpand(true);
    let val_lbl = Label::new(Some(init_txt));
    val_lbl.add_css_class("deck-val");
    val_lbl.set_width_request(44);
    val_lbl.set_xalign(1.0);
    (name_lbl, scale, val_lbl)
}

/// בונה מודל תפריטים אחיד (משמש גם את תפריט ה-`≡` ב-HeaderBar וגם את שורת התפריטים הקלאסית)
fn build_unified_menu_model() -> (gio::Menu, gio::Menu) {
    let root = gio::Menu::new();

    let file_menu = gio::Menu::new();
    file_menu.append(Some("Open Video Files…"), Some("app.open_files"));
    file_menu.append(Some("Load Subtitles (.srt)…"), Some("app.open_subs"));
    file_menu.append(Some("Save Frame Snapshot (PNG)"), Some("app.snapshot"));
    let file_pl = gio::Menu::new();
    file_pl.append(Some("Toggle Playlist Sidebar"), Some("app.toggle_playlist"));
    file_pl.append(Some("Clear Playlist"), Some("app.clear_playlist"));
    file_menu.append_section(None, &file_pl);
    let file_quit = gio::Menu::new();
    file_quit.append(Some("Quit"), Some("app.quit"));
    file_menu.append_section(None, &file_quit);
    root.append_submenu(Some("File"), &file_menu);

    let play_menu = gio::Menu::new();
    play_menu.append(Some("Play / Pause (Space)"), Some("app.play_toggle"));
    play_menu.append(Some("Step Forward 1 Frame (.)"), Some("app.step_fwd"));
    play_menu.append(Some("Step Backward 1 Frame (,)"), Some("app.step_back"));
    play_menu.append(Some("A–B Repeat Loop (B)"), Some("app.ab_cycle"));
    play_menu.append(Some("Toggle Loop Video (L)"), Some("app.loop_toggle"));
    play_menu.append(Some("Toggle Subtitles (V)"), Some("app.subs_toggle"));
    play_menu.append(Some("Mute / Unmute (M)"), Some("app.mute_toggle"));
    play_menu.append(Some("Fullscreen (F11)"), Some("app.fullscreen"));
    let speed_menu = gio::Menu::new();
    for (lbl, act) in [
        ("0.50×", "app.speed_050"),
        ("0.75×", "app.speed_075"),
        ("1.00× (Normal)", "app.speed_100"),
        ("1.25×", "app.speed_125"),
        ("1.50×", "app.speed_150"),
        ("2.00×", "app.speed_200"),
    ] {
        speed_menu.append(Some(lbl), Some(act));
    }
    play_menu.append_submenu(Some("Playback Speed"), &speed_menu);
    root.append_submenu(Some("Playback"), &play_menu);

    let shader_menu = gio::Menu::new();
    shader_menu.append(Some("HDR Cinema (ToneMap + CAS)"), Some("app.shader_hdr"));
    shader_menu.append(Some("Cyberpunk CRT (+ Chromatic)"), Some("app.shader_crt"));
    shader_menu.append(Some("Thermal IR Vision (FLIR)"), Some("app.shader_thermal"));
    shader_menu.append(Some("Neon Edge Vision (Sobel)"), Some("app.shader_edge"));
    shader_menu.append(Some("Direct Raw (Bypass)"), Some("app.shader_raw"));
    let shader_tools = gio::Menu::new();
    shader_tools.append(Some("Split-Screen Compare (X)"), Some("app.toggle_split"));
    shader_tools.append(Some("Magnifier Loupe 3.5× (G)"), Some("app.toggle_loupe"));
    shader_tools.append(Some("4-Edge Ambilight (A)"), Some("app.toggle_ambilight"));
    shader_menu.append_section(None, &shader_tools);
    root.append_submenu(Some("Shaders"), &shader_menu);

    let dsp_menu = gio::Menu::new();
    dsp_menu.append(Some("32-Bit Cinema Punch (+3.8dB)"), Some("app.toggle_punch"));
    dsp_menu.append(Some("Open Studio Deck (EQ + Grading)"), Some("app.toggle_deck"));
    root.append_submenu(Some("Audio DSP"), &dsp_menu);

    let view_menu = gio::Menu::new();
    view_menu.append(Some("Show Classic Menu Bar (Alt+M)"), Some("app.toggle_menubar"));
    view_menu.append(Some("Toggle Playlist Sidebar (Ctrl+B)"), Some("app.toggle_playlist"));
    view_menu.append(Some("Toggle Studio Deck (D)"), Some("app.toggle_deck"));
    view_menu.append(Some("Cycle HUD: Scope / Vector / OFF (H)"), Some("app.cycle_hud"));
    view_menu.append(Some("Cycle Aspect: Fit / Fill / 16:9 (Z)"), Some("app.aspect_cycle"));
    root.append_submenu(Some("View"), &view_menu);

    let theme_menu = gio::Menu::new();
    for (i, t) in THEMES.iter().enumerate() {
        theme_menu.append(Some(t.name), Some(&format!("app.theme_{i}")));
    }
    root.append_submenu(Some("Themes"), &theme_menu);

    let help_menu = gio::Menu::new();
    help_menu.append(Some("About Studio Vulkan Cinema"), Some("app.about"));
    root.append_submenu(Some("Help"), &help_menu);

    (root, theme_menu)
}

fn build_ui(app: &adw::Application) {
    let _ = gst::init();

    let css_provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 100,
        );
    }

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Studio Vulkan Cinema V3.0")
        .default_width(1260)
        .default_height(780)
        .icon_name(APP_ID)
        .build();
    window.add_css_class("studio-window");
    window.set_size_request(780, 520);

    // ── 1. AdwHeaderBar מודרני + שורת תפריטים קלאסית מתקפלת (Alt+M) ──────────
    let (menu_model, theme_menu_model) = build_unified_menu_model();
    let menubar = PopoverMenuBar::from_model(Some(&menu_model));
    let menubar_revealer = Revealer::builder()
        .transition_type(RevealerTransitionType::SlideDown)
        .transition_duration(160)
        .reveal_child(false)
        .child(&menubar)
        .build();

    let header_bar = adw::HeaderBar::builder()
        .centering_policy(adw::CenteringPolicy::Loose)
        .build();
    header_bar.add_css_class("studio-header");

    let hdr_title = adw::WindowTitle::new("Studio Vulkan Cinema", "Vulkan GSK • 32-Bit Audio DSP");
    header_bar.set_title_widget(Some(&hdr_title));

    let hdr_left = GtkBox::new(Orientation::Horizontal, 4);
    hdr_left.set_valign(Align::Center);

    let btn_open = Button::builder()
        .icon_name("document-open-symbolic")
        .tooltip_text("Open Video Files (Ctrl+O)")
        .build();
    btn_open.add_css_class("header-tool-btn");

    let btn_snap = Button::builder()
        .icon_name("camera-photo-symbolic")
        .tooltip_text("Save Current Shader Frame as PNG in ~/Pictures (Key: C)")
        .build();
    btn_snap.add_css_class("header-tool-btn");

    let btn_shader = Button::with_label(VulkanShaderMode::HdrCinema.label());
    btn_shader.add_css_class("header-pill-active");
    btn_shader.set_tooltip_text(Some("Cycle Real-Time Vulkan Shader (Key: S)"));

    let btn_deck = Button::with_label("Deck");
    btn_deck.add_css_class("header-pill");
    btn_deck.set_tooltip_text(Some("Live Color Grading & 32-Bit Audio EQ Deck (Key: D)"));

    hdr_left.append(&btn_open);
    hdr_left.append(&btn_snap);
    hdr_left.append(&btn_shader);
    hdr_left.append(&btn_deck);
    header_bar.pack_start(&hdr_left);

    let hdr_right = GtkBox::new(Orientation::Horizontal, 4);
    hdr_right.set_valign(Align::Center);

    let btn_split = Button::builder()
        .icon_name("view-dual-symbolic")
        .tooltip_text("Split-Screen Compare Raw vs Shader — Drag Line! (Key: X)")
        .build();
    btn_split.add_css_class("header-tool-btn");

    let btn_loupe = Button::builder()
        .icon_name("zoom-in-symbolic")
        .tooltip_text("3.5× Magnifier Loupe & Pixel Inspector (Hold Shift or Key: G)")
        .build();
    btn_loupe.add_css_class("header-tool-btn");

    let btn_ambilight = Button::with_label("Ambilight");
    btn_ambilight.add_css_class("header-pill-active");
    btn_ambilight.set_tooltip_text(Some("Toggle 4-Edge Ambilight Cinema Glow (Key: A)"));

    let btn_playlist = Button::with_label("Playlist");
    btn_playlist.add_css_class("header-pill");
    btn_playlist.set_tooltip_text(Some("Toggle Playlist Sidebar (Ctrl+B)"));

    hdr_right.append(&btn_split);
    hdr_right.append(&btn_loupe);
    hdr_right.append(&btn_ambilight);
    hdr_right.append(&btn_playlist);

    let theme_popover = PopoverMenu::from_model(Some(&theme_menu_model));
    let btn_theme_menu = MenuButton::builder()
        .icon_name("applications-graphics-symbolic")
        .popover(&theme_popover)
        .tooltip_text("Choose Studio Cinema Theme (10 Themes)")
        .build();
    btn_theme_menu.add_css_class("header-tool-btn");
    btn_theme_menu.set_valign(Align::Center);

    let main_menu_popover = PopoverMenu::from_model_full(&menu_model, PopoverMenuFlags::NESTED);
    let main_menu_btn = MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .popover(&main_menu_popover)
        .tooltip_text("Menu (File, Playback, Shaders, Audio DSP, View, Themes, Help)")
        .build();
    main_menu_btn.add_css_class("header-tool-btn");
    main_menu_btn.set_valign(Align::Center);

    header_bar.pack_end(&main_menu_btn);
    header_bar.pack_end(&btn_theme_menu);
    header_bar.pack_end(&hdr_right);

    // ── 2. Center Stage: Vulkan DrawingArea + OSD & Subtitle Overlay ─────────
    let stage_row = GtkBox::new(Orientation::Horizontal, 0);
    stage_row.set_vexpand(true);

    let video_canvas = DrawingArea::new();
    video_canvas.set_hexpand(true);
    video_canvas.set_vexpand(true);
    video_canvas.set_focusable(true);
    video_canvas.set_can_focus(true);

    let osd_lbl = Label::new(None);
    osd_lbl.add_css_class("osd-pill");
    osd_lbl.set_halign(Align::Start);
    osd_lbl.set_valign(Align::Start);
    osd_lbl.set_margin_start(18);
    osd_lbl.set_margin_top(18);
    osd_lbl.set_can_target(false);
    osd_lbl.set_visible(false);

    let sub_lbl = Label::new(None);
    sub_lbl.add_css_class("subtitle-pill");
    sub_lbl.set_halign(Align::Center);
    sub_lbl.set_valign(Align::End);
    sub_lbl.set_margin_bottom(24);
    sub_lbl.set_margin_start(36);
    sub_lbl.set_margin_end(36);
    sub_lbl.set_wrap(true);
    sub_lbl.set_justify(Justification::Center);
    sub_lbl.set_can_target(false);
    sub_lbl.set_visible(false);

    let video_overlay = Overlay::new();
    video_overlay.set_hexpand(true);
    video_overlay.set_vexpand(true);
    video_overlay.set_child(Some(&video_canvas));
    video_overlay.add_overlay(&osd_lbl);
    video_overlay.add_overlay(&sub_lbl);

    // סרגל צד Playlist מודרני עם חיפוש חי, מונה קבצים, הוספה וניקוי
    // חשוב: `set_hexpand(false)` + `set_visible` מונעים מ-`pl_spacer` להרחיב את ה-Revealer ל-50% מהחלון!
    let playlist_panel = GtkBox::new(Orientation::Vertical, 0);
    playlist_panel.add_css_class("playlist-panel");
    playlist_panel.set_width_request(296);
    playlist_panel.set_hexpand(false);
    playlist_panel.set_halign(Align::End);

    let pl_hdr = GtkBox::new(Orientation::Horizontal, 8);
    pl_hdr.add_css_class("playlist-header");
    let pl_title = Label::new(Some("Playlist"));
    pl_title.add_css_class("playlist-title");
    let playlist_count_lbl = Label::new(Some("0"));
    playlist_count_lbl.add_css_class("playlist-count");
    let pl_spacer = GtkBox::new(Orientation::Horizontal, 0);
    pl_spacer.set_hexpand(true);
    let btn_pl_add = Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add Video Files")
        .build();
    btn_pl_add.add_css_class("header-tool-btn");
    let btn_pl_clear = Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text("Clear Playlist")
        .build();
    btn_pl_clear.add_css_class("header-tool-btn");
    pl_hdr.append(&pl_title);
    pl_hdr.append(&playlist_count_lbl);
    pl_hdr.append(&pl_spacer);
    pl_hdr.append(&btn_pl_add);
    pl_hdr.append(&btn_pl_clear);

    let playlist_search = SearchEntry::builder()
        .placeholder_text("Search playlist…")
        .build();
    playlist_search.add_css_class("playlist-search");
    playlist_search.set_hexpand(false);

    let playlist_box = ListBox::new();
    playlist_box.add_css_class("playlist-list");
    playlist_box.set_selection_mode(SelectionMode::Single);

    let playlist_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .propagate_natural_width(false)
        .hexpand(false)
        .vexpand(true)
        .width_request(296)
        .child(&playlist_box)
        .build();

    let playlist_footer_lbl = Label::new(Some("0 files  •  0 B"));
    playlist_footer_lbl.add_css_class("playlist-footer");
    playlist_footer_lbl.set_xalign(0.0);

    playlist_panel.append(&pl_hdr);
    playlist_panel.append(&playlist_search);
    playlist_panel.append(&playlist_scroll);
    playlist_panel.append(&playlist_footer_lbl);

    let playlist_revealer = Revealer::builder()
        .transition_type(RevealerTransitionType::SlideLeft)
        .transition_duration(180)
        .reveal_child(false)
        .hexpand(false)
        .visible(false)
        .child(&playlist_panel)
        .build();
    playlist_revealer.connect_child_revealed_notify(|rev| {
        if !rev.reveals_child() && !rev.is_child_revealed() {
            rev.set_visible(false);
        }
    });

    stage_row.append(&video_overlay);
    stage_row.append(&playlist_revealer);

    // ── 3. Live Studio Deck דו-כרטיסי (Color Grading + 32-Bit Audio EQ) ──────
    let deck_container = GtkBox::new(Orientation::Horizontal, 12);
    deck_container.add_css_class("deck-container");
    deck_container.set_homogeneous(true);

    // כרטיס שמאלי: עיבוד תמונה Vulkan (2x2 Grid מסודר)
    let grade_card = GtkBox::new(Orientation::Vertical, 8);
    grade_card.add_css_class("deck-card");
    let grade_hdr_row = GtkBox::new(Orientation::Horizontal, 8);
    let lbl_grade_hdr = Label::new(Some("VULKAN COLOR GRADING"));
    lbl_grade_hdr.add_css_class("deck-heading");
    lbl_grade_hdr.set_hexpand(true);
    lbl_grade_hdr.set_xalign(0.0);
    let deck_shader_pill = Label::new(Some(VulkanShaderMode::HdrCinema.label()));
    deck_shader_pill.add_css_class("status-pill");
    grade_hdr_row.append(&lbl_grade_hdr);
    grade_hdr_row.append(&deck_shader_pill);

    let grade_grid = Grid::new();
    grade_grid.set_column_spacing(12);
    grade_grid.set_row_spacing(6);
    let (ln_bright, sl_bright, lbl_bright) =
        make_deck_slider("Bright", -50.0, 50.0, 1.0, 0.0, "0%");
    let (ln_contrast, sl_contrast, lbl_contrast) =
        make_deck_slider("Contrast", 50.0, 200.0, 1.0, 100.0, "100%");
    let (ln_sat, sl_sat, lbl_sat) = make_deck_slider("Saturation", 0.0, 250.0, 1.0, 100.0, "100%");
    let (ln_sharp, sl_sharp, lbl_sharp) = make_deck_slider("Sharpness", 0.0, 200.0, 2.0, 0.0, "0%");

    grade_grid.attach(&ln_bright, 0, 0, 1, 1);
    grade_grid.attach(&sl_bright, 1, 0, 1, 1);
    grade_grid.attach(&lbl_bright, 2, 0, 1, 1);
    grade_grid.attach(&ln_contrast, 3, 0, 1, 1);
    grade_grid.attach(&sl_contrast, 4, 0, 1, 1);
    grade_grid.attach(&lbl_contrast, 5, 0, 1, 1);
    grade_grid.attach(&ln_sat, 0, 1, 1, 1);
    grade_grid.attach(&sl_sat, 1, 1, 1, 1);
    grade_grid.attach(&lbl_sat, 2, 1, 1, 1);
    grade_grid.attach(&ln_sharp, 3, 1, 1, 1);
    grade_grid.attach(&sl_sharp, 4, 1, 1, 1);
    grade_grid.attach(&lbl_sharp, 5, 1, 1, 1);

    grade_card.append(&grade_hdr_row);
    grade_card.append(&grade_grid);

    // כרטיס ימני: 32-Bit Audio DSP EQ + Cinema Punch + Reset
    let eq_card = GtkBox::new(Orientation::Vertical, 8);
    eq_card.add_css_class("deck-card");
    let eq_hdr_row = GtkBox::new(Orientation::Horizontal, 8);
    let lbl_eq_hdr = Label::new(Some("32-BIT AUDIO DSP & EQ"));
    lbl_eq_hdr.add_css_class("deck-heading");
    lbl_eq_hdr.set_hexpand(true);
    lbl_eq_hdr.set_xalign(0.0);
    let btn_punch = Button::with_label("Cinema Punch");
    btn_punch.add_css_class("studio-btn");
    btn_punch.set_tooltip_text(Some("Toggle 32-Bit Cinema Punch (+3.8dB Soft-Knee Compressor)"));
    let btn_deck_reset = Button::with_label("Reset");
    btn_deck_reset.add_css_class("studio-btn");
    btn_deck_reset.set_tooltip_text(Some("Reset all Color Grading & Audio EQ sliders to neutral"));
    eq_hdr_row.append(&lbl_eq_hdr);
    eq_hdr_row.append(&btn_punch);
    eq_hdr_row.append(&btn_deck_reset);

    let eq_grid = Grid::new();
    eq_grid.set_column_spacing(10);
    eq_grid.set_row_spacing(4);
    eq_grid.set_valign(Align::Center);
    let (ln_bass, sl_bass, lbl_bass) = make_deck_slider("Bass", -12.0, 12.0, 0.5, 0.0, "0dB");
    let (ln_vocal, sl_vocal, lbl_vocal) = make_deck_slider("Vocal", -12.0, 12.0, 0.5, 0.0, "0dB");
    let (ln_treble, sl_treble, lbl_treble) = make_deck_slider("Air", -12.0, 12.0, 0.5, 0.0, "0dB");
    eq_grid.attach(&ln_bass, 0, 0, 1, 1);
    eq_grid.attach(&sl_bass, 1, 0, 1, 1);
    eq_grid.attach(&lbl_bass, 2, 0, 1, 1);
    eq_grid.attach(&ln_vocal, 0, 1, 1, 1);
    eq_grid.attach(&sl_vocal, 1, 1, 1, 1);
    eq_grid.attach(&lbl_vocal, 2, 1, 1, 1);
    eq_grid.attach(&ln_treble, 0, 2, 1, 1);
    eq_grid.attach(&sl_treble, 1, 2, 1, 1);
    eq_grid.attach(&lbl_treble, 2, 2, 1, 1);
    grade_grid.set_valign(Align::Center);
    deck_container.set_vexpand(false);

    eq_card.append(&eq_hdr_row);
    eq_card.append(&eq_grid);

    deck_container.append(&grade_card);
    deck_container.append(&eq_card);

    let deck_revealer = Revealer::builder()
        .transition_type(RevealerTransitionType::SlideUp)
        .transition_duration(180)
        .reveal_child(false)
        .vexpand(false)
        .visible(false)
        .child(&deck_container)
        .build();
    deck_revealer.connect_child_revealed_notify(|rev| {
        if !rev.reveals_child() && !rev.is_child_revealed() {
            rev.set_visible(false);
        }
    });

    // ── 4. Bottom Transport Bar מודרני עם כפתור Play עגול ופס Seek רחב ──────
    let bottom_bar = GtkBox::new(Orientation::Vertical, 6);
    bottom_bar.add_css_class("bottom-bar");

    let seek_row = GtkBox::new(Orientation::Horizontal, 10);
    let time_lbl = Label::new(Some("00:00"));
    time_lbl.add_css_class("time-lbl");
    time_lbl.set_width_request(48);
    time_lbl.set_xalign(0.0);

    let seek_scale = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 0.2);
    seek_scale.set_draw_value(false);
    seek_scale.set_hexpand(true);

    let dur_lbl = Label::new(Some("00:00"));
    dur_lbl.add_css_class("time-muted");
    dur_lbl.set_width_request(48);
    dur_lbl.set_xalign(1.0);

    seek_row.append(&time_lbl);
    seek_row.append(&seek_scale);
    seek_row.append(&dur_lbl);

    let transport_row = GtkBox::new(Orientation::Horizontal, 5);
    transport_row.set_valign(Align::Center);

    let btn_prev = Button::builder()
        .icon_name("media-skip-backward-symbolic")
        .tooltip_text("Previous Video")
        .build();
    btn_prev.add_css_class("studio-btn");

    let btn_step_back = Button::with_label("◀|");
    btn_step_back.add_css_class("studio-btn");
    btn_step_back.set_tooltip_text(Some("Step Backward 1 Frame (Key: ,)"));

    let btn_back5 = Button::with_label("-5s");
    btn_back5.add_css_class("studio-btn");
    btn_back5.set_tooltip_text(Some("Seek Back 5 Seconds (Left Arrow)"));

    let btn_play = Button::builder()
        .icon_name("media-playback-start-symbolic")
        .tooltip_text("Play / Pause (Space)")
        .build();
    btn_play.add_css_class("play-hero-btn");

    let btn_fwd5 = Button::with_label("+5s");
    btn_fwd5.add_css_class("studio-btn");
    btn_fwd5.set_tooltip_text(Some("Seek Forward 5 Seconds (Right Arrow)"));

    let btn_step_fwd = Button::with_label("|▶");
    btn_step_fwd.add_css_class("studio-btn");
    btn_step_fwd.set_tooltip_text(Some("Step Forward 1 Frame (Key: .)"));

    let btn_next = Button::builder()
        .icon_name("media-skip-forward-symbolic")
        .tooltip_text("Next Video")
        .build();
    btn_next.add_css_class("studio-btn");

    let tr_sep = Separator::new(Orientation::Vertical);
    tr_sep.set_margin_start(4);
    tr_sep.set_margin_end(4);

    let btn_loop = Button::builder()
        .icon_name("media-playlist-repeat-symbolic")
        .tooltip_text("Loop Video (Key: L)")
        .build();
    btn_loop.add_css_class("studio-btn");

    let btn_ab = Button::with_label("A–B");
    btn_ab.add_css_class("studio-btn");
    btn_ab.set_tooltip_text(Some("Set Point A → Point B Repeat Loop (Key: B)"));

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let btn_cc = Button::with_label("CC");
    btn_cc.add_css_class("studio-btn");
    btn_cc.set_tooltip_text(Some("Toggle Subtitles or Load .SRT File (Key: V)"));

    let btn_speed = Button::with_label("1.00x");
    btn_speed.add_css_class("studio-btn");
    btn_speed.set_tooltip_text(Some("Pitch-Preserving Playback Speed (scaletempo)"));

    let btn_aspect = Button::with_label(AspectMode::Fit.label());
    btn_aspect.add_css_class("studio-btn");
    btn_aspect.set_tooltip_text(Some("Cycle Aspect Ratio: Fit / Fill / 16:9 (Key: Z)"));

    let btn_hud = Button::with_label(HudMode::Scope.label());
    btn_hud.add_css_class("studio-btn-active");
    btn_hud.set_tooltip_text(Some("Cycle HUD: RGB Scope / Vectorscope / OFF (Key: H)"));

    let btn_mute = Button::builder()
        .icon_name("audio-volume-high-symbolic")
        .tooltip_text("Mute / Unmute (Key: M)")
        .build();
    btn_mute.add_css_class("studio-btn");

    let vol_lbl = Label::new(Some("100%"));
    vol_lbl.add_css_class("time-lbl");
    vol_lbl.set_width_request(40);
    vol_lbl.set_xalign(1.0);

    let vol_scale = Scale::with_range(Orientation::Horizontal, 0.0, 150.0, 1.0);
    vol_scale.set_draw_value(false);
    vol_scale.set_value(100.0);
    vol_scale.set_width_request(92);

    let btn_fullscreen = Button::builder()
        .icon_name("view-fullscreen-symbolic")
        .tooltip_text("Fullscreen (F / F11 / Double-Click)")
        .build();
    btn_fullscreen.add_css_class("studio-btn");

    for w in [
        btn_prev.upcast_ref::<gtk::Widget>(),
        btn_step_back.upcast_ref(),
        btn_back5.upcast_ref(),
        btn_play.upcast_ref(),
        btn_fwd5.upcast_ref(),
        btn_step_fwd.upcast_ref(),
        btn_next.upcast_ref(),
        tr_sep.upcast_ref(),
        btn_loop.upcast_ref(),
        btn_ab.upcast_ref(),
        spacer.upcast_ref(),
        btn_cc.upcast_ref(),
        btn_speed.upcast_ref(),
        btn_aspect.upcast_ref(),
        btn_hud.upcast_ref(),
        btn_mute.upcast_ref(),
        vol_lbl.upcast_ref(),
        vol_scale.upcast_ref(),
        btn_fullscreen.upcast_ref(),
    ] {
        transport_row.append(w);
    }

    bottom_bar.append(&seek_row);
    bottom_bar.append(&transport_row);

    // ── 5. Status Strip ──────────────────────────────────────────────────────
    let status_strip = GtkBox::new(Orientation::Horizontal, 8);
    status_strip.add_css_class("status-strip");
    let status_left = Label::new(Some("Ready — GSK Vulkan V3.0 • Drop Video or .SRT Subtitles"));
    status_left.set_xalign(0.0);
    status_left.set_hexpand(true);
    status_left.set_ellipsize(pango::EllipsizeMode::Middle);

    let status_res_pill = Label::new(Some("Video: Idle"));
    status_res_pill.add_css_class("status-pill");
    let status_vk_pill = Label::new(Some("Vulkan GSK • 32-Bit Audio"));
    status_vk_pill.add_css_class("status-pill");
    let status_theme_pill = Label::new(Some(THEMES[0].name));
    status_theme_pill.add_css_class("status-pill");

    status_strip.append(&status_left);
    status_strip.append(&status_res_pill);
    status_strip.append(&status_vk_pill);
    status_strip.append(&status_theme_pill);

    // ── הרכבת שלד libadwaita המלא (`ToolbarView` + `ToastOverlay`) ───────────
    // `deck_revealer` יושב בתוך `bottom_stack` מעל `bottom_bar` כדי שבמצב מסך מלא
    // הוא לא יוסתר מתחת ל-`bottom_bar` ויירד/יעלה חלק ביחד עם הפאנל התחתון!
    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&stage_row));

    let bottom_stack = GtkBox::new(Orientation::Vertical, 0);
    bottom_stack.append(&deck_revealer);
    bottom_stack.append(&bottom_bar);
    bottom_stack.append(&status_strip);

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header_bar);
    toolbar_view.add_top_bar(&menubar_revealer);
    toolbar_view.set_content(Some(&toast_overlay));
    toolbar_view.add_bottom_bar(&bottom_stack);
    window.set_content(Some(&toolbar_view));

    // לחיצה על כפתורים/סליידרים לא תחטוף פוקוס מהקנבס, כדי ש-Space וחצים יעבדו תמיד
    for w in [
        btn_open.upcast_ref::<gtk::Widget>(),
        btn_snap.upcast_ref(),
        btn_shader.upcast_ref(),
        btn_deck.upcast_ref(),
        btn_split.upcast_ref(),
        btn_loupe.upcast_ref(),
        btn_ambilight.upcast_ref(),
        btn_playlist.upcast_ref(),
        btn_theme_menu.upcast_ref(),
        main_menu_btn.upcast_ref(),
        btn_pl_add.upcast_ref(),
        btn_pl_clear.upcast_ref(),
        btn_punch.upcast_ref(),
        btn_deck_reset.upcast_ref(),
        btn_prev.upcast_ref(),
        btn_step_back.upcast_ref(),
        btn_back5.upcast_ref(),
        btn_play.upcast_ref(),
        btn_fwd5.upcast_ref(),
        btn_step_fwd.upcast_ref(),
        btn_next.upcast_ref(),
        btn_loop.upcast_ref(),
        btn_ab.upcast_ref(),
        btn_cc.upcast_ref(),
        btn_speed.upcast_ref(),
        btn_aspect.upcast_ref(),
        btn_hud.upcast_ref(),
        btn_mute.upcast_ref(),
        btn_fullscreen.upcast_ref(),
        seek_scale.upcast_ref(),
        vol_scale.upcast_ref(),
        sl_bright.upcast_ref(),
        sl_contrast.upcast_ref(),
        sl_sat.upcast_ref(),
        sl_sharp.upcast_ref(),
        sl_bass.upcast_ref(),
        sl_vocal.upcast_ref(),
        sl_treble.upcast_ref(),
    ] {
        w.set_focus_on_click(false);
    }

    let init_cfg = ShaderConfig {
        mode: VulkanShaderMode::HdrCinema,
        accent_u8: THEMES[0].accent_u8,
        ..Default::default()
    };
    let shared_shader_cfg = Arc::new(Mutex::new(init_cfg));
    let latest_processed = Arc::new(Mutex::new(None));
    let last_raw_frame = Arc::new(Mutex::new(None));
    let frame_duration_ns = Arc::new(AtomicU64::new(33_333_333));

    let (pipeline, equalizer, audiodynamic, punch_boost, volume_elem) = build_gstreamer_pipeline(
        Arc::clone(&shared_shader_cfg),
        Arc::clone(&latest_processed),
        Arc::clone(&last_raw_frame),
        Arc::clone(&frame_duration_ns),
    );

    let state = Rc::new(RefCell::new(AppState {
        theme_idx: 0,
        shader_cfg: init_cfg,
        aspect_mode: AspectMode::Fit,
        hud_mode: HudMode::Scope,
        ambilight_on: true,
        cinema_punch: false,
        loop_single: false,
        loupe_pinned: false,
        shift_held: false,
        deck_open: false,
        show_menubar: false,
        subtitles_on: true,
        muted: false,
        volume_pct: 100.0,
        prev_volume_pct: 100.0,
        playback_rate: 1.0,
        is_playing: false,
        at_eos: false,
        seeking_lock: false,
        dragging_seek: false,
        deck_lock: false,
        show_playlist: false,
        playlist: Vec::new(),
        playlist_query: String::new(),
        current_idx: None,
        video_res: String::new(),
        last_mouse_move: Instant::now(),
        last_global_mouse_pos: (-1.0, -1.0),
        chrome_hover_count: 0,
        osd_until: Instant::now(),
        chrome_visible: true,
        video_rect: (0.0, 0.0, 1.0, 1.0),
        img_transform: (0.0, 0.0, 1.0, 1.0),
        dragging_split: false,
        drag_start_x: 0.0,
        mouse_pos: (0.0, 0.0),
        mouse_inside: false,
        ab_start_ms: None,
        ab_end_ms: None,
        last_ab_seek: None,
        subtitles: Vec::new(),
        last_sub_text: String::new(),
        last_frame_instant: None,
        measured_fps: 0.0,
        shader_ms_smooth: 0.0,
        pipeline,
        equalizer,
        audiodynamic,
        punch_boost,
        volume_elem,
        shared_shader_cfg,
        latest_processed,
        last_raw_frame,
        frame_duration_ns,
        current_surface: None,
        ambilight_smooth: AmbilightEdges::default(),
        r_bins: [0.0; 32],
        g_bins: [0.0; 32],
        b_bins: [0.0; 32],
        luma_bins: [0.0; 32],
        vector_bins: [[0; 32]; 32],
        audio_spectrum: [0.03; 32],
        audio_peaks: [0.03; 32],
        audio_hold: [0; 32],
        css_provider,
        window: window.clone(),
        toolbar_view: toolbar_view.clone(),
        hdr_title,
        menubar_revealer: menubar_revealer.clone(),
        deck_revealer: deck_revealer.clone(),
        playlist_revealer: playlist_revealer.clone(),
        video_canvas: video_canvas.clone(),
        osd_lbl,
        sub_lbl,
        playlist_box: playlist_box.clone(),
        playlist_count_lbl,
        playlist_footer_lbl,
        time_lbl,
        dur_lbl,
        seek_scale: seek_scale.clone(),
        vol_scale: vol_scale.clone(),
        vol_lbl,
        btn_play: btn_play.clone(),
        btn_mute: btn_mute.clone(),
        btn_cc: btn_cc.clone(),
        btn_shader: btn_shader.clone(),
        btn_split: btn_split.clone(),
        btn_loupe: btn_loupe.clone(),
        btn_deck: btn_deck.clone(),
        btn_ambilight: btn_ambilight.clone(),
        btn_hud: btn_hud.clone(),
        btn_punch: btn_punch.clone(),
        btn_loop: btn_loop.clone(),
        btn_ab: btn_ab.clone(),
        btn_aspect: btn_aspect.clone(),
        btn_speed: btn_speed.clone(),
        btn_playlist: btn_playlist.clone(),
        main_menu_btn: main_menu_btn.clone(),
        btn_theme_menu: btn_theme_menu.clone(),
        deck_shader_pill,
        status_left,
        status_res_pill,
        status_vk_pill,
        status_theme_pill,
        sl_bright: sl_bright.clone(),
        sl_contrast: sl_contrast.clone(),
        sl_sat: sl_sat.clone(),
        sl_sharp: sl_sharp.clone(),
        sl_bass: sl_bass.clone(),
        sl_vocal: sl_vocal.clone(),
        sl_treble: sl_treble.clone(),
        lbl_bright: lbl_bright.clone(),
        lbl_contrast: lbl_contrast.clone(),
        lbl_sat: lbl_sat.clone(),
        lbl_sharp: lbl_sharp.clone(),
        lbl_bass: lbl_bass.clone(),
        lbl_vocal: lbl_vocal.clone(),
        lbl_treble: lbl_treble.clone(),
    }));

    apply_theme(&mut state.borrow_mut());

    // Safe volume delta helper (drops RefCell borrow before calling set_value)
    let apply_volume_delta = |st: &Rc<RefCell<AppState>>, delta: f64| {
        let (scale, old_vol, new_vol, was_muted) = {
            let s = st.borrow();
            (
                s.vol_scale.clone(),
                s.volume_pct,
                (s.volume_pct + delta).clamp(0.0, 150.0),
                s.muted,
            )
        };
        if (new_vol - old_vol).abs() > 0.05 {
            scale.set_value(new_vol);
        } else if was_muted && delta > 0.0 && new_vol > 0.5 {
            let mut s = st.borrow_mut();
            s.muted = false;
            s.volume_elem.set_property("mute", false);
            s.volume_elem
                .set_property("volume", (new_vol / 100.0).clamp(0.0, 1.5));
            s.btn_mute.set_icon_name("audio-volume-high-symbolic");
            s.vol_lbl.set_text(&format!("{}%", new_vol.round() as i32));
        }
        let mut s = st.borrow_mut();
        s.last_mouse_move = Instant::now();
        show_osd(&mut s, format!("🔊 Volume: {}%", new_vol.round() as i32));
    };

    // ── VULKAN STAGE RENDERER (Ambilight + Video + Split + Loupe + HUD) ──────
    {
        let st = Rc::clone(&state);
        video_canvas.set_draw_func(move |_, cr, w, h| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            let wf = w as f64;
            let hf = h as f64;
            let th = &THEMES[s.theme_idx];

            cr.set_source_rgb(0.025, 0.025, 0.045);
            cr.rectangle(0.0, 0.0, wf, hf);
            let _ = cr.fill();

            let is_fs = s.window.is_fullscreen();
            let pad = if is_fs && !s.ambilight_on {
                0.0
            } else if s.ambilight_on {
                42.0
            } else {
                6.0
            };
            let avail_w = (wf - pad * 2.0).max(64.0);
            let avail_h = (hf - pad * 2.0).max(64.0);

            // Compute layout & sample pixel BEFORE cr.set_source_surface (exclusive refcount == 1)
            let loupe_active = (s.loupe_pinned || s.shift_held) && s.mouse_inside;
            let aspect_mode = s.aspect_mode;
            let mouse_pos = s.mouse_pos;
            let mut loupe_sample: Option<(i32, i32, (u8, u8, u8))> = None;
            let mut new_rects: Option<((f64, f64, f64, f64), (f64, f64, f64, f64))> = None;

            if let Some(ref mut surf) = s.current_surface {
                let sw = surf.width().max(1);
                let sh = surf.height().max(1);
                let swf = sw as f64;
                let shf = sh as f64;

                let (draw_w, draw_h, scale_x, scale_y) = match aspect_mode {
                    AspectMode::Fit => {
                        let sc = (avail_w / swf).min(avail_h / shf);
                        (swf * sc, shf * sc, sc, sc)
                    }
                    AspectMode::FillCrop => {
                        let sc = (avail_w / swf).max(avail_h / shf);
                        (avail_w, avail_h, sc, sc)
                    }
                    AspectMode::Force16x9 => {
                        let target_w = avail_w.min(avail_h * (16.0 / 9.0));
                        let target_h = target_w * (9.0 / 16.0);
                        (target_w, target_h, target_w / swf, target_h / shf)
                    }
                };

                let vx = (wf - draw_w) * 0.5;
                let vy = (hf - draw_h) * 0.5;
                let img_x = (wf - swf * scale_x) * 0.5;
                let img_y = (hf - shf * scale_y) * 0.5;

                if loupe_active {
                    let px = (((mouse_pos.0 - img_x) / scale_x).floor() as i32).clamp(0, sw - 1);
                    let py = (((mouse_pos.1 - img_y) / scale_y).floor() as i32).clamp(0, sh - 1);
                    let stride = surf.stride() as usize;
                    let mut rgb = (0u8, 0u8, 0u8);
                    if let Ok(data) = surf.data() {
                        let idx = (py as usize) * stride + (px as usize) * 4;
                        if idx + 2 < data.len() {
                            rgb = (data[idx + 2], data[idx + 1], data[idx]);
                        }
                    }
                    loupe_sample = Some((px, py, rgb));
                }

                new_rects = Some(((vx, vy, draw_w, draw_h), (img_x, img_y, scale_x, scale_y)));
            }
            if let Some((vr, it)) = new_rects {
                s.video_rect = vr;
                s.img_transform = it;
            }

            if let Some(ref surf) = s.current_surface {
                let (vx, vy, draw_w, draw_h) = s.video_rect;
                let (img_x, img_y, scale_x, scale_y) = s.img_transform;

                // 1. TRUE 4-SIDED DIRECTIONAL AMBILIGHT CINEMA GLOW
                if s.ambilight_on {
                    draw_four_edge_ambilight(
                        cr,
                        vx,
                        vy,
                        draw_w,
                        draw_h,
                        &s.ambilight_smooth,
                        54.0,
                    );
                }

                // 2. PAINT SHADER-PROCESSED VIDEO FRAME WITH CINEMA CORNERS
                let _ = cr.save();
                rounded_rect(cr, vx, vy, draw_w, draw_h, if is_fs { 0.0 } else { 8.0 });
                cr.clip();
                cr.translate(img_x, img_y);
                cr.scale(scale_x, scale_y);
                let _ = cr.set_source_surface(surf, 0.0, 0.0);
                let _ = cr.paint();
                let _ = cr.restore();

                if !is_fs {
                    let (tr, tg, tb) = th.accent_rgb;
                    cr.set_source_rgba(tr, tg, tb, 0.40);
                    cr.set_line_width(1.2);
                    rounded_rect(cr, vx, vy, draw_w, draw_h, 8.0);
                    let _ = cr.stroke();
                }

                // 3. INTERACTIVE VULKAN SPLIT-SCREEN DIVIDER
                if s.shader_cfg.split_enabled {
                    draw_split_divider(
                        cr,
                        vx,
                        vy,
                        draw_w,
                        draw_h,
                        s.shader_cfg.split_ratio,
                        s.shader_cfg.mode.short_name(),
                        th,
                    );
                }

                // 4. VULKAN MAGNIFIER LOUPE & PIXEL INSPECTOR
                if let Some((px, py, rgb)) = loupe_sample {
                    draw_magnifier_loupe(
                        cr,
                        surf,
                        wf,
                        hf,
                        s.mouse_pos.0,
                        s.mouse_pos.1,
                        px,
                        py,
                        rgb,
                        scale_x,
                        scale_y,
                        th,
                    );
                }
            } else {
                // מסך פתיחה נקי ומודרני עם הילת רקע, כפתור Play מרכזי והסבר קיצורים
                let (tr, tg, tb) = th.accent_rgb;
                let cx = wf * 0.5;
                let cy = hf * 0.46;

                let glow = RadialGradient::new(cx, cy, 24.0, cx, cy, 220.0);
                glow.add_color_stop_rgba(0.0, tr, tg, tb, 0.22);
                glow.add_color_stop_rgba(0.6, tr, tg, tb, 0.06);
                glow.add_color_stop_rgba(1.0, tr, tg, tb, 0.0);
                let _ = cr.set_source(&glow);
                cr.arc(cx, cy, 220.0, 0.0, 2.0 * PI);
                let _ = cr.fill();

                cr.set_source_rgba(tr, tg, tb, 0.16);
                cr.arc(cx, cy, 48.0, 0.0, 2.0 * PI);
                let _ = cr.fill();
                cr.set_source_rgba(tr, tg, tb, 0.86);
                cr.set_line_width(2.2);
                cr.arc(cx, cy, 48.0, 0.0, 2.0 * PI);
                let _ = cr.stroke();

                cr.set_source_rgba(tr, tg, tb, 0.96);
                cr.move_to(cx - 12.0, cy - 18.0);
                cr.line_to(cx + 21.0, cy);
                cr.line_to(cx - 12.0, cy + 18.0);
                cr.close_path();
                let _ = cr.fill();

                cr.select_font_face("Heebo", FontSlant::Normal, FontWeight::Bold);
                cr.set_font_size(22.0);
                let heading = "Studio Vulkan Cinema V3";
                if let Ok(ext) = cr.text_extents(heading) {
                    cr.set_source_rgba(0.95, 0.97, 1.0, 0.95);
                    cr.move_to(cx - ext.width() * 0.5, cy + 82.0);
                    let _ = cr.show_text(heading);
                }

                cr.select_font_face("Heebo", FontSlant::Normal, FontWeight::Normal);
                cr.set_font_size(14.0);
                let sub = "Click anywhere or drop a Video / .SRT file to begin";
                if let Ok(ext) = cr.text_extents(sub) {
                    cr.set_source_rgba(0.62, 0.69, 0.80, 0.88);
                    cr.move_to(cx - ext.width() * 0.5, cy + 108.0);
                    let _ = cr.show_text(sub);
                }

                cr.set_font_size(12.0);
                let hints = "S Shaders  •  X Split  •  G Loupe  •  D Deck  •  Ctrl+B Playlist  •  F Fullscreen";
                if let Ok(ext) = cr.text_extents(hints) {
                    cr.set_source_rgba(0.50, 0.57, 0.68, 0.72);
                    cr.move_to(cx - ext.width() * 0.5, cy + 138.0);
                    let _ = cr.show_text(hints);
                }
            }

            // 5. LIVE GLASSMORPHIC VULKAN HUD (מוצג רק כשסרטון פתוח כדי שמסך הפתיחה יישאר נקי)
            if s.hud_mode != HudMode::Off && s.current_surface.is_some() {
                draw_studio_hud(cr, wf, &s, th);
            }
        });
    }

    // ── Drag Split-Screen Divider Smoothly with Mouse ────────────────────────
    {
        let st = Rc::clone(&state);
        let drag = GestureDrag::new();
        drag.connect_drag_begin(move |_, x, _y| {
            let mut s = st.borrow_mut();
            if !s.shader_cfg.split_enabled {
                return;
            }
            let (vx, _, dw, _) = s.video_rect;
            let div_x = vx + dw * (s.shader_cfg.split_ratio as f64);
            if (x - div_x).abs() <= 28.0 {
                s.dragging_split = true;
                s.drag_start_x = x;
            }
        });
        let st2 = Rc::clone(&state);
        drag.connect_drag_update(move |_, ox, _oy| {
            let mut s = st2.borrow_mut();
            if !s.dragging_split {
                return;
            }
            s.last_mouse_move = Instant::now();
            let (vx, _, dw, _) = s.video_rect;
            if dw > 10.0 {
                let ratio = ((s.drag_start_x + ox - vx) / dw).clamp(0.05, 0.95) as f32;
                s.shader_cfg.split_ratio = ratio;
                show_osd(
                    &mut s,
                    format!("🌓 Split: {}%", (ratio * 100.0).round() as i32),
                );
                sync_shader_cfg(&mut s);
            }
        });
        let st3 = Rc::clone(&state);
        drag.connect_drag_end(move |_, _, _| {
            st3.borrow_mut().dragging_split = false;
        });
        video_canvas.add_controller(drag);
    }

    // ── Click Video Canvas -> Open if Idle, Double-Click Split Reset / Fullscreen ──
    {
        let st = Rc::clone(&state);
        let win = window.clone();
        let click = GestureClick::new();
        click.connect_released(move |_, n_press, x, _| {
            if n_press == 2 {
                let reset_split = {
                    let mut s = st.borrow_mut();
                    if s.shader_cfg.split_enabled {
                        let (vx, _, dw, _) = s.video_rect;
                        let div_x = vx + dw * (s.shader_cfg.split_ratio as f64);
                        if (x - div_x).abs() <= 24.0 {
                            s.shader_cfg.split_ratio = 0.5;
                            show_osd(&mut s, "🌓 Split-Screen: 50% (Reset)");
                            sync_shader_cfg(&mut s);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if reset_split {
                    return;
                }
                if win.is_fullscreen() {
                    win.unfullscreen();
                } else {
                    win.fullscreen();
                }
            } else if n_press == 1 {
                let is_idle = st.borrow().current_idx.is_none();
                if is_idle {
                    prompt_open_videos(&st);
                }
            }
        });
        video_canvas.add_controller(click);
    }

    // ── Track Mouse Over Canvas for Loupe Pixel Inspector ────────────────────
    {
        let st = Rc::clone(&state);
        let canvas_motion = EventControllerMotion::new();
        canvas_motion.connect_enter(move |_, x, y| {
            let mut s = st.borrow_mut();
            s.mouse_inside = true;
            s.mouse_pos = (x, y);
            if s.loupe_pinned || s.shift_held {
                s.video_canvas.queue_draw();
            }
        });
        let st2 = Rc::clone(&state);
        canvas_motion.connect_motion(move |_, x, y| {
            let mut s = st2.borrow_mut();
            s.mouse_inside = true;
            s.mouse_pos = (x, y);
            if s.loupe_pinned || s.shift_held {
                s.video_canvas.queue_draw();
            }
        });
        let st3 = Rc::clone(&state);
        canvas_motion.connect_leave(move |_| {
            let mut s = st3.borrow_mut();
            s.mouse_inside = false;
            if s.loupe_pinned || s.shift_held {
                s.video_canvas.queue_draw();
            }
        });
        video_canvas.add_controller(canvas_motion);
    }

    // ── Auto-Show / Protect UI Chrome on Mouse Move & Hover in Fullscreen ───
    {
        let st = Rc::clone(&state);
        let motion = EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        motion.connect_motion(move |_, x, y| {
            let mut s = st.borrow_mut();
            let (px, py) = s.last_global_mouse_pos;
            if (x - px).abs() <= 1.0 && (y - py).abs() <= 1.0 {
                return;
            }
            s.last_global_mouse_pos = (x, y);
            s.last_mouse_move = Instant::now();
            if !s.chrome_visible {
                reveal_fullscreen_chrome(&mut s);
            }
        });
        window.add_controller(motion);
    }
    for bar_widget in [
        header_bar.upcast_ref::<gtk::Widget>(),
        menubar_revealer.upcast_ref(),
        bottom_stack.upcast_ref(),
    ] {
        let hover_ctrl = EventControllerMotion::new();
        let st_in = Rc::clone(&state);
        hover_ctrl.connect_enter(move |_, _, _| {
            let mut s = st_in.borrow_mut();
            s.chrome_hover_count = s.chrome_hover_count.saturating_add(1);
            s.last_mouse_move = Instant::now();
        });
        let st_out = Rc::clone(&state);
        hover_ctrl.connect_leave(move |_| {
            let mut s = st_out.borrow_mut();
            s.chrome_hover_count = s.chrome_hover_count.saturating_sub(1);
            s.last_mouse_move = Instant::now();
        });
        bar_widget.add_controller(hover_ctrl);
    }
    {
        let st_top = Rc::clone(&state);
        toolbar_view.connect_top_bar_height_notify(move |_| {
            if let Ok(s) = st_top.try_borrow() {
                update_overlay_margins(&s);
                if s.window.is_fullscreen() {
                    s.video_canvas.queue_draw();
                }
            }
        });
        let st_bot = Rc::clone(&state);
        toolbar_view.connect_bottom_bar_height_notify(move |_| {
            if let Ok(s) = st_bot.try_borrow() {
                update_overlay_margins(&s);
            }
        });
    }

    // ── Mouse Wheel Over Video Canvas -> Volume ±5% with OSD ─────────────────
    {
        let st = Rc::clone(&state);
        let scroll_ctrl = EventControllerScroll::new(EventControllerScrollFlags::VERTICAL);
        scroll_ctrl.connect_scroll(move |_, _, dy| {
            apply_volume_delta(&st, if dy < 0.0 { 5.0 } else { -5.0 });
            glib::Propagation::Stop
        });
        video_canvas.add_controller(scroll_ctrl);
    }

    // ── 60 FPS Frame Delivery + RTA + Subtitles + A–B Loop + Telemetry ───────
    {
        let st = Rc::clone(&state);
        let mut tick_counter: u32 = 0;
        glib::timeout_add_local(Duration::from_millis(16), move || {
            tick_counter = tick_counter.wrapping_add(1);
            let mut next_on_eos: Option<usize> = None;
            let mut loop_restart = false;
            let mut ab_loop_target: Option<(u64, f64)> = None;
            let mut need_draw = false;

            {
                let mut s = st.borrow_mut();

                if s.osd_lbl.is_visible() && Instant::now() >= s.osd_until {
                    s.osd_lbl.set_visible(false);
                }

                // Auto-hide top & bottom panels (and mouse cursor) smoothly after 2.2s idle in Fullscreen
                let menu_open = s.main_menu_btn.is_active() || s.btn_theme_menu.is_active();
                let busy_with_chrome = s.chrome_hover_count > 0
                    || s.dragging_seek
                    || s.dragging_split
                    || menu_open;
                if s.window.is_fullscreen() {
                    if !busy_with_chrome
                        && s.last_mouse_move.elapsed() > Duration::from_millis(2200)
                        && s.chrome_visible
                    {
                        s.chrome_visible = false;
                        s.toolbar_view.set_reveal_top_bars(false);
                        s.toolbar_view.set_reveal_bottom_bars(false);
                        set_chrome_cursor_hidden(&s, true);
                        update_overlay_margins(&s);
                        need_draw = true;
                    }
                } else if !s.chrome_visible {
                    reveal_fullscreen_chrome(&mut s);
                }

                // Every ~48ms: sync SRT subtitles + check A–B Repeat Loop
                if tick_counter % 3 == 0 {
                    if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                        let pos_ms = pos.mseconds();

                        // A–B Repeat check with seek cooldown to avoid stutter on async seeks
                        if s.is_playing {
                            if let (Some(a), Some(b)) = (s.ab_start_ms, s.ab_end_ms) {
                                let cooldown_ok = s
                                    .last_ab_seek
                                    .map_or(true, |t| t.elapsed() > Duration::from_millis(280));
                                if pos_ms >= b && cooldown_ok {
                                    s.last_ab_seek = Some(Instant::now());
                                    ab_loop_target = Some((a, s.playback_rate));
                                }
                            }
                        }

                        // SRT Subtitle lookup
                        if s.subtitles_on && !s.subtitles.is_empty() {
                            let cue_owned = find_cue_at(&s.subtitles, pos_ms);
                            match cue_owned {
                                Some(txt) => {
                                    if s.last_sub_text != txt || !s.sub_lbl.is_visible() {
                                        s.sub_lbl.set_text(&txt);
                                        s.last_sub_text = txt;
                                        s.sub_lbl.set_visible(true);
                                    }
                                }
                                None => {
                                    if s.sub_lbl.is_visible() {
                                        s.last_sub_text.clear();
                                        s.sub_lbl.set_visible(false);
                                    }
                                }
                            }
                        } else if s.sub_lbl.is_visible() {
                            s.sub_lbl.set_visible(false);
                        }
                    }
                }

                let mut spectrum_updated = false;
                if let Some(bus) = s.pipeline.bus() {
                    while let Some(msg) = bus.pop() {
                        match msg.view() {
                            gst::MessageView::Element(el) => {
                                if let Some(st_msg) = el.structure() {
                                    if st_msg.name() == "spectrum" {
                                        if let Ok(mags) = st_msg.get::<gst::List>("magnitude") {
                                            spectrum_updated = true;
                                            for (i, v) in mags.iter().take(32).enumerate() {
                                                if let Ok(db) = v.get::<f32>() {
                                                    let norm = if s.muted || !s.is_playing {
                                                        0.0
                                                    } else {
                                                        ((db + 72.0) / 72.0).clamp(0.02, 1.0)
                                                    };
                                                    s.audio_spectrum[i] =
                                                        s.audio_spectrum[i] * 0.55 + norm * 0.45;
                                                    if s.audio_spectrum[i] >= s.audio_peaks[i] {
                                                        s.audio_peaks[i] = s.audio_spectrum[i];
                                                        s.audio_hold[i] = 16;
                                                    } else if s.audio_hold[i] > 0 {
                                                        s.audio_hold[i] -= 1;
                                                    } else {
                                                        s.audio_peaks[i] =
                                                            (s.audio_peaks[i] - 0.015).max(0.0);
                                                    }
                                                }
                                            }
                                            need_draw = true;
                                        }
                                    }
                                }
                            }
                            gst::MessageView::Eos(_) => {
                                if s.loop_single {
                                    s.at_eos = false;
                                    loop_restart = true;
                                } else if let Some(cur) = s.current_idx {
                                    if cur + 1 < s.playlist.len() {
                                        next_on_eos = Some(cur + 1);
                                    } else {
                                        s.is_playing = false;
                                        s.at_eos = true;
                                        s.btn_play.set_icon_name("media-playback-start-symbolic");
                                    }
                                }
                            }
                            gst::MessageView::Error(err) => {
                                s.status_left
                                    .set_text(&format!("GStreamer Error: {}", err.error()));
                            }
                            _ => {}
                        }
                    }
                }

                // Smoothly decay RTA bars & peak markers to zero when paused or muted
                if !spectrum_updated && (!s.is_playing || s.muted) {
                    let mut still_moving = false;
                    for i in 0..32 {
                        if s.audio_spectrum[i] > 0.004 {
                            s.audio_spectrum[i] *= 0.86;
                            if s.audio_spectrum[i] <= 0.004 {
                                s.audio_spectrum[i] = 0.0;
                            } else {
                                still_moving = true;
                            }
                        }
                        if s.audio_peaks[i] > 0.004 {
                            if s.audio_hold[i] > 0 {
                                s.audio_hold[i] -= 1;
                            } else {
                                s.audio_peaks[i] = (s.audio_peaks[i] - 0.018).max(0.0);
                            }
                            still_moving = true;
                        }
                    }
                    if still_moving {
                        need_draw = true;
                    }
                }

                let ready = s.latest_processed.lock().ok().and_then(|mut g| g.take());
                if let Some(pf) = ready {
                    let now = Instant::now();
                    if let Some(prev) = s.last_frame_instant {
                        let dt = now.duration_since(prev).as_secs_f64();
                        if dt > 0.002 && dt < 0.5 {
                            let inst_fps = 1.0 / dt;
                            s.measured_fps = if s.measured_fps < 1.0 {
                                inst_fps
                            } else {
                                s.measured_fps * 0.85 + inst_fps * 0.15
                            };
                        }
                    }
                    s.last_frame_instant = Some(now);
                    s.shader_ms_smooth = if s.shader_ms_smooth <= 0.01 {
                        pf.shader_ms
                    } else {
                        s.shader_ms_smooth * 0.80 + pf.shader_ms * 0.20
                    };

                    let res_txt = format!("{}×{}", pf.width, pf.height);
                    if s.video_res != res_txt {
                        s.video_res = res_txt.clone();
                        s.status_res_pill.set_text(&res_txt);
                    }

                    s.ambilight_smooth.lerp_toward(pf.ambilight, 0.14);
                    s.r_bins = pf.r_bins;
                    s.g_bins = pf.g_bins;
                    s.b_bins = pf.b_bins;
                    s.luma_bins = pf.luma_bins;
                    s.vector_bins = pf.vector_bins;

                    if let Ok(surf) = ImageSurface::create_for_data(
                        pf.bgra,
                        Format::Rgb24,
                        pf.width,
                        pf.height,
                        pf.stride,
                    ) {
                        s.current_surface = Some(surf);
                        need_draw = true;
                    }
                }

                if need_draw {
                    s.video_canvas.queue_draw();
                }
            }

            if let Some((a_ms, rate)) = ab_loop_target {
                let s = st.borrow();
                seek_with_rate_mode(
                    &s.pipeline,
                    gst::ClockTime::from_mseconds(a_ms),
                    rate,
                    true,
                );
            } else if loop_restart {
                let s = st.borrow();
                seek_with_rate_mode(&s.pipeline, gst::ClockTime::ZERO, s.playback_rate, true);
            } else if let Some(idx) = next_on_eos {
                load_and_play_video(&st, idx);
            }
            glib::ControlFlow::Continue
        });
    }

    // ── Timeline Position Polling (every 200ms) ──────────────────────────────
    {
        let st = Rc::clone(&state);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let update = {
                let mut s = st.borrow_mut();
                if s.current_idx.is_some() {
                    if let (Some(pos), Some(dur)) = (
                        s.pipeline.query_position::<gst::ClockTime>(),
                        s.pipeline.query_duration::<gst::ClockTime>(),
                    ) {
                        let pos_s = pos.seconds();
                        let dur_s = dur.seconds().max(1);
                        s.dur_lbl.set_text(&format_time(dur_s));
                        if s.dragging_seek {
                            None
                        } else {
                            s.time_lbl.set_text(&format_time(pos_s));
                            let pct =
                                (pos.mseconds() as f64 / dur.mseconds().max(1) as f64) * 100.0;
                            s.seeking_lock = true;
                            Some((s.seek_scale.clone(), pct))
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((scale, pct)) = update {
                scale.set_value(pct);
                st.borrow_mut().seeking_lock = false;
            }
            glib::ControlFlow::Continue
        });
    }

    // ── Shared Action Closures ───────────────────────────────────────────────
    let set_shader_fn: Rc<dyn Fn(VulkanShaderMode)> = {
        let st = Rc::clone(&state);
        Rc::new(move |mode| {
            let mut s = st.borrow_mut();
            s.shader_cfg.mode = mode;
            s.btn_shader.set_label(mode.label());
            s.deck_shader_pill.set_text(mode.label());
            set_pill_active(&s.btn_shader, mode != VulkanShaderMode::PureBypass);
            if s.current_idx.is_some() {
                s.hdr_title.set_subtitle(mode.label());
            }
            show_osd(&mut s, format!("🌋 Shader: {}", mode.label()));
            sync_shader_cfg(&mut s);
        })
    };

    let toggle_split_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.shader_cfg.split_enabled = !s.shader_cfg.split_enabled;
            let on = s.shader_cfg.split_enabled;
            let pct = (s.shader_cfg.split_ratio * 100.0).round() as i32;
            set_header_icon_active(&s.btn_split, on);
            show_osd(
                &mut s,
                if on {
                    format!("🌓 Split-Screen Compare: {pct}% (Drag Divider!)")
                } else {
                    "Split-Screen Compare: OFF".to_string()
                },
            );
            sync_shader_cfg(&mut s);
        })
    };

    let toggle_loupe_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.loupe_pinned = !s.loupe_pinned;
            let on = s.loupe_pinned;
            set_header_icon_active(&s.btn_loupe, on);
            show_osd(
                &mut s,
                if on {
                    "🔍 Magnifier Loupe 3.5×: ON (Hover Video)"
                } else {
                    "Magnifier Loupe: OFF (Hold Shift Anytime)"
                },
            );
            s.video_canvas.queue_draw();
        })
    };

    let toggle_deck_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.deck_open = !s.deck_open;
            let on = s.deck_open;
            if on {
                s.deck_revealer.set_visible(true);
            }
            s.deck_revealer.set_reveal_child(on);
            set_pill_active(&s.btn_deck, on);
            show_osd(
                &mut s,
                if on {
                    "Live Studio Deck: ON"
                } else {
                    "Studio Deck: Hidden"
                },
            );
        })
    };

    let toggle_menubar_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.show_menubar = !s.show_menubar;
            let on = s.show_menubar;
            s.menubar_revealer.set_reveal_child(on);
            show_osd(
                &mut s,
                if on {
                    "Classic Menu Bar: Shown (Alt+M)"
                } else {
                    "Classic Menu Bar: Hidden"
                },
            );
        })
    };

    let set_speed_fn: Rc<dyn Fn(f64)> = {
        let st = Rc::clone(&state);
        Rc::new(move |rate| {
            let mut s = st.borrow_mut();
            s.playback_rate = rate;
            s.btn_speed.set_label(&format!("{rate:.2}x"));
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                seek_with_rate_mode(&s.pipeline, pos, rate, true);
            }
            s.last_mouse_move = Instant::now();
            show_osd(&mut s, format!("⚡ Speed: {rate:.2}x (Pitch-Preserved)"));
        })
    };

    let toggle_play_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            if s.is_playing {
                let _ = s.pipeline.set_state(gst::State::Paused);
                s.is_playing = false;
                s.btn_play.set_icon_name("media-playback-start-symbolic");
                show_osd(&mut s, "⏸ Paused");
            } else if s.current_idx.is_some() {
                if s.at_eos {
                    seek_with_rate_mode(&s.pipeline, gst::ClockTime::ZERO, s.playback_rate, true);
                    s.at_eos = false;
                }
                let _ = s.pipeline.set_state(gst::State::Playing);
                s.is_playing = true;
                s.btn_play.set_icon_name("media-playback-pause-symbolic");
                show_osd(&mut s, "▶ Playing");
            }
        })
    };

    let step_frame_fwd_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            if s.current_idx.is_none() {
                return;
            }
            if s.is_playing {
                let _ = s.pipeline.set_state(gst::State::Paused);
                s.is_playing = false;
                s.btn_play.set_icon_name("media-playback-start-symbolic");
            }
            let ev = gst::event::Step::new(gst::format::Buffers::from_u64(1), 1.0, true, false);
            let _ = s.pipeline.send_event(ev);
            show_osd(&mut s, "🎞️ Frame +1");
        })
    };

    let step_frame_back_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            if s.current_idx.is_none() {
                return;
            }
            if s.is_playing {
                let _ = s.pipeline.set_state(gst::State::Paused);
                s.is_playing = false;
                s.btn_play.set_icon_name("media-playback-start-symbolic");
            }
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let step_ns = s.frame_duration_ns.load(Ordering::Relaxed);
                let target_ns = pos.nseconds().saturating_sub(step_ns);
                s.at_eos = false;
                seek_with_rate_mode(
                    &s.pipeline,
                    gst::ClockTime::from_nseconds(target_ns),
                    s.playback_rate,
                    true,
                );
                show_osd(&mut s, "🎞️ Frame -1");
            }
        })
    };

    let cycle_ab_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() else {
                return;
            };
            let pos_ms = pos.mseconds();
            match (s.ab_start_ms, s.ab_end_ms) {
                (None, _) => {
                    s.ab_start_ms = Some(pos_ms);
                    s.ab_end_ms = None;
                    s.last_ab_seek = None;
                    s.btn_ab.set_label("A–…");
                    set_btn_active(&s.btn_ab, true);
                    show_osd(&mut s, format!("🔁 Point A set ({})", format_time(pos_ms / 1000)));
                }
                (Some(a), None) => {
                    let (lo, hi) = if pos_ms >= a { (a, pos_ms) } else { (pos_ms, a) };
                    if hi - lo < 250 {
                        show_osd(&mut s, "Point B must be >0.25s from A");
                        return;
                    }
                    s.ab_start_ms = Some(lo);
                    s.ab_end_ms = Some(hi);
                    s.last_ab_seek = None;
                    s.btn_ab.set_label("A–B: ON");
                    set_btn_active(&s.btn_ab, true);
                    show_osd(
                        &mut s,
                        format!(
                            "🔁 A–B Loop: {} → {}",
                            format_time(lo / 1000),
                            format_time(hi / 1000)
                        ),
                    );
                }
                (Some(_), Some(_)) => {
                    s.ab_start_ms = None;
                    s.ab_end_ms = None;
                    s.last_ab_seek = None;
                    s.btn_ab.set_label("A–B");
                    set_btn_active(&s.btn_ab, false);
                    show_osd(&mut s, "A–B Loop: OFF");
                }
            }
        })
    };

    let toggle_ambilight_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.ambilight_on = !s.ambilight_on;
            let on = s.ambilight_on;
            set_pill_active(&s.btn_ambilight, on);
            show_osd(
                &mut s,
                if on {
                    "✨ 4-Edge Ambilight: ON"
                } else {
                    "Ambilight: OFF"
                },
            );
            s.video_canvas.queue_draw();
        })
    };

    let cycle_hud_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.hud_mode = s.hud_mode.next();
            let mode = s.hud_mode;
            s.btn_hud.set_label(mode.label());
            set_btn_active(&s.btn_hud, mode != HudMode::Off);
            show_osd(&mut s, format!("📊 {}", mode.label()));
            s.video_canvas.queue_draw();
        })
    };

    let toggle_punch_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.cinema_punch = !s.cinema_punch;
            let on = s.cinema_punch;
            if let Some(ref dyn_el) = s.audiodynamic {
                dyn_el.set_property("ratio", if on { 0.50f32 } else { 1.0f32 });
            }
            s.punch_boost
                .set_property("volume", if on { 1.55f64 } else { 1.0f64 });
            set_btn_active(&s.btn_punch, on);
            s.status_vk_pill.set_text(if on {
                "Vulkan GSK • 32-Bit Punch ON"
            } else {
                "Vulkan GSK • 32-Bit Audio"
            });
            show_osd(
                &mut s,
                if on {
                    "🔊 32-Bit Cinema Punch: ON (+3.8dB)"
                } else {
                    "Cinema Punch: OFF"
                },
            );
        })
    };

    let toggle_loop_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.loop_single = !s.loop_single;
            let on = s.loop_single;
            set_btn_active(&s.btn_loop, on);
            show_osd(&mut s, if on { "🔁 Loop Video: ON" } else { "Loop Video: OFF" });
        })
    };

    let toggle_subtitles_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let has_subs = !st.borrow().subtitles.is_empty();
            if !has_subs {
                prompt_open_subtitles(&st);
                return;
            }
            let mut s = st.borrow_mut();
            s.subtitles_on = !s.subtitles_on;
            let on = s.subtitles_on;
            if !on {
                s.sub_lbl.set_visible(false);
            }
            set_btn_active(&s.btn_cc, on);
            let count = s.subtitles.len();
            show_osd(
                &mut s,
                if on {
                    format!("💬 Subtitles: ON ({count} cues)")
                } else {
                    "💬 Subtitles: OFF".to_string()
                },
            );
        })
    };

    let cycle_aspect_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.aspect_mode = s.aspect_mode.next();
            let lbl = s.aspect_mode.label();
            s.btn_aspect.set_label(lbl);
            show_osd(&mut s, format!("📐 Aspect: {lbl}"));
            s.video_canvas.queue_draw();
        })
    };

    let toggle_playlist_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.show_playlist = !s.show_playlist;
            if s.show_playlist {
                s.playlist_revealer.set_visible(true);
            }
            s.playlist_revealer.set_reveal_child(s.show_playlist);
            set_pill_active(&s.btn_playlist, s.show_playlist);
        })
    };

    let toggle_mute_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let restore_scale: Option<(Scale, f64)> = {
                let mut s = st.borrow_mut();
                s.last_mouse_move = Instant::now();
                let new_muted = !s.muted;
                if new_muted {
                    s.muted = true;
                    s.volume_elem.set_property("mute", true);
                    s.btn_mute.set_icon_name("audio-volume-muted-symbolic");
                    s.vol_lbl.set_text("MUTE");
                    show_osd(&mut s, "🔇 Muted");
                    None
                } else {
                    s.muted = false;
                    if s.volume_pct <= 0.5 {
                        let restored = s.prev_volume_pct.clamp(1.0, 150.0);
                        s.volume_pct = restored;
                        s.volume_elem.set_property("mute", false);
                        s.volume_elem
                            .set_property("volume", (restored / 100.0).clamp(0.0, 1.5));
                        s.btn_mute.set_icon_name("audio-volume-high-symbolic");
                        let pct = restored.round() as i32;
                        s.vol_lbl.set_text(&format!("{pct}%"));
                        show_osd(&mut s, format!("🔊 Volume: {pct}%"));
                        Some((s.vol_scale.clone(), restored))
                    } else {
                        let vol = s.volume_pct.clamp(0.0, 150.0);
                        s.volume_elem.set_property("mute", false);
                        s.volume_elem
                            .set_property("volume", (vol / 100.0).clamp(0.0, 1.5));
                        s.btn_mute.set_icon_name("audio-volume-high-symbolic");
                        let pct = vol.round() as i32;
                        s.vol_lbl.set_text(&format!("{pct}%"));
                        show_osd(&mut s, format!("🔊 Volume: {pct}%"));
                        None
                    }
                }
            };
            if let Some((scale, restored)) = restore_scale {
                scale.set_value(restored);
            }
        })
    };

    // ── Wire Studio Deck Sliders (4 Vulkan Grading + 3 Audio EQ + Reset) ─────
    {
        let st = Rc::clone(&state);
        sl_bright.connect_value_changed(move |sc| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            s.shader_cfg.brightness = (v / 100.0) as f32;
            s.lbl_bright.set_text(&format!("{:+.0}%", v));
            sync_shader_cfg(&mut s);
        });
    }
    {
        let st = Rc::clone(&state);
        sl_contrast.connect_value_changed(move |sc| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            s.shader_cfg.contrast = (v / 100.0) as f32;
            s.lbl_contrast.set_text(&format!("{:.0}%", v));
            sync_shader_cfg(&mut s);
        });
    }
    {
        let st = Rc::clone(&state);
        sl_sat.connect_value_changed(move |sc| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            s.shader_cfg.saturation = (v / 100.0) as f32;
            s.lbl_sat.set_text(&format!("{:.0}%", v));
            sync_shader_cfg(&mut s);
        });
    }
    {
        let st = Rc::clone(&state);
        sl_sharp.connect_value_changed(move |sc| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            s.shader_cfg.sharpen = (v / 100.0) as f32;
            s.lbl_sharp.set_text(&format!("{:.0}%", v));
            sync_shader_cfg(&mut s);
        });
    }
    {
        let st = Rc::clone(&state);
        sl_bass.connect_value_changed(move |sc| {
            let Ok(s) = st.try_borrow() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            if let Some(ref eq) = s.equalizer {
                eq.set_property("band0", v);
            }
            s.lbl_bass.set_text(&format!("{:+.1}", v));
        });
    }
    {
        let st = Rc::clone(&state);
        sl_vocal.connect_value_changed(move |sc| {
            let Ok(s) = st.try_borrow() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            if let Some(ref eq) = s.equalizer {
                eq.set_property("band1", v);
            }
            s.lbl_vocal.set_text(&format!("{:+.1}", v));
        });
    }
    {
        let st = Rc::clone(&state);
        sl_treble.connect_value_changed(move |sc| {
            let Ok(s) = st.try_borrow() else {
                return;
            };
            if s.deck_lock {
                return;
            }
            let v = sc.value();
            if let Some(ref eq) = s.equalizer {
                eq.set_property("band2", v);
            }
            s.lbl_treble.set_text(&format!("{:+.1}", v));
        });
    }
    {
        let st = Rc::clone(&state);
        btn_deck_reset.connect_clicked(move |_| {
            let sliders = {
                let mut s = st.borrow_mut();
                s.deck_lock = true;
                s.shader_cfg.brightness = 0.0;
                s.shader_cfg.contrast = 1.0;
                s.shader_cfg.saturation = 1.0;
                s.shader_cfg.sharpen = 0.0;
                if let Some(ref eq) = s.equalizer {
                    eq.set_property("band0", 0.0f64);
                    eq.set_property("band1", 0.0f64);
                    eq.set_property("band2", 0.0f64);
                }
                s.lbl_bright.set_text("0%");
                s.lbl_contrast.set_text("100%");
                s.lbl_sat.set_text("100%");
                s.lbl_sharp.set_text("0%");
                s.lbl_bass.set_text("0dB");
                s.lbl_vocal.set_text("0dB");
                s.lbl_treble.set_text("0dB");
                sync_shader_cfg(&mut s);
                show_osd(&mut s, "🎛️ Studio Deck Reset");
                (
                    s.sl_bright.clone(),
                    s.sl_contrast.clone(),
                    s.sl_sat.clone(),
                    s.sl_sharp.clone(),
                    s.sl_bass.clone(),
                    s.sl_vocal.clone(),
                    s.sl_treble.clone(),
                )
            };
            sliders.0.set_value(0.0);
            sliders.1.set_value(100.0);
            sliders.2.set_value(100.0);
            sliders.3.set_value(0.0);
            sliders.4.set_value(0.0);
            sliders.5.set_value(0.0);
            sliders.6.set_value(0.0);
            st.borrow_mut().deck_lock = false;
        });
    }

    // ── Wire Toolbar & Transport Controls ────────────────────────────────────
    {
        let st = Rc::clone(&state);
        btn_open.connect_clicked(move |_| prompt_open_videos(&st));
    }
    {
        let f = Rc::clone(&toggle_play_fn);
        btn_play.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&step_frame_back_fn);
        btn_step_back.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&step_frame_fwd_fn);
        btn_step_fwd.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&cycle_ab_fn);
        btn_ab.connect_clicked(move |_| f());
    }
    {
        let seek_drag = GestureDrag::new();
        seek_drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let st_b = Rc::clone(&state);
        seek_drag.connect_drag_begin(move |_, _, _| {
            let mut s = st_b.borrow_mut();
            s.dragging_seek = true;
            s.last_mouse_move = Instant::now();
        });
        let st_e = Rc::clone(&state);
        seek_drag.connect_drag_end(move |_, _, _| {
            let mut s = st_e.borrow_mut();
            s.dragging_seek = false;
            s.last_mouse_move = Instant::now();
        });
        let st_c = Rc::clone(&state);
        seek_drag.connect_cancel(move |_, _| {
            st_c.borrow_mut().dragging_seek = false;
        });
        seek_scale.add_controller(seek_drag);

        let st = Rc::clone(&state);
        seek_scale.connect_value_changed(move |scale| {
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.seeking_lock {
                return;
            }
            s.last_mouse_move = Instant::now();
            if let Some(dur) = s.pipeline.query_duration::<gst::ClockTime>() {
                let target_ms = (dur.mseconds() as f64 * (scale.value() / 100.0)) as u64;
                s.at_eos = false;
                s.time_lbl.set_text(&format_time(target_ms / 1000));
                seek_with_rate(
                    &s.pipeline,
                    gst::ClockTime::from_mseconds(target_ms),
                    s.playback_rate,
                );
            }
        });
    }
    {
        let st = Rc::clone(&state);
        vol_scale.connect_value_changed(move |scale| {
            let v = scale.value().clamp(0.0, 150.0);
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            s.last_mouse_move = Instant::now();
            s.volume_pct = v;
            if v > 0.5 {
                s.prev_volume_pct = v;
            }
            s.muted = v <= 0.1;
            s.volume_elem.set_property("mute", s.muted);
            s.volume_elem.set_property("volume", v / 100.0);
            s.btn_mute.set_icon_name(if s.muted {
                "audio-volume-muted-symbolic"
            } else {
                "audio-volume-high-symbolic"
            });
            s.vol_lbl.set_text(&format!("{}%", v.round() as i32));
        });
    }
    {
        let f = Rc::clone(&toggle_mute_fn);
        btn_mute.connect_clicked(move |_| f());
    }
    {
        let st = Rc::clone(&state);
        btn_back5.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let target_ms = pos.mseconds().saturating_sub(5000);
                s.at_eos = false;
                s.last_mouse_move = Instant::now();
                seek_with_rate(
                    &s.pipeline,
                    gst::ClockTime::from_mseconds(target_ms),
                    s.playback_rate,
                );
                show_osd(&mut s, format!("⏪ -5s  •  {}", format_time(target_ms / 1000)));
            }
        });
    }
    {
        let st = Rc::clone(&state);
        btn_fwd5.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let raw_target_ms = pos.mseconds().saturating_add(5000);
                let target_ms = if let Some(dur) = s.pipeline.query_duration::<gst::ClockTime>() {
                    raw_target_ms.min(dur.mseconds())
                } else {
                    raw_target_ms
                };
                s.at_eos = false;
                s.last_mouse_move = Instant::now();
                seek_with_rate(
                    &s.pipeline,
                    gst::ClockTime::from_mseconds(target_ms),
                    s.playback_rate,
                );
                show_osd(&mut s, format!("⏩ +5s  •  {}", format_time(target_ms / 1000)));
            }
        });
    }
    {
        let st = Rc::clone(&state);
        btn_prev.connect_clicked(move |_| {
            let prev = {
                let s = st.borrow();
                s.current_idx.and_then(|i| (i > 0).then_some(i - 1))
            };
            if let Some(idx) = prev {
                load_and_play_video(&st, idx);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        btn_next.connect_clicked(move |_| {
            let next = {
                let s = st.borrow();
                s.current_idx
                    .and_then(|i| (i + 1 < s.playlist.len()).then_some(i + 1))
            };
            if let Some(idx) = next {
                load_and_play_video(&st, idx);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let f = Rc::clone(&set_shader_fn);
        btn_shader.connect_clicked(move |_| {
            let next = st.borrow().shader_cfg.mode.next();
            f(next);
        });
    }
    {
        let f = Rc::clone(&toggle_split_fn);
        btn_split.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_loupe_fn);
        btn_loupe.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_deck_fn);
        btn_deck.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_ambilight_fn);
        btn_ambilight.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&cycle_hud_fn);
        btn_hud.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_punch_fn);
        btn_punch.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_loop_fn);
        btn_loop.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&cycle_aspect_fn);
        btn_aspect.connect_clicked(move |_| f());
    }
    {
        let st = Rc::clone(&state);
        btn_snap.connect_clicked(move |_| save_frame_snapshot(&st));
    }
    {
        let st = Rc::clone(&state);
        let f = Rc::clone(&set_speed_fn);
        btn_speed.connect_clicked(move |_| {
            let cur = st.borrow().playback_rate;
            let next = match cur {
                r if (r - 1.0).abs() < 0.05 => 1.25,
                r if (r - 1.25).abs() < 0.05 => 1.5,
                r if (r - 1.5).abs() < 0.05 => 2.0,
                r if (r - 2.0).abs() < 0.05 => 0.5,
                r if (r - 0.5).abs() < 0.05 => 0.75,
                _ => 1.0,
            };
            f(next);
        });
    }
    {
        let f = Rc::clone(&toggle_subtitles_fn);
        btn_cc.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_playlist_fn);
        btn_playlist.connect_clicked(move |_| f());
    }
    {
        let st = Rc::clone(&state);
        btn_pl_add.connect_clicked(move |_| prompt_open_videos(&st));
    }
    {
        let st = Rc::clone(&state);
        btn_pl_clear.connect_clicked(move |_| clear_playlist(&st));
    }
    {
        let st = Rc::clone(&state);
        playlist_search.connect_search_changed(move |entry| {
            st.borrow_mut().playlist_query = entry.text().to_string();
            rebuild_playlist_ui(&st);
        });
    }
    {
        let win = window.clone();
        btn_fullscreen.connect_clicked(move |_| {
            if win.is_fullscreen() {
                win.unfullscreen();
            } else {
                win.fullscreen();
            }
        });
    }
    {
        let bf = btn_fullscreen.clone();
        let st = Rc::clone(&state);
        window.connect_fullscreened_notify(move |win| {
            let is_fs = win.is_fullscreen();
            bf.set_icon_name(if is_fs {
                "view-restore-symbolic"
            } else {
                "view-fullscreen-symbolic"
            });
            let mut s = st.borrow_mut();
            s.toolbar_view.set_extend_content_to_top_edge(is_fs);
            s.toolbar_view.set_extend_content_to_bottom_edge(is_fs);
            s.last_mouse_move = Instant::now();
            s.last_global_mouse_pos = (-1.0, -1.0);
            reveal_fullscreen_chrome(&mut s);
            if is_fs {
                show_osd(
                    &mut s,
                    "⛶ Fullscreen • Move mouse for controls (F / Esc to exit)",
                );
            }
        });
    }
    {
        let st = Rc::clone(&state);
        playlist_box.connect_row_activated(move |_, row| {
            if let Ok(idx) = row.widget_name().as_str().parse::<usize>() {
                load_and_play_video(&st, idx);
            }
        });
    }

    // ── רישום פעולות האפליקציה (משותף ל-HeaderBar, תפריט ≡, ותפריט קלאסי) ───
    let reg = |name: &str, accel: Option<&str>, cb: Box<dyn Fn() + 'static>| {
        let act = gio::SimpleAction::new(name, None);
        act.connect_activate(move |_, _| cb());
        app.add_action(&act);
        if let Some(a) = accel {
            app.set_accels_for_action(&format!("app.{name}"), &[a]);
        }
    };

    {
        let st = Rc::clone(&state);
        reg("open_files", Some("<Primary>o"), Box::new(move || prompt_open_videos(&st)));
    }
    {
        let st = Rc::clone(&state);
        reg("open_subs", None, Box::new(move || prompt_open_subtitles(&st)));
    }
    {
        let st = Rc::clone(&state);
        reg("snapshot", None, Box::new(move || save_frame_snapshot(&st)));
    }
    {
        let f = Rc::clone(&toggle_playlist_fn);
        reg("toggle_playlist", Some("<Primary>b"), Box::new(move || f()));
    }
    {
        let st = Rc::clone(&state);
        reg("clear_playlist", None, Box::new(move || clear_playlist(&st)));
    }
    {
        let f = Rc::clone(&toggle_menubar_fn);
        reg("toggle_menubar", Some("<Alt>m"), Box::new(move || f()));
    }
    {
        let win = window.clone();
        reg("quit", Some("<Primary>q"), Box::new(move || win.close()));
    }
    {
        let f = Rc::clone(&toggle_play_fn);
        reg("play_toggle", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&step_frame_fwd_fn);
        reg("step_fwd", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&step_frame_back_fn);
        reg("step_back", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&cycle_ab_fn);
        reg("ab_cycle", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_loop_fn);
        reg("loop_toggle", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_subtitles_fn);
        reg("subs_toggle", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&cycle_aspect_fn);
        reg("aspect_cycle", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_mute_fn);
        reg("mute_toggle", None, Box::new(move || f()));
    }
    for (act, rate) in [
        ("speed_050", 0.5),
        ("speed_075", 0.75),
        ("speed_100", 1.0),
        ("speed_125", 1.25),
        ("speed_150", 1.5),
        ("speed_200", 2.0),
    ] {
        let f = Rc::clone(&set_speed_fn);
        reg(act, None, Box::new(move || f(rate)));
    }
    {
        let win = window.clone();
        reg(
            "fullscreen",
            Some("F11"),
            Box::new(move || {
                if win.is_fullscreen() {
                    win.unfullscreen();
                } else {
                    win.fullscreen();
                }
            }),
        );
    }
    for (act, mode) in [
        ("shader_hdr", VulkanShaderMode::HdrCinema),
        ("shader_crt", VulkanShaderMode::CyberCrt),
        ("shader_thermal", VulkanShaderMode::ThermalVision),
        ("shader_edge", VulkanShaderMode::NeonEdge),
        ("shader_raw", VulkanShaderMode::PureBypass),
    ] {
        let f = Rc::clone(&set_shader_fn);
        reg(act, None, Box::new(move || f(mode)));
    }
    {
        let f = Rc::clone(&toggle_split_fn);
        reg("toggle_split", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_loupe_fn);
        reg("toggle_loupe", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_deck_fn);
        reg("toggle_deck", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_ambilight_fn);
        reg("toggle_ambilight", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&cycle_hud_fn);
        reg("cycle_hud", None, Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_punch_fn);
        reg("toggle_punch", None, Box::new(move || f()));
    }
    for i in 0..THEMES.len() {
        let st = Rc::clone(&state);
        reg(
            &format!("theme_{i}"),
            None,
            Box::new(move || {
                let mut s = st.borrow_mut();
                s.theme_idx = i;
                apply_theme(&mut s);
            }),
        );
    }
    {
        let win = window.clone();
        reg("about", Some("F1"), Box::new(move || show_about_dialog(&win)));
    }

    // ── Drag & Drop Multiple Video Files AND .SRT Subtitles (Wayland/GTK4) ──
    let drop = DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
    drop.set_types(&[gdk::FileList::static_type(), gio::File::static_type()]);
    {
        let st = Rc::clone(&state);
        drop.connect_drop(move |_, val, _, _| {
            let mut paths = Vec::new();
            if let Ok(file_list) = val.get::<gdk::FileList>() {
                for gfile in file_list.files() {
                    if let Some(p) = gfile.path() {
                        paths.push(p);
                    }
                }
            } else if let Ok(gfile) = val.get::<gio::File>() {
                if let Some(p) = gfile.path() {
                    paths.push(p);
                }
            }
            if !paths.is_empty() {
                add_files_to_playlist(&st, paths);
                return true;
            }
            false
        });
    }
    window.add_controller(drop);

    // ── Keyboard Shortcuts (Space, F, S, X, G/Shift, D, A, H, L, B, V, Z, C, . / ,) ──
    let key_ctrl = EventControllerKey::new();
    {
        let st = Rc::clone(&state);
        let f_play = Rc::clone(&toggle_play_fn);
        let f_split = Rc::clone(&toggle_split_fn);
        let f_loupe = Rc::clone(&toggle_loupe_fn);
        let f_deck = Rc::clone(&toggle_deck_fn);
        let f_amb = Rc::clone(&toggle_ambilight_fn);
        let f_hud = Rc::clone(&cycle_hud_fn);
        let f_loop = Rc::clone(&toggle_loop_fn);
        let f_ab = Rc::clone(&cycle_ab_fn);
        let f_subs = Rc::clone(&toggle_subtitles_fn);
        let f_aspect = Rc::clone(&cycle_aspect_fn);
        let f_shader = Rc::clone(&set_shader_fn);
        let f_step_fwd = Rc::clone(&step_frame_fwd_fn);
        let f_step_back = Rc::clone(&step_frame_back_fn);
        let f_mute = Rc::clone(&toggle_mute_fn);
        let btn_b5 = btn_back5.clone();
        let btn_f5 = btn_fwd5.clone();
        let win = window.clone();
        let search_guard = playlist_search.clone();
        let canvas_focus = video_canvas.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            // בזמן חיפוש בפלייליסט (כולל GtkText הפנימי של SearchEntry) מאפשרים הקלדה חופשית
            if is_widget_or_descendant_focused(&win, &search_guard) {
                if key == gdk::Key::Escape {
                    search_guard.set_text("");
                    let _ = canvas_focus.grab_focus();
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            if mods.intersects(
                gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SUPER_MASK
                    | gdk::ModifierType::META_MASK,
            ) {
                return glib::Propagation::Proceed;
            }
            match normalize_key(key) {
                gdk::Key::Shift_L | gdk::Key::Shift_R => {
                    let mut s = st.borrow_mut();
                    if !s.shift_held {
                        s.shift_held = true;
                        s.video_canvas.queue_draw();
                    }
                    glib::Propagation::Proceed
                }
                gdk::Key::space => {
                    f_play();
                    glib::Propagation::Stop
                }
                gdk::Key::f | gdk::Key::F => {
                    if win.is_fullscreen() {
                        win.unfullscreen();
                    } else {
                        win.fullscreen();
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::s | gdk::Key::S => {
                    let next = st.borrow().shader_cfg.mode.next();
                    f_shader(next);
                    glib::Propagation::Stop
                }
                gdk::Key::x | gdk::Key::X => {
                    f_split();
                    glib::Propagation::Stop
                }
                gdk::Key::g | gdk::Key::G => {
                    f_loupe();
                    glib::Propagation::Stop
                }
                gdk::Key::d | gdk::Key::D => {
                    f_deck();
                    glib::Propagation::Stop
                }
                gdk::Key::a | gdk::Key::A => {
                    f_amb();
                    glib::Propagation::Stop
                }
                gdk::Key::h | gdk::Key::H => {
                    f_hud();
                    glib::Propagation::Stop
                }
                gdk::Key::l | gdk::Key::L => {
                    f_loop();
                    glib::Propagation::Stop
                }
                gdk::Key::b | gdk::Key::B => {
                    f_ab();
                    glib::Propagation::Stop
                }
                gdk::Key::v | gdk::Key::V => {
                    f_subs();
                    glib::Propagation::Stop
                }
                gdk::Key::z | gdk::Key::Z => {
                    f_aspect();
                    glib::Propagation::Stop
                }
                gdk::Key::c | gdk::Key::C => {
                    save_frame_snapshot(&st);
                    glib::Propagation::Stop
                }
                gdk::Key::m | gdk::Key::M => {
                    f_mute();
                    glib::Propagation::Stop
                }
                gdk::Key::period => {
                    f_step_fwd();
                    glib::Propagation::Stop
                }
                gdk::Key::comma => {
                    f_step_back();
                    glib::Propagation::Stop
                }
                gdk::Key::Left => {
                    btn_b5.emit_clicked();
                    glib::Propagation::Stop
                }
                gdk::Key::Right => {
                    btn_f5.emit_clicked();
                    glib::Propagation::Stop
                }
                gdk::Key::Up => {
                    apply_volume_delta(&st, 5.0);
                    glib::Propagation::Stop
                }
                gdk::Key::Down => {
                    apply_volume_delta(&st, -5.0);
                    glib::Propagation::Stop
                }
                gdk::Key::Escape => {
                    if win.is_fullscreen() {
                        win.unfullscreen();
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                _ => glib::Propagation::Proceed,
            }
        });

        let st_rel = Rc::clone(&state);
        key_ctrl.connect_key_released(move |_, key, _, _| {
            if matches!(key, gdk::Key::Shift_L | gdk::Key::Shift_R) {
                let mut s = st_rel.borrow_mut();
                if s.shift_held {
                    s.shift_held = false;
                    s.video_canvas.queue_draw();
                }
            }
        });
    }
    window.add_controller(key_ctrl);

    {
        let st_active = Rc::clone(&state);
        window.connect_is_active_notify(move |win| {
            if !win.is_active() {
                let mut s = st_active.borrow_mut();
                s.dragging_seek = false;
                s.dragging_split = false;
                s.chrome_hover_count = 0;
                if s.shift_held {
                    s.shift_held = false;
                    s.video_canvas.queue_draw();
                }
            }
        });
    }

    {
        let st = Rc::clone(&state);
        window.connect_close_request(move |_| {
            let _ = st.borrow().pipeline.set_state(gst::State::Null);
            glib::Propagation::Proceed
        });
    }

    let cli_files: Vec<PathBuf> = std::env::args()
        .skip(1)
        .filter_map(|arg| {
            let gfile = gio::File::for_commandline_arg(&arg);
            let p = gfile.path()?;
            let norm = std::fs::canonicalize(&p).unwrap_or(p);
            (norm.is_file() && (is_video_file(&norm) || is_srt_file(&norm))).then_some(norm)
        })
        .collect();
    if !cli_files.is_empty() {
        add_files_to_playlist(&state, cli_files);
    }

    window.present();
}

fn main() -> glib::ExitCode {
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "vulkan");
    }

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(build_ui);
    let empty: [&str; 0] = [];
    app.run_with_args(&empty)
}
