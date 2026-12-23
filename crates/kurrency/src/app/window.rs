//! The window: its options at startup (the remembered frame, on a display
//! that is still connected), client-side decoration chrome on Linux, fitting
//! its height to the list (DESIGN §1), and remembering its frame.

use std::time::Duration;

use gpui_kit::component::{TitleBar, window_paddings};
use gpui_kit::{
    App, Bounds, Context, Decorations, Edges, Pixels, Size, Window, WindowBounds,
    WindowDecorations, WindowOptions, point, px, size,
};
use kurrency_core::settings;

use super::KurrencyApp;
use crate::layout;

/// The 1px frame border `gpui-component`'s `WindowBorder` draws on every
/// untiled edge of a client-decorated window.
const CSD_BORDER: Pixels = px(1.);

/// Half-width of `gpui-component`'s `WindowBorder` resize hit band around each
/// untiled visible frame edge.
const CSD_RESIZE_HIT: Pixels = px(4.);

/// `Platform::compositor_name()` when `gpui_platform_linux` runs on Wayland.
const WAYLAND_COMPOSITOR: &str = "Wayland";

/// Whether GPUI is currently connected to a Wayland compositor.
///
/// Queries GPUI's active backend rather than `WAYLAND_DISPLAY`, so
/// `WAYLAND_DISPLAY=""` (XWayland/X11 fallback) and `WAYLAND_SOCKET` agree
/// with what GPUI actually opened, and headless tests stay deterministic.
pub(super) fn on_wayland(cx: &App) -> bool {
    cx.compositor_name() == WAYLAND_COMPOSITOR
}

/// Whether the window is tiled on any edge under client-side decorations.
fn is_tiled(window: &Window) -> bool {
    matches!(
        window.window_decorations(),
        Decorations::Client { tiling } if tiling.is_tiled()
    )
}

/// Outer chrome (drop-shadow padding plus 1px border) that `gpui-component`'s
/// `WindowBorder` places around the app surface on each side.
///
/// Zero under server-side decorations (macOS, Windows, SSD Linux compositors)
/// and zero on tiled edges.
pub(super) fn window_chrome(window: &Window) -> Edges<Pixels> {
    let mut insets = window_paddings(window);
    if let Decorations::Client { tiling } = window.window_decorations() {
        if !tiling.top {
            insets.top += CSD_BORDER;
        }
        if !tiling.bottom {
            insets.bottom += CSD_BORDER;
        }
        if !tiling.left {
            insets.left += CSD_BORDER;
        }
        if !tiling.right {
            insets.right += CSD_BORDER;
        }
    }
    insets
}

/// The content area inside `WindowBorder`'s client-side shadow and border.
///
/// Equals `window.viewport_size()` under server-side decorations.
pub(crate) fn content_size(window: &Window) -> Size<Pixels> {
    let viewport = window.viewport_size();
    let chrome = window_chrome(window);
    size(
        (viewport.width - chrome.left - chrome.right).max(px(0.)),
        (viewport.height - chrome.top - chrome.bottom).max(px(0.)),
    )
}

/// Which window decoration mode to request on startup.
///
/// `TitlebarOptions::appears_transparent` hides the system title bar on macOS
/// and Windows only. On Wayland, request client-side decorations so KDE/KWin
/// does not stack a native title bar above Kurrency's unified header, while
/// compositors that decide themselves (Hyprland, tiled windows in Sway) still
/// negotiate `Decorations::Server`. niri draws no title bar but grants any
/// request, so it gets none and its `prefer-no-csd` setting decides (without
/// it, niri offers client-side decorations only). On X11, `gpui_platform_linux` does not clip
/// pointer input to the visible frame (`set_input_region` is a no-op there),
/// so keep server-side decorations rather than letting transparent drop
/// shadows intercept clicks underneath.
///
/// `desktop` is `XDG_CURRENT_DESKTOP`, a list separated by colons.
pub(super) fn requested_decorations(
    wayland: bool,
    desktop: Option<&str>,
) -> Option<WindowDecorations> {
    let niri = desktop.is_some_and(|names| names.split(':').any(|name| name == "niri"));
    (wayland && !niri).then_some(WindowDecorations::Client)
}

/// The saved content width, or the default [`layout::metrics::WIDTH`].
pub(super) fn initial_width(settings: &settings::Settings) -> f32 {
    settings
        .window
        .map(|saved| saved.width)
        .filter(|width| width.is_finite())
        .map_or(layout::metrics::WIDTH, |width| {
            width.max(layout::metrics::MIN_WIDTH)
        })
}

/// Surface-local pointer input region: `Some(rect)` restricts input to the
/// visible frame plus its resize band; `None` restores full-surface input.
pub(super) type InputRegion = Option<Bounds<Pixels>>;

