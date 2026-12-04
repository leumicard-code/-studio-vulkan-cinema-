// ============================================================================
// main.rs — Studio Vulkan Cinema V2.0 (Ultimate Edition)
//   Pure Rust • GTK 4.11 Vulkan (`GSK_RENDERER=vulkan`) • GStreamer 32-Bit DSP
//   • Compact Matched Top/Bottom Studio Bars
//   • 4-Sided Directional Ambilight Cinema Glow + 5 Real-Time Video Shaders
//   • Vulkan Split-Screen Compare (Interactive Draggable Divider: Raw vs Shader)
//   • Vulkan Magnifier Loupe (3.5× Zoom + Crosshair + Live RGB/Hex/XY Inspector)
//   • Live Video & Audio Studio Deck (4 Color Grading Sliders + 3-Band 32-Bit EQ)
//   • Vulkan SRT Subtitle Engine (UTF-8 & Hebrew CP1255 Auto + Glass Pango Overlay)
//   • Frame-by-Frame Step (. / ,) + A–B Repeat Loop (B)
//   • Upgraded HUD: RGB/Luma Scope + Broadcast Chroma Vectorscope + FPS/ms Meter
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

use gtk::cairo::{
    Context, FontSlant, FontWeight, Format, ImageSurface, LineCap, LineJoin, LinearGradient,
};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    DropTarget, EventControllerKey, EventControllerMotion, EventControllerScroll,
    EventControllerScrollFlags, FileDialog, FileFilter, GestureClick, GestureDrag, Justification,
    Label, ListBox, Orientation, Overlay, PolicyType, Revealer, RevealerTransitionType, Scale,
    ScrolledWindow, SelectionMode, Separator,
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

