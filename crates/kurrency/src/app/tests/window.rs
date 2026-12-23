//! Window options, client-side decoration chrome (Wayland / composited X11),
//! bounds persistence, and TitleBar click handling.

use gpui_kit::component::{window_corner_radii, window_paddings};
use gpui_kit::{Bounds, Corners, Decorations, Tiling, WindowDecorations, point, size};

use super::*;

fn set_decorations(cx: &mut VisualTestContext, decorations: Decorations) {
    let handle = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(handle, decorations);
}

#[gpui_kit::test]
fn window_options_requests_csd_only_on_wayland_and_sets_app_id(cx: &mut TestAppContext) {
    let requested = super::super::window::requested_decorations;
    let client = Some(WindowDecorations::Client);
    assert_eq!(requested(true, None), client);
    assert_eq!(requested(true, Some("KDE")), client);
    assert_eq!(requested(false, Some("KDE")), None);
    // niri grants what is asked for; its own setting decides.
    assert_eq!(requested(true, Some("niri")), None);
    let options = cx.update(|cx| {
        gpui_kit::init(cx);
        window_options(cx)
    });
    // The headless test platform is not Wayland, so decorations stay default.
    assert_eq!(options.window_decorations, None);
    assert_eq!(options.app_id.as_deref(), Some("dev.kurrency.Kurrency"));
}

#[gpui_kit::test]
fn csd_fit_adds_chrome_once_and_restores_on_ssd(cx: &mut TestAppContext) {
    let (app, cx) = open_with(cx, None, settings(&["USD", "EUR", "JPY"], "100"));
    cx.simulate_resize(size(px(layout::metrics::WIDTH), px(500.)));
    draw(cx);

    let untiled_csd = Decorations::Client {
        tiling: Tiling::default(),
    };
    set_decorations(cx, untiled_csd);
    draw(cx);

    // Entering CSD expands the outer window by the shadow+border chrome so
    // the visible inner content stays at WIDTH × fit_height.
    let (chrome_w, chrome_h) = cx.update(|window, _| {
        let c = super::super::window::window_chrome(window);
        (f32::from(c.left + c.right), f32::from(c.top + c.bottom))
    });
    assert!(chrome_w > 0. && chrome_h > 0.);

    let expected_h3 = layout::fit_height(3, None);
    let bounds = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(bounds.width), layout::metrics::WIDTH + chrome_w);
    assert_eq!(f32::from(bounds.height), expected_h3 + chrome_h);

    // Sync the test viewport to the resized outer size (as the compositor does)
    // and check the content size and subsequent row additions do not double-add chrome.
    cx.simulate_resize(bounds);
    draw(cx);
    let content = cx.update(|window, _| content_size(window));
    assert_eq!(f32::from(content.width), layout::metrics::WIDTH);
    assert_eq!(f32::from(content.height), expected_h3);

    cx.update(|window, cx| app.update(cx, |app, cx| app.add_currency("GBP", window, cx)));
    draw(cx);
    let bounds = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(bounds.width), layout::metrics::WIDTH + chrome_w);
    assert_eq!(
        f32::from(bounds.height),
        layout::fit_height(4, None) + chrome_h
    );

    // Tiling under CSD skips resizing; untiling even when the compositor leaves
    // the previous tiled size (configure 0×0) restores the floating content width.
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::tiled(),
        },
    );
    cx.simulate_resize(size(px(960.), px(1080.)));
    draw(cx);
    assert_eq!(
        cx.update(|window, _| window.bounds().size),
        size(px(960.), px(1080.))
    );

    set_decorations(cx, untiled_csd);
    draw(cx);
    let bounds = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(bounds.width), layout::metrics::WIDTH + chrome_w);
    assert_eq!(
        f32::from(bounds.height),
        layout::fit_height(4, None) + chrome_h
    );

    // Syncing the restored floating outer size and switching back to SSD strips chrome.
    cx.simulate_resize(bounds);
    draw(cx);
    set_decorations(cx, Decorations::Server);
    draw(cx);
    let bounds = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(bounds.width), layout::metrics::WIDTH);
    assert_eq!(f32::from(bounds.height), layout::fit_height(4, None));
}