/// The surface-local pointer input rectangle for a client-decorated window:
/// the visible frame plus the outer [`CSD_RESIZE_HIT`] band on each untiled
/// edge, letting clicks in the transparent drop shadow beyond it pass through
/// to windows underneath. Returns `None` under SSD or when there is no shadow
/// padding (whole surface receives input).
pub(super) fn csd_input_region(window: &Window) -> InputRegion {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return None;
    };
    let paddings = window_paddings(window);
    if paddings.top <= px(0.)
        && paddings.bottom <= px(0.)
        && paddings.left <= px(0.)
        && paddings.right <= px(0.)
    {
        return None;
    }
    let viewport = window.viewport_size();
    let inset = |tiled: bool, pad: Pixels| {
        if tiled {
            px(0.)
        } else {
            (pad - CSD_RESIZE_HIT).max(px(0.))
        }
    };
    let left = inset(tiling.left, paddings.left);
    let top = inset(tiling.top, paddings.top);
    let right = (viewport.width - inset(tiling.right, paddings.right)).max(left);
    let bottom = (viewport.height - inset(tiling.bottom, paddings.bottom)).max(top);
    if right <= left || bottom <= top {
        return None;
    }
    Some(Bounds::from_corners(point(left, top), point(right, bottom)))
}

/// Inputs that decide the window's fitted outer size. When any of these
/// changes (currency count, windowed state, decoration/tiling mode, fractional
/// scale factor, or the monitor the window sits on), [`KurrencyApp::fit_window`]
/// runs again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FitKey {
    rows: usize,
    windowed: bool,
    decorations: Decorations,
    scale_bits: u32,
    display_height_bits: Option<u32>,
}