const THEMES: &[VideoTheme] = &[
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
    subtitles_on: bool,
    muted: bool,
    volume_pct: f64,
    playback_rate: f64,
    is_playing: bool,
    seeking_lock: bool,
    deck_lock: bool,
    show_playlist: bool,
    playlist: Vec<PathBuf>,
    current_idx: Option<usize>,
    video_res: String,
    last_mouse_move: Instant,
    osd_until: Instant,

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

    // GTK4 UI Widgets
    css_provider: CssProvider,
    window: ApplicationWindow,
    top_bar: GtkBox,
    deck_revealer: Revealer,
    bottom_bar: GtkBox,
    status_strip: GtkBox,
    video_canvas: DrawingArea,
    osd_lbl: Label,
    sub_lbl: Label,
    playlist_scroll: ScrolledWindow,
    playlist_box: ListBox,
    title_lbl: Label,
    time_lbl: Label,
    seek_scale: Scale,
    vol_scale: Scale,
    vol_lbl: Label,
    btn_play: Button,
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

fn seek_with_rate(pipeline: &gst::Element, target: gst::ClockTime, rate: f64) {
    if (rate - 1.0).abs() < 0.02 {
        let _ = pipeline.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, target);
    } else {
        let _ = pipeline.seek(
            rate,
            gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
            gst::SeekType::Set,
            target,
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }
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
            g.as_ref().map(|rf| {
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
            ImageSurface::create_for_data(pf.bgra, Format::ARgb32, pf.width, pf.height, pf.stride)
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

    // ── Custom Video Bin: videoconvert -> BGRA AppSink (off-thread Shader Engine)
    let video_bin = gst::Bin::with_name("vulkan_video_bin");
    let v_convert = gst::ElementFactory::make("videoconvert")
        .build()
        .expect("videoconvert");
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

        let processed = process_video_frame(w, h, stride, map.as_slice(), cfg);
        if let Ok(mut guard) = latest_processed.lock() {
            *guard = Some(processed);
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
        .expect("spectrum");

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
    for el in [&punch_boost, &spectrum, &volume_elem] {
        audio_bin.add(el).unwrap();
        chain.push(el.clone());
    }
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

    let accent_fg = if t.is_dark { "#090a0f" } else { "#ffffff" };
    let scroll_thumb = if t.is_dark {
        "rgba(255, 255, 255, 0.22)"
    } else {
        "rgba(15, 23, 42, 0.24)"
    };

    let css = format!(
        r#"
        window {{
            background-color: {bg};
            color: {text};
            font-family: "Inter", "Figtree", "Noto Sans", sans-serif;
            font-size: 13px;
        }}
        menubar {{
            background-color: {gutter};
            background-image: none;
            color: {text};
            border-bottom: 1px solid {border};
            padding: 2px 6px;
            font-weight: 600;
        }}
        menubar > item {{
            background-color: transparent;
            padding: 3px 9px;
            border-radius: 6px;
            color: {text};
        }}
        menubar > item > label {{
            color: {text};
        }}
        menubar > item:hover, menubar > item:selected {{
            background-color: {accent};
            color: {accent_fg};
        }}
        menubar > item:hover > label, menubar > item:selected > label {{
            color: {accent_fg};
        }}
        popover.menu contents {{
            background-color: {card};
            color: {text};
            border: 1px solid {border};
            border-radius: 10px;
            padding: 4px;
        }}
        popover.menu modelbutton {{
            padding: 6px 12px;
            border-radius: 6px;
            color: {text};
        }}
        popover.menu modelbutton:hover {{
            background-color: {accent};
            color: {accent_fg};
        }}
        .top-bar, .bottom-bar, .playlist-sidebar, .studio-deck {{
            background-color: {gutter};
            color: {text};
        }}
        .top-bar {{
            border-bottom: 1px solid {border};
            padding: 5px 10px;
        }}
        .studio-deck {{
            border-top: 1px solid {border};
            padding: 5px 12px;
        }}
        .bottom-bar {{
            border-top: 1px solid {border};
            padding: 4px 10px;
        }}
        .playlist-sidebar {{
            border-left: 1px solid {border};
        }}
        .video-title {{
            font-size: 13.5px;
            font-weight: 800;
            color: {text};
        }}
        .deck-heading {{
            font-size: 10.5px;
            font-weight: 800;
            letter-spacing: 0.05em;
            color: {accent};
        }}
        .deck-lbl {{
            font-size: 11px;
            font-weight: 700;
            color: {muted};
        }}
        .deck-val {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 11px;
            font-weight: 700;
            color: {accent};
        }}
        .time-lbl {{
            font-family: "JetBrains Mono", "Fira Code", monospace;
            font-size: 11.5px;
            font-weight: 700;
            color: {accent};
        }}
        .studio-btn {{
            background-color: {card};
            background-image: none;
            border: 1px solid {border};
            border-radius: 7px;
            min-height: 24px;
            padding: 3px 8px;
            color: {text};
            font-weight: 700;
            font-size: 11.5px;
        }}
        .studio-btn:hover {{
            border-color: {accent};
            color: {accent};
        }}
        .studio-btn-active {{
            background-color: {pill};
            background-image: none;
            border: 1px solid {accent};
            border-radius: 7px;
            min-height: 24px;
            padding: 3px 8px;
            color: {accent};
            font-weight: 800;
            font-size: 11.5px;
        }}
        .play-btn {{
            background-color: {accent};
            background-image: none;
            color: {accent_fg};
            border-radius: 7px;
            min-width: 34px;
            min-height: 24px;
            padding: 3px 10px;
            font-size: 13px;
            font-weight: 900;
            border: none;
        }}
        .osd-pill {{
            background-color: rgba(10, 12, 23, 0.86);
            border: 1.2px solid {accent};
            border-radius: 9px;
            padding: 5px 13px;
            color: #ffffff;
            font-weight: 800;
            font-size: 13px;
        }}
        .subtitle-pill {{
            background-color: rgba(8, 10, 18, 0.80);
            border: 1px solid rgba(255, 255, 255, 0.16);
            border-radius: 10px;
            padding: 7px 18px;
            color: #f8fafc;
            font-size: 19px;
            font-weight: 700;
            text-shadow: 0 2px 6px rgba(0, 0, 0, 0.92);
        }}
        .status-strip {{
            background-color: {bg};
            border-top: 1px solid {border};
            padding: 3px 10px;
            font-size: 11px;
            color: {muted};
        }}
        .status-pill {{
            background-color: {pill};
            border: 1px solid {accent};
            border-radius: 99px;
            padding: 1px 8px;
            font-size: 10.5px;
            font-weight: 700;
            color: {accent};
        }}
        scale {{
            padding: 2px 0;
        }}
        scale trough {{
            min-height: 5px;
            min-width: 60px;
            border-radius: 99px;
            background-color: {card};
            border: 1px solid {border};
        }}
        scale highlight {{
            border-radius: 99px;
            background-color: {accent};
        }}
        scale slider {{
            min-width: 12px;
            min-height: 12px;
            border-radius: 99px;
            background-color: {text};
            border: 2px solid {accent};
            margin: -4px;
        }}
        scrollbar slider {{
            min-width: 6px;
            min-height: 24px;
            border: none;
            margin: 2px;
            border-radius: 99px;
            background-color: {scroll_thumb};
        }}
        listbox.playlist-list, list.playlist-list {{
            background-color: transparent;
            padding: 6px;
        }}
        listbox.playlist-list > row, list.playlist-list > row {{
            border-radius: 8px;
            padding: 6px 10px;
            margin: 2px 0;
            color: {text};
            border: 1px solid transparent;
        }}
        listbox.playlist-list > row:selected, list.playlist-list > row:selected {{
            background-color: {pill};
            border-color: {accent};
            color: {accent};
            font-weight: 700;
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

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file_path = out_dir.join(format!("StudioVulkanCinema_Snap_{ts}.png"));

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
        let Some(p) = s.playlist.get(idx).cloned() else {
            return;
        };
        p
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
        s.current_idx = Some(idx);
        s.playback_rate = 1.0;
        s.seeking_lock = true;
        s.ab_start_ms = None;
        s.ab_end_ms = None;
        s.btn_ab.set_label("A–B");
        set_btn_active(&s.btn_ab, false);
        s.subtitles.clear();
        s.last_sub_text.clear();
        s.sub_lbl.set_visible(false);
        s.last_frame_instant = None;
        s.btn_speed.set_label("1.0x");
        s.btn_play.set_label("⏸");
        s.title_lbl.set_text(&stem);
        s.window
            .set_title(Some(&format!("{stem} — Studio Vulkan Cinema V2.0")));
        s.status_left.set_text(&path.display().to_string());

        if let Some(ref srt) = companion_srt {
            load_srt_into_state(&mut s, srt, false);
            let n = s.subtitles.len();
            show_osd(&mut s, format!("▶  {stem}  •  💬 {n} Subtitles"));
        } else {
            show_osd(&mut s, format!("▶  {stem}"));
        }

        let row = s.playlist_box.row_at_index(idx as i32);
        (s.playlist_box.clone(), row, s.seek_scale.clone())
    };
    if let Some(row) = row {
        playlist_box.select_row(Some(&row));
    }
    seek_scale.set_value(0.0);
    state.borrow_mut().seeking_lock = false;
}

fn rebuild_playlist_ui(state: &Rc<RefCell<AppState>>) {
    let s = state.borrow();
    while let Some(child) = s.playlist_box.first_child() {
        s.playlist_box.remove(&child);
    }
    for (i, p) in s.playlist.iter().enumerate() {
        let stem = p.file_stem().and_then(|n| n.to_str()).unwrap_or("Video");
        let lbl = Label::new(Some(&format!("{:02}  {}", i + 1, stem)));
        lbl.set_xalign(0.0);
        lbl.set_max_width_chars(24);
        lbl.set_ellipsize(pango::EllipsizeMode::End);
        s.playlist_box.append(&lbl);
    }
    if let Some(cur) = s.current_idx {
        if let Some(row) = s.playlist_box.row_at_index(cur as i32) {
            s.playlist_box.select_row(Some(&row));
        }
    }
}

fn add_files_to_playlist(state: &Rc<RefCell<AppState>>, paths: Vec<PathBuf>) {
    let mut first_new: Option<usize> = None;
    let mut srt_dropped: Option<PathBuf> = None;
    {
        let mut s = state.borrow_mut();
        for p in paths {
            if is_srt_file(&p) {
                srt_dropped = Some(p);
            } else if is_video_file(&p) && !s.playlist.contains(&p) {
                if first_new.is_none() {
                    first_new = Some(s.playlist.len());
                }
                s.playlist.push(p);
            }
        }
        if let Some(srt) = srt_dropped {
            load_srt_into_state(&mut s, &srt, true);
        }
    }
    rebuild_playlist_ui(state);
    if let Some(idx) = first_new {
        load_and_play_video(state, idx);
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
    let _ = cr.set_source_surface(surf, 0.0, 0.0);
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
    let hy = 16.0;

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
                    let u = (cb_i as f64 - 15.5) / 15.5;
                    let v = (cr_i as f64 - 15.5) / 15.5;
                    if u * u + v * v > 1.05 {
                        continue;
                    }
                    let px = vcx + u * vr;
                    let py = vcy - v * vr;
                    // Approximate YCbCr -> RGB with mid-luma for glowing chroma dot
                    let rf = (0.65 + 1.15 * v).clamp(0.12, 1.0);
                    let gf = (0.65 - 0.30 * u - 0.60 * v).clamp(0.12, 1.0);
                    let bf = (0.65 + 1.40 * u).clamp(0.12, 1.0);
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

fn show_about_dialog(win: &ApplicationWindow) {
    let dlg = gtk::AboutDialog::builder()
        .transient_for(win)
        .modal(true)
        .program_name("Studio Vulkan Cinema V2.0 (Ultimate Edition)")
        .version("2.0.0 (Pure Rust • GTK 4.11 Vulkan • 32-Bit Audio DSP)")
        .authors(vec!["Shay Kadosh (System Architect & Lead Developer)"])
        .copyright("© 2000–2026 Shay Kadosh. All Rights Reserved.")
        .comments(
            "• Hardware-Accelerated GTK 4.11 Vulkan Pipeline (GSK_RENDERER=vulkan)\n\
             • Vulkan Split-Screen Compare (Interactive Draggable Raw vs Shader Divider)\n\
             • Vulkan Magnifier Loupe (3.5× Zoom + Live RGB / Hex / XY Pixel Inspector)\n\
             • Live Studio Deck (Vulkan Color Grading + 32-Bit Float 3-Band Audio EQ)\n\
             • Vulkan SRT Subtitle Engine (UTF-8 & Hebrew Windows-1255 Auto-Detect)\n\
             • Frame-by-Frame Step (. / ,), A–B Repeat Loop, PNG Snapshots & Vectorscope HUD",
        )
        .build();
    dlg.present();
}

fn make_deck_slider(
    name: &str,
    min: f64,
    max: f64,
    step: f64,
    init: f64,
    init_txt: &str,
) -> (GtkBox, Scale, Label) {
    let cell = GtkBox::new(Orientation::Horizontal, 4);
    let name_lbl = Label::new(Some(name));
    name_lbl.add_css_class("deck-lbl");
    let scale = Scale::with_range(Orientation::Horizontal, min, max, step);
    scale.set_draw_value(false);
    scale.set_value(init);
    scale.set_width_request(76);
    scale.set_hexpand(true);
    let val_lbl = Label::new(Some(init_txt));
    val_lbl.add_css_class("deck-val");
    val_lbl.set_width_request(38);
    val_lbl.set_xalign(1.0);
    cell.append(&name_lbl);
    cell.append(&scale);
    cell.append(&val_lbl);
    (cell, scale, val_lbl)
}

fn build_ui(app: &Application) {
    let _ = gst::init();

    let css_provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 100,
        );
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Studio Vulkan Cinema V2.0 — Ultimate Edition")
        .default_width(1260)
        .default_height(790)
        .icon_name(APP_ID)
        .show_menubar(true)
        .build();

    let root = GtkBox::new(Orientation::Vertical, 0);

    // ── 1. Compact Top Studio Vulkan Toolbar ─────────────────────────────────
    let top_bar = GtkBox::new(Orientation::Horizontal, 5);
    top_bar.add_css_class("top-bar");

    let btn_open = Button::with_label("Open");
    btn_open.add_css_class("studio-btn");

    let title_lbl = Label::new(Some("Studio Vulkan Cinema V2.0 — Open or Drag Video / SRT"));
    title_lbl.add_css_class("video-title");
    title_lbl.set_xalign(0.0);
    title_lbl.set_hexpand(true);
    title_lbl.set_ellipsize(pango::EllipsizeMode::End);

    let btn_shader = Button::with_label(VulkanShaderMode::HdrCinema.label());
    btn_shader.add_css_class("studio-btn-active");
    btn_shader.set_tooltip_text(Some("Cycle Real-Time Vulkan Shader (Key: S)"));

    let btn_split = Button::with_label("Split");
    btn_split.add_css_class("studio-btn");
    btn_split.set_tooltip_text(Some("Split-Screen Compare Raw vs Shader — Drag Line! (Key: X)"));

    let btn_loupe = Button::with_label("Loupe");
    btn_loupe.add_css_class("studio-btn");
    btn_loupe.set_tooltip_text(Some("3.5× Magnifier Loupe & Pixel Inspector (Hold Shift or Key: G)"));

    let btn_deck = Button::with_label("Deck");
    btn_deck.add_css_class("studio-btn");
    btn_deck.set_tooltip_text(Some("Live Video Color Grading & 32-Bit Audio EQ Deck (Key: D)"));

    let btn_ambilight = Button::with_label("Ambilight");
    btn_ambilight.add_css_class("studio-btn-active");
    btn_ambilight.set_tooltip_text(Some("Toggle 4-Edge Ambilight Cinema Glow (Key: A)"));

    let btn_hud = Button::with_label(HudMode::Scope.label());
    btn_hud.add_css_class("studio-btn-active");
    btn_hud.set_tooltip_text(Some("Cycle HUD: RGB Scope / Vectorscope / OFF (Key: H)"));

    let btn_punch = Button::with_label("Punch");
    btn_punch.add_css_class("studio-btn");
    btn_punch.set_tooltip_text(Some("Toggle 32-Bit Cinema Punch (+3.8dB Soft-Knee Compressor)"));

    let btn_aspect = Button::with_label(AspectMode::Fit.label());
    btn_aspect.add_css_class("studio-btn");
    btn_aspect.set_tooltip_text(Some("Cycle Aspect Ratio: Fit / Fill / 16:9 (Key: Z)"));

    let btn_snap = Button::with_label("📸 Snap");
    btn_snap.add_css_class("studio-btn");
    btn_snap.set_tooltip_text(Some("Save Current Shader Frame as PNG in ~/Pictures (Key: C)"));

    let btn_speed = Button::with_label("1.0x");
    btn_speed.add_css_class("studio-btn");
    btn_speed.set_tooltip_text(Some("Pitch-Preserving Playback Speed (scaletempo)"));

    let btn_playlist = Button::with_label("List");
    btn_playlist.add_css_class("studio-btn");
    btn_playlist.set_tooltip_text(Some("Toggle Playlist Sidebar (Ctrl+B)"));

    let btn_theme = Button::with_label("Theme");
    btn_theme.add_css_class("studio-btn");

    for w in [
        btn_open.upcast_ref::<gtk::Widget>(),
        title_lbl.upcast_ref(),
        btn_shader.upcast_ref(),
        btn_split.upcast_ref(),
        btn_loupe.upcast_ref(),
        btn_deck.upcast_ref(),
        btn_ambilight.upcast_ref(),
        btn_hud.upcast_ref(),
        btn_punch.upcast_ref(),
        btn_aspect.upcast_ref(),
        btn_snap.upcast_ref(),
        btn_speed.upcast_ref(),
        btn_playlist.upcast_ref(),
        btn_theme.upcast_ref(),
    ] {
        top_bar.append(w);
    }

    // ── 2. Center Stage: Vulkan DrawingArea + OSD & Subtitle Overlay ─────────
    let stage_row = GtkBox::new(Orientation::Horizontal, 0);
    stage_row.set_vexpand(true);

    let video_canvas = DrawingArea::new();
    video_canvas.set_hexpand(true);
    video_canvas.set_vexpand(true);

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
    sub_lbl.set_margin_bottom(22);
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

    let playlist_box = ListBox::new();
    playlist_box.add_css_class("playlist-list");
    playlist_box.set_selection_mode(SelectionMode::Single);

    let playlist_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .propagate_natural_width(false)
        .vexpand(true)
        .width_request(236)
        .child(&playlist_box)
        .build();
    playlist_scroll.add_css_class("playlist-sidebar");
    playlist_scroll.set_visible(false);

    stage_row.append(&video_overlay);
    stage_row.append(&playlist_scroll);

    // ── 3. Slide-Out Live Video & Audio Studio Deck (Revealer) ───────────────
    let deck_box = GtkBox::new(Orientation::Horizontal, 10);
    deck_box.add_css_class("studio-deck");

    let lbl_grade_hdr = Label::new(Some("GRADE"));
    lbl_grade_hdr.add_css_class("deck-heading");
    let (b_bright, sl_bright, lbl_bright) =
        make_deck_slider("Bright", -50.0, 50.0, 1.0, 0.0, "0%");
    let (b_contrast, sl_contrast, lbl_contrast) =
        make_deck_slider("Contr", 50.0, 200.0, 1.0, 100.0, "100%");
    let (b_sat, sl_sat, lbl_sat) = make_deck_slider("Sat", 0.0, 250.0, 1.0, 100.0, "100%");
    let (b_sharp, sl_sharp, lbl_sharp) =
        make_deck_slider("Sharp", 0.0, 200.0, 2.0, 0.0, "0%");

    let lbl_eq_hdr = Label::new(Some("32-BIT EQ"));
    lbl_eq_hdr.add_css_class("deck-heading");
    let (b_bass, sl_bass, lbl_bass) =
        make_deck_slider("Bass", -12.0, 12.0, 0.5, 0.0, "0dB");
    let (b_vocal, sl_vocal, lbl_vocal) =
        make_deck_slider("Vocal", -12.0, 12.0, 0.5, 0.0, "0dB");
    let (b_treble, sl_treble, lbl_treble) =
        make_deck_slider("Air", -12.0, 12.0, 0.5, 0.0, "0dB");

    let btn_deck_reset = Button::with_label("Reset");
    btn_deck_reset.add_css_class("studio-btn");
    btn_deck_reset.set_tooltip_text(Some("Reset all Color Grading & Audio EQ sliders to neutral"));

    deck_box.append(&lbl_grade_hdr);
    deck_box.append(&b_bright);
    deck_box.append(&b_contrast);
    deck_box.append(&b_sat);
    deck_box.append(&b_sharp);
    deck_box.append(&Separator::new(Orientation::Vertical));
    deck_box.append(&lbl_eq_hdr);
    deck_box.append(&b_bass);
    deck_box.append(&b_vocal);
    deck_box.append(&b_treble);
    deck_box.append(&btn_deck_reset);

    let deck_revealer = Revealer::builder()
        .transition_type(RevealerTransitionType::SlideUp)
        .transition_duration(180)
        .reveal_child(false)
        .child(&deck_box)
        .build();

    // ── 4. Compact Bottom Transport & Seek Bar (Matched to Top Bar Height!) ──
    let bottom_bar = GtkBox::new(Orientation::Vertical, 3);
    bottom_bar.add_css_class("bottom-bar");

    let seek_row = GtkBox::new(Orientation::Horizontal, 8);
    let time_lbl = Label::new(Some("00:00 / 00:00"));
    time_lbl.add_css_class("time-lbl");

    let seek_scale = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 0.2);
    seek_scale.set_draw_value(false);
    seek_scale.set_hexpand(true);

    seek_row.append(&time_lbl);
    seek_row.append(&seek_scale);

    let transport_row = GtkBox::new(Orientation::Horizontal, 5);
    let btn_prev = Button::with_label("⏮");
    btn_prev.add_css_class("studio-btn");
    let btn_step_back = Button::with_label("◀|");
    btn_step_back.add_css_class("studio-btn");
    btn_step_back.set_tooltip_text(Some("Step Backward 1 Frame (Key: ,)"));
    let btn_back5 = Button::with_label("-5s");
    btn_back5.add_css_class("studio-btn");
    let btn_play = Button::with_label("▶");
    btn_play.add_css_class("play-btn");
    let btn_fwd5 = Button::with_label("+5s");
    btn_fwd5.add_css_class("studio-btn");
    let btn_step_fwd = Button::with_label("|▶");
    btn_step_fwd.add_css_class("studio-btn");
    btn_step_fwd.set_tooltip_text(Some("Step Forward 1 Frame (Key: .)"));
    let btn_next = Button::with_label("⏭");
    btn_next.add_css_class("studio-btn");
    let btn_loop = Button::with_label("Loop");
    btn_loop.add_css_class("studio-btn");
    let btn_ab = Button::with_label("A–B");
    btn_ab.add_css_class("studio-btn");
    btn_ab.set_tooltip_text(Some("Set Point A → Point B Repeat Loop (Key: B)"));

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let btn_mute = Button::with_label("Vol");
    btn_mute.add_css_class("studio-btn");
    let vol_lbl = Label::new(Some("100%"));
    vol_lbl.add_css_class("time-lbl");
    vol_lbl.set_width_request(38);
    let vol_scale = Scale::with_range(Orientation::Horizontal, 0.0, 150.0, 1.0);
    vol_scale.set_draw_value(false);
    vol_scale.set_value(100.0);
    vol_scale.set_width_request(115);

    let btn_fullscreen = Button::with_label("Fullscreen");
    btn_fullscreen.add_css_class("studio-btn");

    for w in [
        btn_prev.upcast_ref::<gtk::Widget>(),
        btn_step_back.upcast_ref(),
        btn_back5.upcast_ref(),
        btn_play.upcast_ref(),
        btn_fwd5.upcast_ref(),
        btn_step_fwd.upcast_ref(),
        btn_next.upcast_ref(),
        btn_loop.upcast_ref(),
        btn_ab.upcast_ref(),
        spacer.upcast_ref(),
        btn_mute.upcast_ref(),
        vol_lbl.upcast_ref(),
        vol_scale.upcast_ref(),
        btn_fullscreen.upcast_ref(),
    ] {
        transport_row.append(w);
    }

    bottom_bar.append(&seek_row);
    bottom_bar.append(&transport_row);

    // ── 5. Status Bar ────────────────────────────────────────────────────────
    let status_strip = GtkBox::new(Orientation::Horizontal, 8);
    status_strip.add_css_class("status-strip");
    let status_left =
        Label::new(Some("Ready — GSK Vulkan V2.0 • Drop Video or .SRT Subtitles"));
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

    root.append(&top_bar);
    root.append(&stage_row);
    root.append(&deck_revealer);
    root.append(&bottom_bar);
    root.append(&status_strip);
    window.set_child(Some(&root));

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
        subtitles_on: true,
        muted: false,
        volume_pct: 100.0,
        playback_rate: 1.0,
        is_playing: false,
        seeking_lock: false,
        deck_lock: false,
        show_playlist: false,
        playlist: Vec::new(),
        current_idx: None,
        video_res: String::new(),
        last_mouse_move: Instant::now(),
        osd_until: Instant::now(),
        video_rect: (0.0, 0.0, 1.0, 1.0),
        img_transform: (0.0, 0.0, 1.0, 1.0),
        dragging_split: false,
        drag_start_x: 0.0,
        mouse_pos: (0.0, 0.0),
        mouse_inside: false,
        ab_start_ms: None,
        ab_end_ms: None,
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
        top_bar: top_bar.clone(),
        deck_revealer: deck_revealer.clone(),
        bottom_bar: bottom_bar.clone(),
        status_strip: status_strip.clone(),
        video_canvas: video_canvas.clone(),
        osd_lbl,
        sub_lbl,
        playlist_scroll: playlist_scroll.clone(),
        playlist_box: playlist_box.clone(),
        title_lbl,
        time_lbl,
        seek_scale: seek_scale.clone(),
        vol_scale: vol_scale.clone(),
        vol_lbl,
        btn_play: btn_play.clone(),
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
        let (scale, new_vol) = {
            let s = st.borrow();
            (s.vol_scale.clone(), (s.volume_pct + delta).clamp(0.0, 150.0))
        };
        scale.set_value(new_vol);
        show_osd(
            &mut st.borrow_mut(),
            format!("🔊 Volume: {}%", new_vol.round() as i32),
        );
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
                // Idle Cinema Ring (Click to Open Video!)
                let (tr, tg, tb) = th.accent_rgb;
                let cx = wf * 0.5;
                let cy = hf * 0.5;
                cr.set_source_rgba(tr, tg, tb, 0.12);
                cr.arc(cx, cy, 62.0, 0.0, 2.0 * PI);
                let _ = cr.fill();
                cr.set_source_rgba(tr, tg, tb, 0.72);
                cr.set_line_width(2.0);
                cr.arc(cx, cy, 62.0, 0.0, 2.0 * PI);
                let _ = cr.stroke();

                cr.set_source_rgba(tr, tg, tb, 0.90);
                cr.move_to(cx - 14.0, cy - 22.0);
                cr.line_to(cx + 26.0, cy);
                cr.line_to(cx - 14.0, cy + 22.0);
                cr.close_path();
                let _ = cr.fill();
            }

            // 5. LIVE GLASSMORPHIC VULKAN HUD (RGB Scope or Vectorscope + FPS/ms)
            if s.hud_mode != HudMode::Off {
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
            let (vx, _, dw, _) = s.video_rect;
            if dw > 10.0 {
                let ratio = ((s.drag_start_x + ox - vx) / dw).clamp(0.05, 0.95) as f32;
                s.shader_cfg.split_ratio = ratio;
                s.btn_split
                    .set_label(&format!("Split: {}%", (ratio * 100.0).round() as i32));
                sync_shader_cfg(&mut s);
            }
        });
        let st3 = Rc::clone(&state);
        drag.connect_drag_end(move |_, _, _| {
            st3.borrow_mut().dragging_split = false;
        });
        video_canvas.add_controller(drag);
    }

    // ── Click Video Canvas -> Open if Idle, Double-Click -> Fullscreen ───────
    {
        let st = Rc::clone(&state);
        let win = window.clone();
        let click = GestureClick::new();
        click.connect_released(move |_, n_press, _, _| {
            if n_press == 2 {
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

    // ── Auto-Show UI Chrome on Mouse Move in Fullscreen ──────────────────────
    {
        let st = Rc::clone(&state);
        let motion = EventControllerMotion::new();
        motion.connect_motion(move |_, _, _| {
            let mut s = st.borrow_mut();
            s.last_mouse_move = Instant::now();
            if !s.top_bar.is_visible() {
                s.top_bar.set_visible(true);
                s.deck_revealer.set_visible(true);
                s.bottom_bar.set_visible(true);
                s.status_strip.set_visible(true);
                s.window.set_show_menubar(true);
            }
        });
        window.add_controller(motion);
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

                // Auto-hide toolbars after 2.6s of mouse inactivity in Fullscreen
                if s.window.is_fullscreen()
                    && s.is_playing
                    && s.last_mouse_move.elapsed() > Duration::from_millis(2600)
                    && s.top_bar.is_visible()
                {
                    s.top_bar.set_visible(false);
                    s.deck_revealer.set_visible(false);
                    s.bottom_bar.set_visible(false);
                    s.status_strip.set_visible(false);
                    s.window.set_show_menubar(false);
                } else if !s.window.is_fullscreen() && !s.top_bar.is_visible() {
                    s.top_bar.set_visible(true);
                    s.deck_revealer.set_visible(true);
                    s.bottom_bar.set_visible(true);
                    s.status_strip.set_visible(true);
                    s.window.set_show_menubar(true);
                }

                // Every ~48ms: sync SRT subtitles + check A–B Repeat Loop
                if tick_counter % 3 == 0 {
                    if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                        let pos_ms = pos.mseconds();

                        // A–B Repeat check
                        if s.is_playing {
                            if let (Some(a), Some(b)) = (s.ab_start_ms, s.ab_end_ms) {
                                if pos_ms >= b {
                                    ab_loop_target = Some((a, s.playback_rate));
                                }
                            }
                        }

                        // SRT Subtitle lookup
                        if s.subtitles_on && !s.subtitles.is_empty() {
                            let cue_owned = find_cue_at(&s.subtitles, pos_ms).map(str::to_owned);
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

                if let Some(bus) = s.pipeline.bus() {
                    while let Some(msg) = bus.pop() {
                        match msg.view() {
                            gst::MessageView::Element(el) => {
                                if let Some(st_msg) = el.structure() {
                                    if st_msg.name() == "spectrum" {
                                        if let Ok(mags) = st_msg.get::<gst::List>("magnitude") {
                                            for (i, v) in mags.iter().take(32).enumerate() {
                                                if let Ok(db) = v.get::<f32>() {
                                                    let norm =
                                                        ((db + 72.0) / 72.0).clamp(0.02, 1.0);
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
                                    loop_restart = true;
                                } else if let Some(cur) = s.current_idx {
                                    if cur + 1 < s.playlist.len() {
                                        next_on_eos = Some(cur + 1);
                                    } else {
                                        s.is_playing = false;
                                        s.btn_play.set_label("▶");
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
                        Format::ARgb32,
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
                seek_with_rate(&s.pipeline, gst::ClockTime::from_mseconds(a_ms), rate);
            } else if loop_restart {
                let s = st.borrow();
                seek_with_rate(&s.pipeline, gst::ClockTime::ZERO, s.playback_rate);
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
                        s.time_lbl
                            .set_text(&format!("{} / {}", format_time(pos_s), format_time(dur_s)));
                        let pct = (pos.mseconds() as f64 / dur.mseconds().max(1) as f64) * 100.0;
                        s.seeking_lock = true;
                        Some((s.seek_scale.clone(), pct))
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
            set_btn_active(&s.btn_shader, mode != VulkanShaderMode::PureBypass);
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
            let lbl = if on {
                format!("Split: {pct}%")
            } else {
                "Split".to_string()
            };
            s.btn_split.set_label(&lbl);
            set_btn_active(&s.btn_split, on);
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
            set_btn_active(&s.btn_loupe, on);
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
            s.deck_revealer.set_reveal_child(on);
            set_btn_active(&s.btn_deck, on);
            show_osd(
                &mut s,
                if on {
                    "🎛️ Live Studio Deck: ON"
                } else {
                    "Studio Deck: Hidden"
                },
            );
        })
    };

    let toggle_play_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            if s.is_playing {
                let _ = s.pipeline.set_state(gst::State::Paused);
                s.is_playing = false;
                s.btn_play.set_label("▶");
                show_osd(&mut s, "⏸ Paused");
            } else if s.current_idx.is_some() {
                let _ = s.pipeline.set_state(gst::State::Playing);
                s.is_playing = true;
                s.btn_play.set_label("⏸");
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
                s.btn_play.set_label("▶");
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
                s.btn_play.set_label("▶");
            }
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let step_ns = s.frame_duration_ns.load(Ordering::Relaxed);
                let target_ns = pos.nseconds().saturating_sub(step_ns);
                let _ = s.pipeline.seek_simple(
                    gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                    gst::ClockTime::from_nseconds(target_ns),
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
            set_btn_active(&s.btn_ambilight, on);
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
            let mut s = st.borrow_mut();
            s.subtitles_on = !s.subtitles_on;
            let on = s.subtitles_on;
            if !on {
                s.sub_lbl.set_visible(false);
            }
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
            s.playlist_scroll.set_visible(s.show_playlist);
            set_btn_active(&s.btn_playlist, s.show_playlist);
        })
    };

    let toggle_mute_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let mut s = st.borrow_mut();
            s.muted = !s.muted;
            s.volume_elem.set_property("mute", s.muted);
            if s.muted {
                s.vol_lbl.set_text("MUTE");
                show_osd(&mut s, "🔇 Muted");
            } else {
                let pct = s.volume_pct.round() as i32;
                s.vol_lbl.set_text(&format!("{pct}%"));
                show_osd(&mut s, format!("🔊 Volume: {pct}%"));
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
        let st = Rc::clone(&state);
        seek_scale.connect_value_changed(move |scale| {
            let Ok(s) = st.try_borrow() else {
                return;
            };
            if s.seeking_lock {
                return;
            }
            if let Some(dur) = s.pipeline.query_duration::<gst::ClockTime>() {
                let target_ms = (dur.mseconds() as f64 * (scale.value() / 100.0)) as u64;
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
            let v = scale.value();
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            s.volume_pct = v;
            s.muted = false;
            s.volume_elem.set_property("mute", false);
            s.volume_elem.set_property("volume", v / 100.0);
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
            let s = st.borrow();
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let target = pos.seconds().saturating_sub(5);
                seek_with_rate(
                    &s.pipeline,
                    gst::ClockTime::from_seconds(target),
                    s.playback_rate,
                );
            }
        });
    }
    {
        let st = Rc::clone(&state);
        btn_fwd5.connect_clicked(move |_| {
            let s = st.borrow();
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                let target = pos.seconds() + 5;
                seek_with_rate(
                    &s.pipeline,
                    gst::ClockTime::from_seconds(target),
                    s.playback_rate,
                );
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
        btn_speed.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.playback_rate = match s.playback_rate {
                r if (r - 1.0).abs() < 0.05 => 1.25,
                r if (r - 1.25).abs() < 0.05 => 1.5,
                r if (r - 1.5).abs() < 0.05 => 2.0,
                r if (r - 2.0).abs() < 0.05 => 0.75,
                _ => 1.0,
            };
            let rate = s.playback_rate;
            s.btn_speed.set_label(&format!("{rate:.2}x"));
            if let Some(pos) = s.pipeline.query_position::<gst::ClockTime>() {
                seek_with_rate(&s.pipeline, pos, rate);
            }
            show_osd(&mut s, format!("⚡ Speed: {rate:.2}x (Pitch-Preserved)"));
        });
    }
    {
        let f = Rc::clone(&toggle_playlist_fn);
        btn_playlist.connect_clicked(move |_| f());
    }
    {
        let st = Rc::clone(&state);
        btn_theme.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.theme_idx = (s.theme_idx + 1) % THEMES.len();
            apply_theme(&mut s);
            let name = THEMES[s.theme_idx].name;
            show_osd(&mut s, format!("🎨 Theme: {name}"));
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
        let st = Rc::clone(&state);
        playlist_box.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx >= 0 {
                load_and_play_video(&st, idx as usize);
            }
        });
    }

    // ── Native GTK 4 MenuBar ─────────────────────────────────────────────────
    let menubar = gio::Menu::new();

    let file_menu = gio::Menu::new();
    file_menu.append(Some("Open Video Files..."), Some("app.open_files"));
    file_menu.append(Some("Load Subtitles (.srt)..."), Some("app.open_subs"));
    file_menu.append(Some("Save Frame Snapshot (PNG)"), Some("app.snapshot"));
    file_menu.append(Some("Toggle Playlist Sidebar"), Some("app.toggle_playlist"));
    file_menu.append(Some("Exit"), Some("app.quit"));
    menubar.append_submenu(Some("File"), &file_menu);

    let play_menu = gio::Menu::new();
    play_menu.append(Some("Play / Pause"), Some("app.play_toggle"));
    play_menu.append(Some("Step Forward 1 Frame (.)"), Some("app.step_fwd"));
    play_menu.append(Some("Step Backward 1 Frame (,)"), Some("app.step_back"));
    play_menu.append(Some("A–B Repeat Loop (B)"), Some("app.ab_cycle"));
    play_menu.append(Some("Toggle Loop Video (L)"), Some("app.loop_toggle"));
    play_menu.append(Some("Toggle Subtitles (V)"), Some("app.subs_toggle"));
    play_menu.append(
        Some("Cycle Aspect Ratio (Fit/Fill/16:9)"),
        Some("app.aspect_cycle"),
    );
    play_menu.append(Some("Mute / Unmute (M)"), Some("app.mute_toggle"));
    play_menu.append(Some("Fullscreen (F11)"), Some("app.fullscreen"));
    menubar.append_submenu(Some("Playback"), &play_menu);

    let shader_menu = gio::Menu::new();
    shader_menu.append(Some("HDR Cinema (ToneMap + CAS)"), Some("app.shader_hdr"));
    shader_menu.append(
        Some("Cyberpunk CRT (+ Chromatic Aberration)"),
        Some("app.shader_crt"),
    );
    shader_menu.append(Some("Thermal IR Vision (FLIR)"), Some("app.shader_thermal"));
    shader_menu.append(Some("Neon Edge Vision (Sobel)"), Some("app.shader_edge"));
    shader_menu.append(Some("Direct Raw (Bypass)"), Some("app.shader_raw"));
    shader_menu.append(
        Some("Toggle Split-Screen Compare (X)"),
        Some("app.toggle_split"),
    );
    shader_menu.append(
        Some("Toggle Magnifier Loupe 3.5× (G / Shift)"),
        Some("app.toggle_loupe"),
    );
    shader_menu.append(Some("Toggle Live Studio Deck (D)"), Some("app.toggle_deck"));
    shader_menu.append(Some("Toggle 4-Edge Ambilight (A)"), Some("app.toggle_ambilight"));
    shader_menu.append(
        Some("Cycle HUD: Scope / Vectorscope / OFF (H)"),
        Some("app.cycle_hud"),
    );
    menubar.append_submenu(Some("Vulkan Shaders"), &shader_menu);

    let dsp_menu = gio::Menu::new();
    dsp_menu.append(
        Some("Toggle 32-Bit Cinema Punch (+3.8dB Make-Up)"),
        Some("app.toggle_punch"),
    );
    dsp_menu.append(
        Some("Open Live 32-Bit EQ & Color Deck (D)"),
        Some("app.toggle_deck"),
    );
    menubar.append_submenu(Some("Audio DSP"), &dsp_menu);

    let theme_menu = gio::Menu::new();
    for (i, t) in THEMES.iter().enumerate() {
        theme_menu.append(Some(t.name), Some(&format!("app.theme_{i}")));
    }
    menubar.append_submenu(Some("Themes"), &theme_menu);

    let help_menu = gio::Menu::new();
    help_menu.append(Some("About Studio Vulkan Cinema"), Some("app.about"));
    menubar.append_submenu(Some("Help"), &help_menu);

    app.set_menubar(Some(&menubar));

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
        reg("mute_toggle", Some("m"), Box::new(move || f()));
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

    // ── Drag & Drop Video Files AND .SRT Subtitles ───────────────────────────
    let drop = DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    {
        let st = Rc::clone(&state);
        drop.connect_drop(move |_, val, _, _| {
            if let Ok(gfile) = val.get::<gio::File>() {
                if let Some(p) = gfile.path() {
                    add_files_to_playlist(&st, vec![p]);
                    return true;
                }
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
        let btn_b5 = btn_back5.clone();
        let btn_f5 = btn_fwd5.clone();
        let win = window.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| match key {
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
                win.unfullscreen();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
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
        let st = Rc::clone(&state);
        window.connect_close_request(move |_| {
            let _ = st.borrow().pipeline.set_state(gst::State::Null);
            glib::Propagation::Proceed
        });
    }

    let cli_files: Vec<PathBuf> = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file() && (is_video_file(p) || is_srt_file(p)))
        .collect();
    if !cli_files.is_empty() {
        add_files_to_playlist(&state, cli_files);
    }

    window.present();
}

fn main() -> glib::ExitCode {
    std::env::set_var("GSK_RENDERER", "vulkan");

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(build_ui);
    let empty: [&str; 0] = [];
    app.run_with_args(&empty)
}
