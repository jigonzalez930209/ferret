# Windows: content offset and repaint delay in the undecorated window

Ferret's window has no OS decorations (`crisol` draws the title bar). On some Windows 10/11
machines (notably with legacy Intel HD OpenGL drivers), the content is drawn shifted right
and down and squashed, the pointer looks offset, or the window keeps showing a stale frame
after a resize, maximize, restore, or focus change.

## Causes and fixes (in `crisol-window` via `crisol::start_window_frame`)

1. `winit` writes `WS_CAPTION | WS_BORDER` back on every flag change, and the driver places
   the GL surface below that caption. `crisol::start_window_frame(cc)` installs
   `BorderlessFrame`, which filters `WM_STYLECHANGING`.
2. The driver keeps presenting the last frame stretched over the new geometry until a new
   frame is drawn, and `egui` only redraws on input. `BorderlessFrame` requests a repaint
   on `WM_WINDOWPOSCHANGED`, `WM_SIZE`, `WM_STYLECHANGED`, and `WM_DPICHANGED`, and keeps
   repainting briefly (`REPAINT_AFTER_CHANGE`), then goes idle.
3. On machines without OpenGL 2 (such as VMs or remote desktops offering only OpenGL 1.1),
   `crates/ferret-app/src/renderer.rs` retries startup with `wgpu` on Direct3D 12.

## Diagnostics

| Variable | Effect |
|---|---|
| `CRISOL_FRAME_DEBUG=1` | Magenta frame on egui's content edge, green crosshair at egui's pointer, log in `%TEMP%\crisol-frame.log`. |
| `CRISOL_FRAME_REPAINT=0` | Style filter on, repaint after change off. |
| `CRISOL_FRAME_FIX=0` | Every frame correction off (plain winit). |

## Probe

`scripts/windows/ferret-frame-probe.ps1` (run through the three `.bat` files) restores,
maximizes, minimizes and refocuses the window, moves and drags the pointer, drags the title
bar, and measures the render and pointer offsets in screenshots; it zips everything next to
the script. The `Windows frame probe` workflow runs it on hosted runners (Mesa llvmpipe) and
uploads `frame-debug-bundle` (`ferret-rs.exe` plus the scripts) for testing on affected
machines. Read `scripts/windows/LEEME-frame-debug.txt` in the bundle.
