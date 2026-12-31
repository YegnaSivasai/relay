use super::{terminal_key_text, word_range};
use crate::terminal_core::{CellFlags, DisplayCell};
use gpui_kit::Keystroke;

#[test]
fn command_library_left_edge_anchors_the_right_edge() {
    use super::{Bounds, LibraryDrag, LibraryHandle, point, px, size};

    let initial = Bounds::new(point(px(50.), px(40.)), size(px(620.), px(400.)));
    let pane = size(px(1000.), px(600.));
    let drag = LibraryDrag::new(gpui_kit::EntityId::from(1), LibraryHandle::Left, initial);
    let resized = drag.adjusted(point(px(500.), px(0.)), pane);
    assert_eq!(resized.right(), initial.right());
    assert_eq!(resized.size.width, px(420.));
    assert_eq!(resized.size.height, initial.size.height);
}

fn cells(text: &str) -> Vec<DisplayCell> {
    text.chars()
        .map(|character| DisplayCell {
            character,
            foreground: 0,
            background: 0,
            flags: CellFlags::empty(),
            combining: ['\0'; 4],
        })
        .collect()
}

#[test]
fn selects_terminal_words_and_file_names() {
    let row = cells("  build [relay.exe]");
    assert_eq!(word_range(&row, row.len(), 4), Some((2, 6)));
    assert_eq!(word_range(&row, row.len(), 12), Some((9, 17)));
    assert_eq!(word_range(&row, row.len(), 8), Some((8, 8)));
    assert_eq!(word_range(&row, row.len(), 0), None);
}

#[test]
fn selects_across_soft_wraps_and_wide_cells() {
    let mut grid = cells("  語 路 徑 ");
    for column in [3, 5, 7] {
        grid[column].flags = CellFlags::WIDE_CHAR_SPACER;
    }
    assert_eq!(word_range(&grid, 4, 3), Some((2, 3)));
    grid[3].flags.insert(CellFlags::WRAPLINE);
    assert_eq!(word_range(&grid, 4, 3), Some((2, 7)));
}

#[test]
fn translates_terminal_keys_with_and_without_application_cursor_mode() {
    for (key, normal, application) in [
        ("enter", "\r", "\r"),
        ("backspace", "\x7f", "\x7f"),
        ("tab", "\t", "\t"),
        ("shift-tab", "\x1b[Z", "\x1b[Z"),
        ("escape", "\x1b", "\x1b"),
        ("up", "\x1b[A", "\x1bOA"),
        ("down", "\x1b[B", "\x1bOB"),
        ("right", "\x1b[C", "\x1bOC"),
        ("left", "\x1b[D", "\x1bOD"),
        ("ctrl-c", "\x03", "\x03"),
        ("q->界", "界", "界"),
    ] {
        let keystroke = Keystroke::parse(key).unwrap();
        assert_eq!(
            terminal_key_text(&keystroke, || false).as_deref(),
            Some(normal),
            "{key}"
        );
        assert_eq!(
            terminal_key_text(&keystroke, || true).as_deref(),
            Some(application),
            "{key}"
        );
    }
}

#[test]
fn leaves_platform_shortcuts_and_unmapped_keys_available_to_the_app() {
    for key in ["alt-x", "super-x", "ctrl-shift-c", "ctrl-1", "f8"] {
        let keystroke = Keystroke::parse(key).unwrap();
        assert_eq!(terminal_key_text(&keystroke, || false), None, "{key}");
    }
}

#[test]
fn tab_regression_terminal_canvas_only_has_warning_borders() {
    use gpui_kit::{Styled, rgb};
    for (production, disconnected, warning) in [
        (false, false, false),
        (false, true, true),
        (true, false, true),
        (true, true, true),
    ] {
        let mut pane = super::terminal_canvas(production, disconnected, rgb(0xff0000).into());
        let borders = &pane.style().border_widths;
        for edge in [borders.top, borders.bottom, borders.left, borders.right] {
            assert_eq!(edge.is_some(), warning);
        }
    }
}

#[test]
fn tab_regression_terminal_status_uses_exact_unicode_symbols() {
    assert_eq!(
        super::ssh_status("dev", "example.invalid"),
        "SSH \u{2022} dev@example.invalid"
    );
    assert_eq!(super::grid_dimensions(176, 45), "176 \u{00d7} 45");
    assert_eq!(super::CONNECTING_LABEL, "Connecting\u{2026}");
}

