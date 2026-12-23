//! The list: promoting, reordering (drag and Alt+arrows), keyboard focus,
//! removing, fitting the window, and the motion states.

use super::*;
use crate::ui::motion::Roll;

#[gpui_kit::test]
fn rows_promote_into_the_anchor(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);

    // Clicking a row swaps it with the anchor, keeping the equivalence.
    click(cx, "row-JPY");
    assert_eq!(codes(&app, cx), ["JPY", "EUR", "USD"]);
    assert_eq!(amount(&app, cx), Some(d("15000")));
    assert_eq!(values(&app, cx), ["90.00", "100.00"]);

    // The amount is rounded to the new anchor's minor units.
    cx.update(|window, cx| app.update(cx, |app, cx| app.set_amount(d("1234"), window, cx)));
    click(cx, "row-EUR");
    assert_eq!(codes(&app, cx), ["EUR", "JPY", "USD"]);
    assert_eq!(amount(&app, cx), Some(d("7.4")));

    // ⇅ swaps with the first row.
    cx.dispatch_action(SwapAnchor);
    assert_eq!(codes(&app, cx), ["JPY", "EUR", "USD"]);
    assert_eq!(amount(&app, cx), Some(d("1233")));

    // The change chip opens the history page instead of promoting.
    click(cx, "chip-USD");
    assert_eq!(codes(&app, cx), ["JPY", "EUR", "USD"]);
    let view = detail(&app, cx).expect("the chip opens the detail page");
    view.read_with(cx, |view, _| assert_eq!(view.pair(), ("JPY", "USD")));
}

fn drag_slot(app: &Entity<KurrencyApp>, cx: &mut VisualTestContext) -> Option<usize> {
    app.read_with(cx, |app, _| app.drag.as_ref().map(|d| d.slot))
}

/// Presses a row's grip and moves the pointer `dy` px, past the drag
/// threshold. Returns where the pointer is.
fn start_drag(
    cx: &mut VisualTestContext,
    grip: &'static str,
    dy: f32,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    let at = cx
        .debug_bounds(grip)
        .unwrap_or_else(|| panic!("{grip} is not on screen"))
        .center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    let to = at + gpui_kit::point(px(0.), px(dy));
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    draw(cx);
    to
}

fn drag_to(cx: &mut VisualTestContext, to: gpui_kit::Point<gpui_kit::Pixels>) {
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    draw(cx);
}