#[gpui_kit::test]
fn launch_tiled_then_untiled_restores_floating_width(cx: &mut TestAppContext) {
    // Open straight into a tiled state before any floating fit has run.
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
    });
    let mut app = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let rates = cx.new(|_| RatesStore::from_table(table()));
        let view = cx.new(|cx| {
            KurrencyApp::with_state(
                settings(&["USD", "EUR", "JPY"], "100"),
                None,
                rates,
                window,
                cx,
            )
        });
        app = Some(view.clone());
        Root::new(view, window, cx)
    });
    let app = app.unwrap();
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let sub = cx.observe_window_bounds(window, KurrencyApp::window_moved);
            app._subscriptions.push(sub);
        });
    });

    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::tiled(),
        },
    );
    cx.simulate_resize(size(px(960.), px(1080.)));
    draw(cx);
    assert_eq!(
        cx.update(|window, _| window.bounds().size),
        size(px(960.), px(1080.))
    );

    // Untile without the compositor supplying a new size (Wayland configure 0×0):
    // must restore WIDTH + chrome_w rather than staying stuck at 960px.
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    let chrome = cx.update(|window, _| super::super::window::window_chrome(window));
    let expected_w = layout::metrics::WIDTH + f32::from(chrome.left + chrome.right);
    let expected_h = layout::fit_height(3, None) + f32::from(chrome.top + chrome.bottom);
    let bounds = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(bounds.width), expected_w);
    assert_eq!(f32::from(bounds.height), expected_h);
}

#[gpui_kit::test]
fn remember_bounds_strips_csd_chrome_and_skips_tiled(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("kurrency-csd-bounds-{}", std::process::id()));
    let path = dir.join("settings.json");
    let (app, cx) = open_saving(
        cx,
        None,
        settings(&["USD", "EUR"], "100"),
        Some(path.clone()),
    );

    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    let (chrome_w, chrome_h) = cx.update(|window, _| {
        let c = super::super::window::window_chrome(window);
        (f32::from(c.left + c.right), f32::from(c.top + c.bottom))
    });
    cx.simulate_resize(size(px(420. + chrome_w), px(500. + chrome_h)));
    cx.update(|window, cx| app.update(cx, |app, cx| app.remember_bounds(window, cx)));

    let saved = settings::load(Some(&path), None)
        .window
        .expect("saved CSD window bounds");
    assert_eq!(saved.width, 420.);
    assert_eq!(saved.height, 500.);

    // Tiling must not overwrite the saved floating dimensions.
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::tiled(),
        },
    );
    cx.simulate_resize(size(px(960.), px(1080.)));
    cx.update(|window, cx| app.update(cx, |app, cx| app.remember_bounds(window, cx)));
    let after_tile = settings::load(Some(&path), None)
        .window
        .expect("kept floating bounds");
    assert_eq!(after_tile.width, 420.);
    assert_eq!(after_tile.height, 500.);

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn toast_and_long_amounts_stay_inside_csd_frame(cx: &mut TestAppContext) {
    let (app, cx) = open_with(
        cx,
        None,
        settings(
            &["USD", "EUR", "JPY", "GBP", "CNY", "CHF", "CAD", "AUD"],
            "1000000000000",
        ),
    );
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    let chrome = cx.update(|window, _| super::super::window::window_chrome(window));
    let outer = size(
        px(layout::metrics::WIDTH) + chrome.left + chrome.right,
        px(480.) + chrome.top + chrome.bottom,
    );
    cx.simulate_resize(outer);
    // Remove a row while the list still overflows 480px so the undo toast pins
    // to the bottom edge of the content area.
    cx.update(|window, cx| app.update(cx, |app, cx| app.remove_currency("AUD", window, cx)));
    settle(cx);

    let toast = cx.debug_bounds("toast").expect("undo toast on screen");
    assert!(
        toast.bottom() <= outer.height - chrome.bottom,
        "toast {toast:?} extends past inner bottom {:?}",
        outer.height - chrome.bottom
    );

    let eur = cx.debug_bounds("amount-EUR").unwrap();
    let chip = cx.debug_bounds("chip-EUR").unwrap();
    assert!(eur.right() <= chip.left(), "{eur:?} runs into {chip:?}");

    let anchor = cx.debug_bounds("amount-USD").unwrap();
    let card = cx.debug_bounds("anchor-amount").unwrap();
    assert!(
        anchor.right() <= card.right(),
        "{anchor:?} overflows {card:?}"
    );
}

