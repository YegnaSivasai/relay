use super::{CellFlags, DisplayCell, has_visible_text, row_content};

fn blank() -> DisplayCell {
    DisplayCell {
        character: ' ',
        foreground: 0xffffff,
        background: 0x123456,
        flags: CellFlags::empty(),
        combining: ['\0'; 4],
    }
}

#[test]
fn search_highlights_prompt_and_repeated_matches_without_changing_cells() {
    let mut cells = [blank(); 40];
    for (cell, ch) in cells
        .iter_mut()
        .zip("[root@localhost ~]# yum update -y YUM".chars())
    {
        cell.character = ch;
    }
    let mut hits = [0; 40];
    super::highlight_matches(
        &cells,
        &crate::terminal_core::SearchPattern::new("yum", Default::default()).unwrap(),
        &mut String::new(),
        &mut hits,
        Some(1),
    );
    let columns: Vec<_> = (0..hits.len()).filter(|&col| hits[col] != 0).collect();
    assert_eq!(&hits[20..23], &[super::MATCH; 3]);
    assert_eq!(&hits[34..37], &[super::CURRENT_MATCH; 3]);
    assert_eq!(columns, [20, 21, 22, 34, 35, 36]);
    assert_eq!(cells[20].background, 0x123456);
}

#[test]
fn search_maps_lowercase_expansions_combining_marks_and_wide_characters() {
    let mut cells = [blank(); 10];
    cells[0].character = 'İ';
    cells[1].character = '界';
    cells[1].flags = CellFlags::WIDE_CHAR;
    cells[2].flags = CellFlags::WIDE_CHAR_SPACER;
    cells[3].character = 'E';
    cells[3].combining[0] = '\u{301}';
    let mut hits = [0; 10];
    super::highlight_matches(
        &cells,
        &crate::terminal_core::SearchPattern::new("界e\u{301}", Default::default()).unwrap(),
        &mut String::new(),
        &mut hits,
        Some(0),
    );
    assert_eq!(hits, [0, 2, 2, 2, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn terminal_render_skips_empty_rows_and_default_padding() {
    let mut cells = [blank(); 80];
    assert!(row_content(&[], 0x123456, 0, None, &[]).is_none());
    assert!(row_content(&cells, 0x123456, 80, Some((0, 159)), &[]).is_none());
    cells[3].character = 'x';
    let (content, selected) = row_content(&cells, 0x123456, 80, Some((78, 160)), &[]).unwrap();
    assert_eq!(content.len(), 4);
    assert_eq!(selected, Some(0..=3));
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((84, 90)), &[])
            .unwrap()
            .1,
        None
    );
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((0, 79)), &[])
            .unwrap()
            .1,
        None
    );
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((83, 83)), &[])
            .unwrap()
            .1,
        Some(3..=3)
    );
}

#[test]
fn terminal_render_preserves_decorated_spaces_and_combining_marks() {
    let mut cells = [blank(); 8];
    cells[5].background = 0x654321;
    let (content, _) = row_content(&cells, 0x123456, 0, None, &[]).unwrap();
    assert_eq!(content.len(), 6);
    assert!(!has_visible_text(content[5]));
    cells[6].flags = CellFlags::UNDERLINE;
    assert_eq!(
        row_content(&cells, 0x123456, 0, None, &[]).unwrap().0.len(),
        7
    );
    assert!(has_visible_text(cells[6]));
    cells[7].combining[0] = '\u{301}';
    assert_eq!(
        row_content(&cells, 0x123456, 0, None, &[]).unwrap().0.len(),
        8
    );
    assert!(has_visible_text(cells[7]));
}

fn prompt_frame(prompt: &str) -> super::Frame {
    super::Frame {
        cells: vec![blank(); 80 * 6],
        viewport: Some(super::Viewport {
            revision: 1,
            content_revision: 1,
            columns: 80,
            rows: 6,
            cursor: Some((0, prompt.len(), super::CursorShape::Beam)),
            cursor_blinking: false,
            display_offset: 0,
            history_size: 0,
            ended: false,
            mode: crate::terminal_core::TermMode::empty(),
            background: 0x123456,
            cursor_color: 0xffffff,
            selection_color: None,
            selection: None,
        }),
        ..Default::default()
    }
}

