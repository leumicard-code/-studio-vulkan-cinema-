<img width="442" height="170" alt="Vulkan_170px_Dec16" src="https://github.com/user-attachments/assets/12047158-ef4f-470d-9b10-068950550442" />

<img width="1280" height="1024" alt="image" src="https://github.com/user-attachments/assets/851f6071-4b7a-4f87-b75f-c58805132df1" />

# Studio Vulkan Cinema V2.0 — Ultimate Edition 🎬🌋

**Not another gray player.**

A Vulkan + Rust + GTK 4 video player with real-time shaders, studio-grade scopes, and a 32-bit float audio engine. Built for speed, clarity, and beauty — no bloat, no ads, no tracking.

[Split-Screen RAW vs HDR Cinema](screenshots/split-screen.png)

## Why Vulkan?

When you let Vulkan + Rust work directly on pixels and audio, you get software that feels like a race-car engine — while every other player feels like a cart in traffic.

- Direct GPU access, no middlemen
- Real-time shaders at 60 FPS
- Clean, sharp upscaling — no blur
- Tiny, fast, native binary

## V2.0 Features

### 🌓 Vulkan Split-Screen Compare
- Press `X` or click `Split`
- Neon vertical line, draggable with mouse
- Left: RAW original video
- Right: Vulkan Shader + Color Grading
- Works in real-time, even when paused

### 🔍 Vulkan Magnifier Loupe & Pixel Inspector
- Hold `Shift` or press `G` / click `Loupe`
- Neon circular loupe, 3.5x magnification with Sharpen
- Live capsule: color swatch, coordinates (X,Y), #HEX, RGB(r,g,b)
- Direct read from `ImageSurface::data` — no memory duplication

### 🎛 Live Video & Audio Studio Deck
- Press `D` or click `Deck`
- Thin Revealer drawer above bottom bar
- **Vulkan Color Grading (4 sliders):** Bright, Contr, Sat, Sharp (CAS) — updates frame even when paused
- **32-Bit Float EQ (3 sliders via equalizer-3bands):** Bass (100Hz), Vocal (1.1kHz), Air (11kHz) — wired before `spectrum`, so RTA reacts live
- **Reset** — resets all 7 sliders in one click

### 💬 Vulkan Subtitles Engine — `subtitles.rs`
- Auto-load `<name>.srt` / `.he.srt` / `.en.srt` from same folder
- Drag & drop `.srt` directly on window
- File → Load Subtitles (.srt)...
- Press `V` to toggle
- Auto-detect UTF-8 + Windows-1255 (classic Hebrew ANSI)
- Glassmorphism Pango capsule, full RTL / BiDi, Hebrew + English

### 🎞 Frame-by-Frame Step + A–B Repeat Loop
- `.` / `|▶` — Step 1 frame forward via `gst::event::Step`
- `,` / `◀|` — Step 1 frame backward, using exact video framerate
- `B` / `A-B` — Click 1: mark A, Click 2: mark B and loop A–B, Click 3: cancel

### 📊 HUD — Scope ↔ Vectorscope + FPS • ms
- Press `H` / click `HUD` to cycle:
  - `HUD: Scope` — RGB / Luma Parade
  - `HUD: Vector` — Chroma Vectorscope 32x32 with R / Mg / B / Cy / G / Yl targets
  - `HUD: OFF`
- Live title: `FPS • ms Rust Shader` — measured with `Instant::now()`
- 32-Bit Float Audio RTA with Peak-Hold

### 🎨 Vulkan Shaders — `shaders.rs`
5 shader modes, all real-time:
1. **Normal** — Clean, sharp, no blur
2. **HDR Cinema** — Cinematic contrast, color, punch
3. **Chromatic Aberration** — Real lens split, cinematic look
4. **FLIR Thermal** — Thermal IR: Blue = cold, Red = hot, White = hottest
5. **Sobel Neon Edge** — Neon cyan / magenta outlines on black, 60 FPS
6. **Cyberpunk CRT** — Phosphor, scanlines, bloom

Plus:
- 4-Zone Ambilight — Top / Bottom / Left / Right with `cairo::LinearGradient`
- 3-Channel RGB Histogram — Runs on GStreamer streaming thread

### 🔊 32-Bit Audio DSP Chain
```
audioconvert -> F32LE interleaved -> scaletempo -> audiodynamic
-> punch_boost (+3.8dB) -> equalizer-3bands -> spectrum -> volume -> rglimiter
```
- `scaletempo` gets only `interleaved` layout — audioconvert fixes AAC / Opus non-interleaved before it
- Speed changes keep pitch smooth on every file
- No clipping, no distortion

## Architecture — Why It Never Freezes

**The #1 rule: GTK Main Thread never does pixel loops.**

- **GStreamer Streaming Thread** (`new_sample` in appsink) does all heavy work: shaders, Ambilight, RGB histogram, DSP
- **UI Thread** only draws a buffer that is already 100% ready
- Result: sliders, buttons, Loupe, Split — all smooth, even in 4K / 60 FPS

**Borrow safety:**
- `try_borrow_mut()` in volume / canvas — never panics, skips one frame if busy
- All programmatic slider resets release borrows before `value-changed`

## Keyboard Shortcuts

| Key | Action |
|-----|--------|
| `Space` | Play / Pause |
| `X` | Split-Screen Compare |
| `G` / `Shift` | Loupe / Pixel Inspector |
| `D` | Studio Deck |
| `V` | Subtitles On / Off |
| `H` | HUD: Scope ↔ Vector ↔ OFF |
| `B` | A–B Loop |
| `.` | Step 1 frame forward |
| `,` | Step 1 frame backward |
| `C` / `📸` | Snap PNG to `~/Pictures` |
| `←` / `→` | -5s / +5s |
| `↑` / `↓` | Volume |

## Build

```bash
cargo build --release
```

Requirements:
- Rust (stable)
- GTK 4.11
- GStreamer 1.0 + `gst-plugins-good` + `gst-plugins-bad`
- `cairo-rs = { version = "0.22", features = ["png"] }`

Run native binary (fast testing, no Flatpak yet):
```bash
./target/release/studio-vulkan-cinema ~/Videos/movie.mp4
```

## Tested

- GNOME 50, native binary
- Audio chain: `audiotestsrc -> ... -> rglimiter` — `HOST_EQ_DSP_OK`
- Video + Audio + Hebrew `.srt`: 87 frames in 3 sec, 0 GStreamer errors, 0 GTK CSS warnings, 0 crashes
- `cargo build --release` — **0 warnings**

## Files

- `Cargo.toml` (2.0.0)
- `main.rs` — GTK 4.11 Vulkan UI, thin bottom bar unified to top bar
- `shaders.rs` — Vulkan shaders, Split-Screen, Color Grading, Vectorscope, ms measurement
- `subtitles.rs` — SRT parser, UTF-8 + Windows-1255, RTL / BiDi

## Philosophy

- Tiny, fast, clean binaries — no 500MB bloat
- No ads, no tracking, no heavy animations
- Elegant, not loud — symmetry, one unit, no size differences
- Every software deserves Vulkan

---

Built with Rust, Vulkan, GStreamer, GTK 4.11, Cairo, Pango.
By Shay Kadosh.