#[gpui_kit::test]
fn rows_reorder_by_dragging(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("kurrency-app-drag-{}", std::process::id()));
    let path = dir.join("settings.json");
    let (app, cx) = open_saving(
        cx,
        None,
        settings(&["USD", "EUR", "JPY", "GBP"], "100"),
        Some(path.clone()),
    );
    settle(cx);
    let row = layout::metrics::ROW;

    // Lifting GBP: its slot opens where it was.
    let at = start_drag(cx, "grip-GBP", -6.);
    assert_eq!(drag_slot(&app, cx), Some(2));
    app.read_with(cx, |app, _| assert!(app.hovered.is_none()));
    // Up two rows, the others move apart around slot 0.
    drag_to(cx, at - gpui_kit::point(px(0.), px(row)));
    assert_eq!(drag_slot(&app, cx), Some(1));
    let top = at - gpui_kit::point(px(0.), px(2. * row + 20.));
    drag_to(cx, top);
    assert_eq!(drag_slot(&app, cx), Some(0));
    app.read_with(cx, |app, _| {
        assert_eq!(app.drag.as_ref().unwrap().previous, Some(1));
    });
    // Far past the ends it stays in the list.
    drag_to(cx, top - gpui_kit::point(px(0.), px(400.)));
    assert_eq!(drag_slot(&app, cx), Some(0));
    drag_to(cx, top);

    // Letting go moves it there, without promoting it or opening history.
    cx.simulate_mouse_up(top, MouseButton::Left, Modifiers::none());
    draw(cx);
    assert_eq!(codes(&app, cx), ["USD", "GBP", "EUR", "JPY"]);
    assert_eq!(amount(&app, cx), Some(d("100")));
    assert!(detail(&app, cx).is_none());
    app.read_with(cx, |app, _| assert!(app.drag.is_none()));
    let saved = settings::load(Some(&path), None);
    assert_eq!(saved.currencies, ["USD", "GBP", "EUR", "JPY"]);
    settle(cx);

    // A drag let go over a change chip neither opens history nor
    // promotes: EUR goes back to its own slot.
    let at = start_drag(cx, "grip-EUR", 4.);
    assert_eq!(drag_slot(&app, cx), Some(1));
    let chip = cx.debug_bounds("chip-JPY").expect("JPY's chip").center();
    drag_to(cx, gpui_kit::point(chip.x, at.y + px(4.)));
    cx.simulate_mouse_up(
        gpui_kit::point(chip.x, at.y + px(4.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    draw(cx);
    assert_eq!(codes(&app, cx), ["USD", "GBP", "EUR", "JPY"]);
    assert!(detail(&app, cx).is_none());
    settle(cx);

    // A plain click on the grip (the flag) still promotes.
    click(cx, "grip-JPY");
    assert_eq!(codes(&app, cx), ["JPY", "GBP", "EUR", "USD"]);

    // The drop was one undo step.
    cx.dispatch_action(UndoChange);
    assert_eq!(codes(&app, cx), ["USD", "GBP", "EUR", "JPY"]);
    cx.dispatch_action(UndoChange);
    assert_eq!(codes(&app, cx), ["USD", "EUR", "JPY", "GBP"]);
    cx.dispatch_action(RedoChange);
    assert_eq!(codes(&app, cx), ["USD", "GBP", "EUR", "JPY"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn alt_arrows_move_the_focused_row(cx: &mut TestAppContext) {
    let (app, cx) = open_with(cx, None, settings(&["USD", "EUR", "JPY", "GBP"], "100"));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(focused_row(&app, cx).as_deref(), Some("EUR"));

    cx.simulate_keystrokes("alt-down");
    draw(cx);
    assert_eq!(codes(&app, cx), ["USD", "JPY", "EUR", "GBP"]);
    assert_eq!(focused_row(&app, cx).as_deref(), Some("EUR"));
    cx.simulate_keystrokes("alt-down alt-down");
    draw(cx);
    assert_eq!(
        codes(&app, cx),
        ["USD", "JPY", "GBP", "EUR"],
        "stops at the end"
    );
    cx.simulate_keystrokes("alt-up alt-up alt-up alt-up");
    draw(cx);
    assert_eq!(
        codes(&app, cx),
        ["USD", "EUR", "JPY", "GBP"],
        "never into the anchor"
    );
    assert_eq!(focused_row(&app, cx).as_deref(), Some("EUR"));
    assert_eq!(amount(&app, cx), Some(d("100")));

    // Each move is one undo step.
    cx.dispatch_action(UndoChange);
    assert_eq!(codes(&app, cx), ["USD", "JPY", "EUR", "GBP"]);
}

#[gpui_kit::test]
fn keyboard_moves_between_rows(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);

    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(focused_row(&app, cx).as_deref(), Some("EUR"));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(focused_row(&app, cx).as_deref(), Some("JPY"));

    // Ctrl+C copies the focused row's raw number.
    cx.simulate_keystrokes(&keys("ctrl-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("15000"));
    cx.simulate_keystrokes(&keys("ctrl-shift-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("15,000 JPY"));

    // Enter promotes it; focus stays on the slot (now USD).
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(codes(&app, cx), ["JPY", "EUR", "USD"]);
    assert_eq!(focused_row(&app, cx).as_deref(), Some("USD"));

    // ↑ from the first row reaches the anchor input.
    cx.simulate_keystrokes("up up");
    draw(cx);
    assert!(anchor_focused(&app, cx));
    assert_eq!(input_text(&app, cx), "15000");
}

#[gpui_kit::test]
fn removing_the_anchor_and_fitting_the_window(cx: &mut TestAppContext) {
    let (app, cx) = open_with(cx, None, settings(&["USD", "EUR"], "10"));
    let height =
        |cx: &mut VisualTestContext| cx.update(|window, _| f32::from(window.bounds().size.height));
    assert_eq!(height(cx), layout::fit_height(2, None));

    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            for code in ["JPY", "GBP", "CNY", "CHF"] {
                app.add_currency(code, window, cx);
            }
        });
    });
    draw(cx);
    assert_eq!(height(cx), layout::fit_height(6, None));
    assert!(height(cx) > layout::metrics::MIN_HEIGHT);

    // Removing the anchor makes the next row the anchor, same value.
    cx.update(|window, cx| app.update(cx, |app, cx| app.remove_currency("USD", window, cx)));
    draw(cx);
    assert_eq!(codes(&app, cx)[0], "EUR");
    assert_eq!(amount(&app, cx), Some(d("9")));
    assert_eq!(height(cx), layout::fit_height(5, None));
}

#[gpui_kit::test]
fn motion_states_play_once(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);

    // Adding grows the row; removing leaves a collapsing ghost.
    cx.update(|window, cx| app.update(cx, |app, cx| app.add_currency("CNY", window, cx)));
    app.read_with(cx, |app, _| {
        assert!(app.motion.entering.contains_key("CNY"));
    });
    cx.update(|window, cx| app.update(cx, |app, cx| app.remove_currency("EUR", window, cx)));
    app.read_with(cx, |app, _| {
        assert_eq!(app.motion.leaving.len(), 1);
        assert_eq!(app.motion.leaving[0].ix, 1);
    });
    // Promoting swaps; copying flashes a check instead of a toast.
    click(cx, "row-JPY");
    app.read_with(cx, |app, _| {
        let swap = app.motion.swap.as_ref().expect("a swap");
        assert_eq!(
            (swap.promoted.as_str(), swap.demoted.as_str()),
            ("JPY", "USD")
        );
    });
    cx.simulate_keystrokes(&keys("ctrl-c"));
    app.read_with(cx, |app, _| {
        assert_eq!(
            app.motion.copied.as_ref().map(|c| c.0.as_str()),
            Some("USD")
        );
    });
    settle(cx);
    app.read_with(cx, |app, _| {
        assert!(app.motion.entering.is_empty());
        assert!(app.motion.leaving.is_empty());
        assert!(app.motion.swap.is_none());
        assert!(app.motion.copied.is_none());
    });

    // Reduced motion leaves no transient states behind.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.update(|window, cx| app.update(cx, |app, cx| app.remove_currency("CNY", window, cx)));
    app.read_with(cx, |app, _| assert!(app.motion.leaving.is_empty()));
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_detail("USD", window, cx);
            app.close_page(window, cx);
        });
    });
    app.read_with(cx, |app, _| assert!(app.closing.is_none()));
}

