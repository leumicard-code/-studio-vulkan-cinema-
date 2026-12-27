<img width="256" height="81" alt="vulkan_logo_watermark" src="https://github.com/user-attachments/assets/37c4eafd-1eed-4a7a-9bd1-a11ef3190c1a" />
<img width="1138" height="860" alt="image" src="https://github.com/user-attachments/assets/56d92669-9e10-4937-ae36-5a11309ffbf7" />


# Studio Vulkan Cinema V3.0.0

A fast, native Wayland Linux video player written in **Rust** with **GTK 4 + libadwaita** (`GSK_RENDERER=vulkan`) and a **GStreamer 32-bit float Audio DSP** pipeline — featuring 4-edge Ambilight, real-time video pixel effects, live color grading & EQ, split-screen compare, a 3.5× pixel inspector loupe, broadcast scopes, and full Hebrew subtitle & keyboard-layout support.

---

## Highlights

- **Modern Native GTK 4 / libadwaita UI** — `AdwHeaderBar`, toggleable classic `PopoverMenuBar` (`Alt+M`), searchable Playlist sidebar with cached file sizes & formats, and **10 Studio Cinema themes** (default: *Midnight Cinema*, including *Frost Light* and *Rose Pine Dawn*).
- **KDE-Style Fullscreen Auto-Hide** — Top header bar, optional menu bar, bottom transport panel, status strip, and Studio Deck float smoothly over the video (`AdwToolbarView` extend-to-edge) without resizing or jumping the picture. After **2.2s** idle (play, pause, or idle), the panels and cursor auto-hide; moving the mouse anywhere restores them immediately. Guarded against Wayland jitter, panel hover, open menus/popovers, and active seek/split drags, with dynamic OSD/Subtitle/HUD offsets.
- **5 Real-Time Video Modes** — Off-thread single-pass multi-core CPU engine with L1-cache LUTs and zero extra shader crates:
  - `HDR Cinema` (tone curve + horizontal CAS sharpening + saturation lift)
  - `Cyber CRT` (chromatic aberration + scanlines)
  - `Thermal IR` (FLIR-style thermal palette)
  - `Neon Edge` (Sobel-like luminance edge detection tinted by theme accent)
  - `Direct Raw` (bypass / grading-only path)
- **Split-Screen Compare** — Draggable vertical divider comparing raw input vs. active shader + grading, with an on-canvas percentage pill. **Double-click the divider** to reset to `50%` without toggling fullscreen.
- **3.5× Magnifier Loupe & Pixel Inspector** — Hold `Shift` or toggle `G` to inspect crisp `Nearest`-filtered pixels with a crosshair, `(x, y)` coordinates, `#HEX`, and `RGB` swatch.
- **4-Edge Directional Ambilight** — 14 concentric Gaussian-weighted rounded rings dynamically radiating smoothed colors sampled from the Top, Bottom, Left, and Right edges of the **processed** frame.
- **2-Card Live Studio Deck (`D`)** — Real-time sliders for **Color Grading** (*Brightness, Contrast, Saturation, Sharpness*) and **32-Bit Audio DSP** (*Bass, Vocal, Air* 3-band EQ, *Cinema Punch* soft-knee compressor + make-up boost, and *Reset*). Edits reprocess cached raw frames instantaneously even while paused.
- **Glassmorphic Studio HUD (`H`)** — Switches between:
  - **RGB / Luma Waveform Parade** + live FPS & Rust shader ms/frame
  - **32×32 Cb/Cr Chroma Vectorscope** (scaled cleanly so pure primaries stay inside the graticule)
  - **32-Band Audio RTA** with peak hold and smooth decay to zero on pause/mute