#[test]
fn timestamps_cover_pasted_rows_and_skip_shell_output() {
    let prompt = "[test ~]$ ";
    let mut frame = prompt_frame(prompt);
    let write = |frame: &mut super::Frame, row: usize, line: &str| {
        for (cell, ch) in frame.cells[row * 80..].iter_mut().zip(line.chars()) {
            cell.character = ch;
        }
    };
    write(&mut frame, 0, prompt);
    frame.track_input("\x1b[200~echo a\recho b\recho $HOME\x1b[201~");
    write(&mut frame, 0, "[test ~]$ echo a");
    write(&mut frame, 1, "echo b");
    write(&mut frame, 2, "echo $HOME");
    frame.viewport.as_mut().unwrap().cursor = Some((2, 10, super::CursorShape::Beam));
    frame.track_input("\r");
    frame.resolve_command_time();
    assert!(frame.command_times.is_empty());
    write(&mut frame, 3, "output");
    frame.viewport.as_mut().unwrap().cursor = Some((4, 10, super::CursorShape::Beam));
    frame.resolve_command_time();
    assert_eq!(
        frame
            .command_times
            .iter()
            .map(|stamp| (stamp.line, stamp.continuation))
            .collect::<Vec<_>>(),
        [(0, false), (1, true), (2, true)]
    );
    write(&mut frame, 4, prompt);
    frame.track_input("one\rtwo\r");
    write(&mut frame, 4, "[test ~]$ one");
    write(&mut frame, 5, "[test ~]$ two");
    frame.viewport.as_mut().unwrap().cursor = Some((5, 13, super::CursorShape::Beam));
    frame.resolve_command_time();
    assert_eq!(frame.command_times.back().unwrap().line, 4);
    frame.cells.rotate_left(80);
    frame.viewport.as_mut().unwrap().history_size = 1;
    frame.resolve_command_time();
    assert_eq!(frame.command_times.back().unwrap().line, 5);
}

#[test]
fn powershell_timestamp_survives_delayed_echo_and_prompt_redraw() {
    let prompt = r"PS C:\Users\fixture> ";
    let mut frame = prompt_frame(prompt);
    for (cell, ch) in frame.cells.iter_mut().zip(prompt.chars()) {
        cell.character = ch;
    }
    frame.track_input("\r");
    frame.resolve_command_time();
    assert!(frame.command_times.is_empty());
    frame.cells[prompt.len()].character = 'l';
    frame.cells[prompt.len() + 1].character = 's';
    frame.viewport.as_mut().unwrap().cursor = Some((1, 0, super::CursorShape::Beam));
    frame.resolve_command_time();
    assert_eq!(frame.command_times.len(), 1);
    assert_eq!(frame.command_times[0].line, 0);
    assert_eq!(frame.command_times[0].label.len(), 8);
}

#[test]
fn terminal_grid_size_uses_padded_paint_bounds() {
    use gpui_kit::{Bounds, point, px, size};

    let mut typography = super::TerminalTypography {
        cell: size(px(8.), px(16.)),
        ..Default::default()
    };
    typography.layout.padding = 4;
    let outer = Bounds::new(point(px(20.), px(30.)), size(px(94.), px(74.)));
    let inner = super::grid_bounds(outer, typography);
    assert_eq!(inner.origin, point(px(27.), px(35.)));
    assert_eq!(inner.size, size(px(80.), px(64.)));
    let dimensions = super::grid_size(outer, typography);
    assert_eq!((dimensions.columns, dimensions.rows), (10, 4));

    let tiny = Bounds::new(outer.origin, size(px(4.), px(2.)));
    let dimensions = super::grid_size(tiny, typography);
    assert_eq!((dimensions.columns, dimensions.rows), (2, 1));

    let large = Bounds::new(outer.origin, size(px(8000.), px(8000.)));
    let dimensions = super::grid_size(large, typography);
    assert_eq!((dimensions.columns, dimensions.rows), (500, 300));
}

#[test]
fn terminal_timestamp_fingerprint_ignores_resize_padding() {
    let mut row = [blank(); 24];
    for (cell, character) in row.iter_mut().zip("> echo fixture".chars()) {
        cell.character = character;
    }
    let fingerprint = super::command_fingerprint(&row);
    assert_eq!(super::command_fingerprint(&row[..16]), fingerprint);
    row[5].character = 'x';
    assert_ne!(super::command_fingerprint(&row[..16]), fingerprint);
}

#[test]
fn timestamp_projection_limits_scrolling_to_visible_rows() {
    use super::{CommandTime, visible_command_times};
    let mut stamps: std::collections::VecDeque<_> = (0..512)
        .map(|line| CommandTime {
            continuation: false,
            line: line * 3,
            fingerprint: 0,
            label: "00:00:00".into(),
        })
        .collect();
    // Exercise a wrapped deque as well as exact viewport boundaries.
    for _ in 0..10 {
        stamps.pop_front();
        let line = stamps.back().unwrap().line + 3;
        stamps.push_back(CommandTime {
            continuation: false,
            line,
            fingerprint: 0,
            label: "00:00:00".into(),
        });
    }
    let visible: Vec<_> = visible_command_times(&stamps, 120, 9)
        .rev()
        .map(|stamp| stamp.line)
        .collect();
    assert_eq!(visible, [126, 123, 120]);
    assert_eq!(visible_command_times(&stamps, 0, 20).count(), 0);
    assert_eq!(visible_command_times(&stamps, 2000, 20).count(), 0);
}