#[gpui_kit::test]
fn freshness_click_with_drift_refreshes_without_moving_window(cx: &mut TestAppContext) {
    let requests = Arc::new(AtomicUsize::new(0));
    let (app, cx) = open_app(cx, Some(requests));
    let before = app.read_with(cx, |app, cx| app.rates.read(cx).refreshes());
    let at = cx
        .debug_bounds("freshness")
        .expect("freshness pill on screen")
        .center();
    let drift = point(at.x + px(2.), at.y);
    // On the test platform `TitleBar`'s `start_window_move` panics with
    // "not implemented", so a clean click with drift proves the pill did not
    // leak into window dragging and still dispatched RefreshRates.
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(drift, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(drift, MouseButton::Left, Modifiers::none());
    draw(cx);
    let after = app.read_with(cx, |app, cx| app.rates.read(cx).refreshes());
    assert!(after > before, "expected refresh count to increase");
}

#[gpui_kit::test]
fn scale_factor_change_refits_window(cx: &mut TestAppContext) {
    let (_app, cx) = open_with(cx, None, settings(&["USD", "EUR", "JPY"], "100"));
    // Simulate a mismatched height (e.g. before a delayed fractional scale arrives).
    cx.simulate_resize(size(px(layout::metrics::WIDTH), px(444.)));
    draw(cx);
    assert_eq!(
        f32::from(cx.update(|window, _| window.bounds().size.height)),
        444.
    );

    // Updating the window scale factor invalidates `FitKey` and re-fits height.
    cx.update(|window, _| window.set_scale_factor(1.25));
    draw(cx);
    assert_eq!(
        f32::from(cx.update(|window, _| window.bounds().size.height)),
        layout::fit_height(3, None)
    );
}

#[gpui_kit::test]
fn csd_input_region_clips_shadow_and_keeps_resize_band(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);
    // SSD: whole surface takes input.
    assert_eq!(
        cx.update(|window, _| super::super::window::csd_input_region(window)),
        None
    );

    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    let pad = cx.update(|window, _| window_paddings(window));
    // Apply the resized outer size (as the compositor does) so the follow-up
    // frame syncs the input region once fit_window has settled.
    let settled = cx.update(|window, _| window.bounds().size);
    cx.simulate_resize(settled);
    draw(cx);

    let region = cx.update(|window, _| super::super::window::csd_input_region(window));
    if pad.left > px(0.) {
        // Linux CSD (20px shadow, 4px resize band): 16px outer shadow passes through.
        let inset = pad.left - px(4.);
        assert_eq!(
            region,
            Some(Bounds::from_corners(
                point(inset, inset),
                point(settled.width - inset, settled.height - inset),
            ))
        );
        app.read_with(cx, |app, _| {
            assert_eq!(app.last_input_region, Some(region));
        });

        // Half-tiled left: only the untiled right edge trims its outer shadow.
        set_decorations(
            cx,
            Decorations::Client {
                tiling: Tiling {
                    top: true,
                    bottom: true,
                    left: true,
                    right: false,
                },
            },
        );
        draw(cx);
        let half = cx.update(|window, _| super::super::window::csd_input_region(window));
        assert_eq!(
            half,
            Some(Bounds::from_corners(
                point(px(0.), px(0.)),
                point(settled.width - inset, settled.height),
            ))
        );
    } else {
        assert_eq!(region, None);
    }

    // All-tiled or SSD resets the input region back to whole-surface (`None`).
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::tiled(),
        },
    );
    draw(cx);
    assert_eq!(
        cx.update(|window, _| super::super::window::csd_input_region(window)),
        None
    );
    app.read_with(cx, |app, _| {
        assert_eq!(app.last_input_region, Some(None));
    });
}

#[gpui_kit::test]
fn csd_window_corners_round_untiled_and_square_on_ssd_or_tiled(cx: &mut TestAppContext) {
    let (_app, cx) = open_app(cx, None);
    cx.update(|_, cx| ui::theme::init(cx));
    draw(cx);

    // SSD: corners stay square.
    assert_eq!(
        cx.update(|window, cx| window_corner_radii(window, cx)),
        Corners::all(px(0.))
    );

    // Untiled CSD: all four corners adopt the theme's 12px window radius.
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    assert_eq!(
        cx.update(|window, cx| window_corner_radii(window, cx)),
        Corners::all(px(12.))
    );

    // Tiled edges flatten their adjacent corners.
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling {
                top: true,
                left: true,
                bottom: false,
                right: false,
            },
        },
    );
    draw(cx);
    assert_eq!(
        cx.update(|window, cx| window_corner_radii(window, cx)),
        Corners {
            top_left: px(0.),
            top_right: px(0.),
            bottom_left: px(0.),
            bottom_right: px(12.),
        }
    );
}

#[gpui_kit::test]
fn detail_header_fits_at_min_width_under_csd(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);
    set_decorations(
        cx,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    draw(cx);
    let chrome = cx.update(|window, _| super::super::window::window_chrome(window));
    let outer = size(
        px(layout::metrics::MIN_WIDTH) + chrome.left + chrome.right,
        px(500.) + chrome.top + chrome.bottom,
    );
    cx.simulate_resize(outer);
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_detail("EUR", window, cx)));
    settle(cx);

    let flip = cx
        .debug_bounds("detail-flip")
        .expect("detail flip button on screen");
    assert!(
        flip.right() <= outer.width - chrome.right,
        "detail-flip {flip:?} overflows inner right edge {:?}",
        outer.width - chrome.right
    );
    if let Some(controls) = cx.debug_bounds("window-controls")
        && controls.size.width > px(0.)
    {
        assert!(
            flip.right() <= controls.left(),
            "detail-flip {flip:?} collides with window-controls {controls:?}"
        );
        assert!(
            controls.right() <= outer.width - chrome.right,
            "window-controls {controls:?} clipped past inner right edge {:?}",
            outer.width - chrome.right
        );
    }
}