#[test]
fn tab_regression_connection_and_sftp_labels_keep_utf8_symbols() {
    let editor = include_str!("../../terminal/src/connections/editor.rs");
    let browser = include_str!("../../terminal/src/sftp/browser.rs");
    let transfers = include_str!("../../terminal/src/sftp/transfers.rs");
    for label in [
        "Choose key file\u{2026}",
        "\u{25be} Advanced",
        "\u{25b8} Advanced",
        " \u{2192} ",
    ] {
        assert!(editor.contains(label), "Missing connection label {label}");
    }
    assert!(browser.contains("Loading directory\u{2026}"));
    for label in ["Preparing transfer\u{2026}", " \u{00b7} "] {
        assert!(
            transfers.contains(label),
            "Missing SFTP transfer label {label}"
        );
    }
}

#[test]
fn terminal_web_links_follow_soft_wraps_and_preserve_queries() {
    let url = "https://example.org/login?next=%2Fhome&state=abc#/device";
    let mut row = cells(url);
    row[31].flags.insert(CellFlags::WRAPLINE);
    assert_eq!(super::web_link_at(&row, 32, 40).as_deref(), Some(url));
    row[31].flags.remove(CellFlags::WRAPLINE);
    assert_eq!(super::web_link_at(&row, 32, 40), None);
    assert_eq!(super::web_link_at(&cells("file:///tmp/foo"), 80, 2), None);
    assert_eq!(
        super::web_link_at(&cells("See https://example.org."), 80, 10).as_deref(),
        Some("https://example.org")
    );
}

#[test]
fn aws_browser_handoff_requires_a_complete_prompted_link() {
    let parse = |prompt: &str, url: &str| {
        let mut grid = cells(&format!("{prompt:<80}"));
        let mut link = cells(url);
        for row in link.as_chunks_mut::<80>().0 {
            row[79].flags.insert(CellFlags::WRAPLINE);
        }
        link.resize_with(link.len().next_multiple_of(80), || cells(" ")[0]);
        grid.extend(link);
        super::links::aws_browser_link(&grid, 80)
    };
    let cue = "If the browser does not open, open the following URL.";
    let device = "https://example.us-east-1.portal.amazonaws.com/#/device";
    assert_eq!(parse(cue, device).as_deref(), Some(device));
    let auth = "https://oidc.us-east-1.amazonaws.com/authorize?response_type=code&client_id=fixture&redirect_uri=http%3A%2F%2Flocalhost";
    assert_eq!(parse("Open the following URL:", auth), None);
    assert_eq!(
        parse("open the following URL:", auth).as_deref(),
        Some(auth)
    );
    assert_eq!(parse("Welcome", device), None);
    assert_eq!(parse(cue, &auth[..80]), None);
    assert_eq!(
        parse(
            cue,
            "https://oidc.example.amazonaws.com.invalid/authorize?x"
        ),
        None
    );
}

#[test]
fn terminal_queue_coalesces_only_adjacent_safe_events() {
    use super::{GridPoint, ScrollRequest, TerminalRequest, VecDeque, enqueue_request};
    let mut pending = VecDeque::new();
    for _ in 0..10_000 {
        enqueue_request(
            &mut pending,
            TerminalRequest::Scroll(ScrollRequest::Lines(1), None),
        );
    }
    assert_eq!(pending.len(), 1);
    assert!(matches!(
        pending.front(),
        Some(TerminalRequest::Scroll(ScrollRequest::Lines(10_000), None))
    ));
    enqueue_request(
        &mut pending,
        TerminalRequest::Scroll(ScrollRequest::Lines(-1), None),
    );
    assert_eq!(pending.len(), 2);
    let (reply, _) = async_channel::bounded(1);
    enqueue_request(&mut pending, TerminalRequest::Copy(false, reply));
    enqueue_request(
        &mut pending,
        TerminalRequest::Scroll(ScrollRequest::Offset(2), None),
    );
    enqueue_request(
        &mut pending,
        TerminalRequest::Scroll(ScrollRequest::Offset(5), None),
    );
    assert_eq!(pending.len(), 4);
    assert!(matches!(
        pending.get(2),
        Some(TerminalRequest::Copy(false, _))
    ));
    assert!(matches!(
        pending.back(),
        Some(TerminalRequest::Scroll(ScrollRequest::Offset(5), None))
    ));
    let first = GridPoint::new(
        alacritty_terminal::index::Line(0),
        alacritty_terminal::index::Column(1),
    );
    let last = GridPoint::new(
        alacritty_terminal::index::Line(0),
        alacritty_terminal::index::Column(2),
    );
    enqueue_request(&mut pending, TerminalRequest::Extend(first));
    enqueue_request(&mut pending, TerminalRequest::Extend(last));
    assert!(matches!(pending.back(), Some(TerminalRequest::Extend(point)) if *point == last));
    enqueue_request(
        &mut pending,
        TerminalRequest::Scroll(ScrollRequest::Lines(1), Some(last)),
    );
    enqueue_request(
        &mut pending,
        TerminalRequest::Scroll(ScrollRequest::Lines(1), Some(last)),
    );
    assert_eq!(pending.len(), 7);
}