- **32-Bit Float Audio DSP** — Pitch-preserving playback speed (`0.50×`–`2.00×` via `scaletempo`), 3-band equalizer (`equalizer-3bands`), soft-knee `audiodynamic` compressor + `+3.8 dB` make-up boost (*Cinema Punch*), optional 32-band `spectrum` analyzer, and `rglimiter`.
- **Precision Playback & Playlist** — Accurate A–B repeat loop (with seek cooldown), single-video loop, frame-by-frame stepping (`,` / `.`) preserving playback rate, millisecond-accurate `-5s` / `+5s` jumps, EOS auto-rewind on `Play`, drag-and-drop multi-file support (`gdk::FileList` + `gio::File`) including simultaneous video + `.srt` drops, relative CLI paths & `file://` URIs, and PNG frame snapshots with millisecond timestamps in `~/Pictures`.
- **Hebrew-First SRT Subtitle Engine** — Auto-detects **UTF-8 (BOM)**, **UTF-16 LE/BE (BOM)**, and full **Windows-1255** (including niqqud, geresh `׳`, gershayim `״`, `×`/`÷`, `LRM`/`RLM`). Handles whitespace-only block separators, safe HTML/ASS tag stripping (preserving literal `<` like `"ציון < 100"`), HTML entity decoding, overlapping multi-speaker cues, and companion auto-load (`.srt`, `.he.srt`, `.heb.srt`, `.iw.srt`, `.en.srt`, `.eng.srt`).

---

## Architecture

| Layer | Implementation |
| --- | --- |
| **UI & Compositing** | `gtk4` (`0.11`, `v4_22`) + `libadwaita` (`0.9`, `v1_6`) with `GSK_RENDERER=vulkan`, drawing opaque `cairo::Format::Rgb24` frames |
| **Video Decode & Audio DSP** | `gstreamer` (`0.25`): `playbin` → multi-threaded `videoconvert` → `BGRA` `appsink` (off-thread); `audioconvert → F32LE → scaletempo → equalizer-3bands → audiodynamic → volume → spectrum (optional) → volume → rglimiter → audioconvert → audioresample → autoaudiosink` |
| **Pixel Processing (`src/shaders.rs`)** | **Single-pass** multi-core CPU engine (`std::thread::scope`, running band 0 on the calling thread) using 256-entry L1-cache tone/palette LUTs, fixed-point (`>> 8`) math with zero inner-loop divisions, bounds-checked frame validation (`Option<ProcessedFrame>`), and a safe-Rust `PooledBgra` buffer pool to recycle frame buffers without repeated multi-MB allocations |
| **Frame Telemetry** | Sparse `4×4` analysis pass over the **processed output frame** (cache-hot) computing 4-edge Ambilight, 32-bin RGB/Luma parade, and 32×32 Cb/Cr vectorscope so scopes react live to grading and shader changes |
| **Subtitles (`src/subtitles.rs`)** | Binary-searched `O(log N)` active cue lookup with overlapping cue joining and full UTF-8 / UTF-16 / Windows-1255 decoding |