#[gpui_kit::test]
fn long_amounts_shrink_to_fit(cx: &mut TestAppContext) {
    // USD 1e12 is ¥150,000,000,000,000 and €900,000,000,000.00: at their
    // full size both would run under the chip, and the anchor past the card.
    let (_app, cx) = open_with(cx, None, settings(&["USD", "EUR", "JPY"], "1000000000000"));
    cx.simulate_resize(gpui_kit::size(px(layout::metrics::WIDTH), px(700.)));
    settle(cx);
    for (amount, chip) in [("amount-EUR", "chip-EUR"), ("amount-JPY", "chip-JPY")] {
        let amount = cx.debug_bounds(amount).unwrap();
        let chip = cx.debug_bounds(chip).unwrap();
        assert!(
            amount.right() <= chip.left(),
            "{amount:?} runs into {chip:?}"
        );
    }
    let anchor = cx.debug_bounds("amount-USD").unwrap();
    let card = cx.debug_bounds("anchor-amount").unwrap();
    assert!(
        anchor.right() <= card.right(),
        "{anchor:?} overflows {card:?}"
    );
}

#[gpui_kit::test]
fn resize_burst_debounces_into_one_saved_frame(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("kurrency-app-resize-{}", std::process::id()));
    let path = dir.join("settings.json");
    let (app, cx) = open_saving(
        cx,
        None,
        settings(&["USD", "EUR"], "100"),
        Some(path.clone()),
    );
    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let sub = cx.observe_window_bounds(window, KurrencyApp::window_moved);
            app._subscriptions.push(sub);
        });
    });
    settle(cx);

    // Dragging the edge continuously resets the deadline without spawning new
    // tasks or writing to disk mid-drag.
    for step in 0..10 {
        let width = 360. + step as f32 * 12.;
        cx.simulate_resize(gpui_kit::size(px(width), px(440.)));
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert!(
            settings::load(Some(&path), None).window.is_none(),
            "wrote settings mid-resize at step {step}"
        );
    }
    app.read_with(cx, |app, _| assert!(app._save_bounds.is_some()));

    // Half a second after the last resize, the final width is persisted once.
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    app.read_with(cx, |app, _| assert!(app._save_bounds.is_none()));
    let saved = settings::load(Some(&path), None)
        .window
        .expect("saved window bounds");
    assert_eq!(saved.width, 360. + 9. * 12.);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn amounts_keep_their_place_when_a_roll_starts_and_ends(cx: &mut TestAppContext) {
    // At rest an amount is drawn by one element (ui/digits.rs), mid-roll by one
    // element per character: both must lay the characters out alike.
    let (app, cx) = open_app(cx, None);
    settle(cx);
    let bounds = |cx: &mut VisualTestContext| {
        ["amount-USD", "amount-EUR", "amount-JPY"].map(|amount| cx.debug_bounds(amount).unwrap())
    };
    let rolling = |app: &Entity<KurrencyApp>, cx: &mut VisualTestContext| {
        app.read_with(cx, |app, _| {
            ["anchor", "EUR", "JPY"].map(|key| app.motion.roll(key).is_some_and(Roll::rolling))
        })
    };

    cx.update(|window, cx| app.update(cx, |app, cx| app.set_amount(d("123"), window, cx)));
    draw(cx);
    assert_eq!(rolling(&app, cx), [true; 3]);
    let mid_roll = bounds(cx);
    settle(cx);
    assert_eq!(rolling(&app, cx), [false; 3]);
    assert_eq!(bounds(cx), mid_roll);
}