/// The main window's options: titled, at the height that fits the list, at
/// the remembered position and width when they are still on a connected
/// display (otherwise centred), with the Wayland app id and Wayland CSD
/// requested for the custom title bar.
pub(crate) fn window_options(cx: &mut App) -> WindowOptions {
    let mut options = TitleBar::window_options();
    if let Some(titlebar) = &mut options.titlebar {
        titlebar.title = Some("Kurrency".into());
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
    options.window_decorations = requested_decorations(on_wayland(cx), desktop.as_deref());
    // Open at the height that fits the list, so floating window
    // managers get a compact size hint; the view keeps fitting it.
    // The remembered position and width come back when they are
    // still on a connected display; otherwise the window is centred.
    let settings = settings::load(
        settings::default_path().as_deref(),
        sys_locale::get_locale().as_deref(),
    );
    let visible = cx
        .primary_display()
        .map(|display| f32::from(display.visible_bounds().size.height));
    let height = layout::fit_height(settings.currencies.len(), visible);
    let displays = cx.displays();
    let frames: Vec<settings::WindowGeometry> = displays
        .iter()
        .map(|display| {
            let b = display.bounds();
            settings::WindowGeometry {
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                width: f32::from(b.size.width),
                height: f32::from(b.size.height),
            }
        })
        .collect();
    // On Wayland the compositor places the window and only the size
    // is remembered (see `SavedWindow`), so it is never positioned.
    let restored = settings
        .window
        .filter(|_| !on_wayland(cx))
        .and_then(settings::SavedWindow::frame)
        .and_then(|saved| layout::restore_frame(saved, &frames, height));
    let width = initial_width(&settings);
    options.window_bounds = Some(WindowBounds::Windowed(match restored {
        Some((ix, frame)) => {
            options.display_id = Some(displays[ix].id());
            Bounds::new(
                point(px(frame.x), px(frame.y)),
                size(px(frame.width), px(frame.height)),
            )
        }
        None => Bounds::centered(None, size(px(width), px(height)), cx),
    }));
    options.window_min_size = Some(size(
        px(layout::metrics::MIN_WIDTH),
        px(layout::metrics::MIN_HEIGHT),
    ));
    options.app_id = Some("dev.kurrency.Kurrency".to_string());
    options
}

const SAVE_BOUNDS_AFTER: Duration = Duration::from_millis(500);

impl KurrencyApp {
    /// Applies the Wayland/CSD pointer input region only when it changes, so
    /// transparent drop-shadow pixels outside the resize band pass clicks
    /// through without spamming `wl_surface.commit()`.
    pub(super) fn sync_input_region(&mut self, window: &Window) {
        let region = csd_input_region(window);
        if self.last_input_region == Some(region) {
            return;
        }
        if self.last_input_region.is_none() && region.is_none() {
            self.last_input_region = Some(None);
            return;
        }
        self.last_input_region = Some(region);
        match region {
            Some(bounds) => window.set_input_region(Some(&[bounds])),
            None => window.set_input_region(None),
        }
    }

    pub(super) fn fit_key(&self, window: &Window, cx: &App) -> FitKey {
        FitKey {
            rows: self.rows.len(),
            windowed: matches!(window.window_bounds(), WindowBounds::Windowed(_)),
            decorations: window.window_decorations(),
            scale_bits: window.scale_factor().to_bits(),
            display_height_bits: window
                .display(cx)
                .map(|display| f32::from(display.visible_bounds().size.height).to_bits()),
        }
    }

    /// The window moved or was resized: remember its frame once it has been
    /// still for [`SAVE_BOUNDS_AFTER`].
    ///
    /// Keeping one task alive instead of spawning a new one on every `WM_SIZE`
    /// / `WM_MOVE` avoids flooding Windows' modal resize loop with foreground
    /// task messages and uncancelled threadpool timers (which would starve
    /// `WM_PAINT` and write settings mid-drag).
    pub(super) fn window_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fitted_floating
            && matches!(window.window_bounds(), WindowBounds::Windowed(_))
            && !is_tiled(window)
        {
            let width = f32::from(content_size(window).width);
            if width.is_finite() && width >= layout::metrics::MIN_WIDTH {
                self.floating_width = width;
            }
        }
        self.bounds_changed_at = Some(cx.background_executor().now());
        if self._save_bounds.is_some() {
            return;
        }
        self._save_bounds = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let remaining = this
                    .read_with(cx, |this, cx| {
                        let now = cx.background_executor().now();
                        this.bounds_changed_at.map_or(Duration::ZERO, |at| {
                            SAVE_BOUNDS_AFTER.saturating_sub(now.saturating_duration_since(at))
                        })
                    })
                    .unwrap_or(Duration::ZERO);
                if remaining.is_zero() {
                    break;
                }
                cx.background_executor().timer(remaining).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.bounds_changed_at = None;
                this._save_bounds = None;
                this.remember_bounds(window, cx);
            });
        }));
    }

    /// Saves the window's content frame (untiled windowed only; maximised,
    /// fullscreen and tiled windows keep the last floating windowed frame).
    ///
    /// Client-side shadow and border chrome are stripped from `width`/`height`
    /// so saved sizes stay consistent across CSD and SSD sessions. On Wayland
    /// the compositor owns the position, which a client cannot read, so `x`
    /// and `y` are left out there.
    pub(crate) fn remember_bounds(&mut self, window: &Window, cx: &App) {
        let WindowBounds::Windowed(bounds) = window.window_bounds() else {
            return;
        };
        if is_tiled(window) {
            return;
        }
        let chrome = window_chrome(window);
        let position =
            (!on_wayland(cx)).then(|| (f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
        let frame = settings::SavedWindow {
            x: position.map(|(x, _)| x),
            y: position.map(|(_, y)| y),
            width: f32::from(bounds.size.width - chrome.left - chrome.right).max(0.),
            height: f32::from(bounds.size.height - chrome.top - chrome.bottom).max(0.),
        };
        if self.prefs.window != Some(frame) {
            self.prefs.window = Some(frame);
            self.save_settings();
        }
    }

    /// Resizes the window height to the content (DESIGN §1), keeping the
    /// floating content width (or resetting it to the default) and accounting
    /// for any client-side shadow and border chrome. Returns whether a resize
    /// was requested. Tiling compositors may ignore the request.
    pub(super) fn fit_window(
        &mut self,
        reset_width: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(window.window_bounds(), WindowBounds::Windowed(_)) || is_tiled(window) {
            return false;
        }
        if reset_width {
            self.floating_width = layout::metrics::WIDTH;
        }
        self.fitted_floating = true;
        let wayland = on_wayland(cx);
        let visible = window.display(cx).map(|display| {
            let reported = f32::from(display.visible_bounds().size.height);
            if wayland {
                layout::wayland_logical_height(reported, window.scale_factor())
            } else {
                reported
            }
        });
        let chrome = window_chrome(window);
        let chrome_w = f32::from(chrome.left + chrome.right);
        let chrome_h = f32::from(chrome.top + chrome.bottom);
        let width = px(self.floating_width + chrome_w);
        let height = layout::fit_height(self.rows.len(), visible) + chrome_h;
        let viewport = window.viewport_size();
        if (f32::from(viewport.height) - height).abs() >= 1.
            || (f32::from(viewport.width) - f32::from(width)).abs() >= 1.
        {
            log::debug!("fitting the window to {width:?} × {height}");
            window.resize(size(width, px(height)));
            true
        } else {
            false
        }
    }
}