> **Design note:** Despite the *Vulkan* name (referring to GTK 4's GSK Vulkan renderer), the pixel shader modes in `src/shaders.rs` currently run as a fused single-pass **CPU** software pipeline in pure Rust — no `wgpu`/`ash`/GLSL shader compiler dependencies required.

---

## Benchmarks

Measured with `cargo test --release -- --nocapture` on full grading (`brightness`, `contrast`, `saturation`, `sharpen = 2.0`) with `PooledBgra` enabled:

| Resolution | HDR Cinema | Cyber CRT | Thermal IR | Neon Edge | Direct Raw |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1024×576** | 1.84 ms/frame | 0.82 ms/frame | 0.34 ms/frame | 1.16 ms/frame | 1.00 ms/frame |
| **1920×1080** | 4.23 ms/frame | 2.76 ms/frame | 1.03 ms/frame | 3.97 ms/frame | 3.36 ms/frame |

---

## Keyboard Shortcuts

All single-key shortcuts automatically work on both **English and Hebrew keyboard layouts**.

| Shortcut | Hebrew Key | Action |
| --- | :---: | --- |
| `Space` | — | Play / Pause |
| `F` / `F11` / Double-Click | `כ` | Toggle Fullscreen |
| `Esc` | — | Exit Fullscreen (or clear & unfocus playlist search) |
| `←` / `→` | — | Seek Backward / Forward 5s |
| `↑` / `↓` / Mouse Wheel | — | Volume ±5% (0%–150%) |
| `,` / `.` | `ת` / `ץ` | Step Backward / Forward 1 Frame |
| `M` | `צ` | Mute / Unmute |
| `L` | `ך` | Toggle Single-Video Loop |
| `B` | `נ` | Cycle A–B Repeat Loop (`A` → `B` → `OFF`) |
| `V` | `ה` | Toggle Subtitles (or open `.srt` file dialog if none loaded) |
| `Z` | `ז` | Cycle Aspect Ratio (`Fit` / `Fill` / `16:9`) |
| `S` | `ד` | Cycle Real-Time Shader Mode |
| `X` | `ס` | Toggle Split-Screen Compare (drag line; double-click resets to 50%) |
| `G` / Hold `Shift` | `ע` | Toggle / Hold 3.5× Magnifier Loupe & Pixel Inspector |
| `D` | `ג` | Toggle Live Studio Deck (Color Grading + Audio EQ) |
| `A` | `ש` | Toggle 4-Edge Ambilight |
| `H` | `י` | Cycle HUD (`Scope` / `Vector` / `OFF`) |
| `C` | `ב` | Save Frame Snapshot PNG to `~/Pictures` |
| `Ctrl+O` | — | Open Video Files |
| `Ctrl+B` | — | Toggle Playlist Sidebar |
| `Alt+M` | — | Toggle Classic Menu Bar |
| `F1` | — | About Dialog |
| `Ctrl+Q` | — | Quit |

---

## Installation & Build

### Flatpak (Pre-built Bundle)

Install the bundled Flatpak (uses `org.gnome.Platform//50` with `GSK_RENDERER=vulkan`):

```bash
flatpak install --user -y io.github.shaykadosh.StudioVulkanCinema.flatpak
flatpak run io.github.shaykadosh.StudioVulkanCinema
```

A Flatpak manifest (`io.github.shaykadosh.StudioVulkanCinema.json`) is also included for rebuilding from source against `org.gnome.Sdk//50` and `org.freedesktop.Sdk.Extension.rust-stable`.

### Build from Source (Cargo)

**Dependencies:**
- Rust toolchain (edition 2021)
- GTK 4 (≥ 4.22), libadwaita (≥ 1.6), Cairo, pkg-config
- GStreamer 1.0 + base/good/bad plugins (`playbin`, `videoconvert`, `audioconvert`, `audioresample`, `autoaudiosink`, `equalizer-3bands`, `audiodynamic`, `scaletempo`, `rglimiter`, and optional `spectrum`)

```bash
cargo build --release
./target/release/studio-vulkan-cinema [video-or-srt-files...]
```

Run unit tests and shader benchmarks:

```bash
cargo test --release -- --nocapture
```

---

## Project Structure

```text
studio_vulkan_cinema/
├── Cargo.toml
├── Cargo.lock
├── io.github.shaykadosh.StudioVulkanCinema.json     # Flatpak manifest (GNOME 50)
├── io.github.shaykadosh.StudioVulkanCinema.flatpak  # Pre-built Flatpak bundle
├── data/
│   ├── io.github.shaykadosh.StudioVulkanCinema.desktop
│   ├── io.github.shaykadosh.StudioVulkanCinema.metainfo.xml
│   └── io.github.shaykadosh.StudioVulkanCinema.svg
└── src/
    ├── main.rs       # GTK 4 / libadwaita UI, fullscreen auto-hide, GStreamer DSP, HUD
    ├── shaders.rs    # Multi-core L1-LUT pixel engine, PooledBgra, Ambilight & scope stats
    └── subtitles.rs  # SRT parser (UTF-8, UTF-16 LE/BE, full Windows-1255, overlaps)
```

---

## Author & License

Created by **Shay Kadosh** (`io.github.shaykadosh.StudioVulkanCinema`).  
Project license declared in AppStream metadata: **MIT**.