#[gpui_kit::test]
fn ctrl_c_copies_without_a_focused_row(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);
    // Nothing focused or pointed at: the first row.
    cx.simulate_keystrokes(&keys("ctrl-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("90"));
    // The row under the mouse.
    let row = cx.debug_bounds("row-JPY").unwrap().center();
    cx.simulate_mouse_move(row, None, Modifiers::none());
    cx.simulate_keystrokes(&keys("ctrl-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("15000"));

    // In the amount input, the input's own copy.
    click(cx, "anchor-amount");
    cx.simulate_keystrokes(&keys("ctrl-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("100"));
    cx.simulate_keystrokes("escape");
    draw(cx);

    // Not behind a page.
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_settings_page(window, cx)));
    draw(cx);
    cx.simulate_keystrokes(&keys("ctrl-shift-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("100"));
}

#[gpui_kit::test]
fn delete_removes_the_focused_row(cx: &mut TestAppContext) {
    let (app, cx) = open_app(cx, None);
    // Nothing focused: nothing to remove.
    cx.simulate_keystrokes("delete");
    assert_eq!(codes(&app, cx), ["USD", "EUR", "JPY"]);

    cx.simulate_keystrokes("down");
    draw(cx);
    cx.simulate_keystrokes("delete");
    draw(cx);
    assert_eq!(codes(&app, cx), ["USD", "JPY"]);
    assert_eq!(toast(&app, cx).as_deref(), Some("EUR removed"));
    // The focus stays in the list until it is empty.
    assert_eq!(focused_row(&app, cx).as_deref(), Some("JPY"));
    cx.simulate_keystrokes("backspace");
    draw(cx);
    assert_eq!(codes(&app, cx), ["USD"]);
    cx.simulate_keystrokes("backspace delete");
    assert_eq!(codes(&app, cx), ["USD"]);
    cx.simulate_keystrokes(&keys("ctrl-z ctrl-z"));
    assert_eq!(codes(&app, cx), ["USD", "EUR", "JPY"]);
}

/// An amount worth less than a cent of the other currency shows its first
/// digits, and survives being made the anchor and back.
#[gpui_kit::test]
fn tiny_amounts_keep_their_value(cx: &mut TestAppContext) {
    let (app, cx) = open_with(cx, None, settings(&["JPY", "USD", "EUR"], "0.5"));
    let shown = |code: &str, cx: &mut VisualTestContext| {
        app.read_with(cx, |app, cx| {
            app.fmt.amount(code, app.value_of(code, cx).unwrap())
        })
    };
    assert_eq!(shown("USD", cx), "0.0033");
    cx.simulate_keystrokes(&keys("ctrl-c"));
    assert_eq!(clipboard(cx).as_deref(), Some("0.0033"));

    click(cx, "row-USD");
    assert_eq!(shown("USD", cx), "0.0033");
    assert_eq!(shown("JPY", cx), "0.5");
    // Editing starts from what is shown and commits it unchanged.
    click(cx, "anchor-amount");
    assert_eq!(input_text(&app, cx), "0.0033");
    cx.simulate_keystrokes("enter escape");
    draw(cx);
    click(cx, "row-JPY");
    assert_eq!(shown("JPY", cx), "0.5");
}
