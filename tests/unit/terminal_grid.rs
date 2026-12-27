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
fn terminal_render_skips_empty_rows_and_default_padding() {
    let mut cells = [blank(); 80];
    assert!(row_content(&[], 0x123456, 0, None).is_none());
    assert!(row_content(&cells, 0x123456, 80, Some((0, 159))).is_none());
    cells[3].character = 'x';
    let (content, selected) = row_content(&cells, 0x123456, 80, Some((78, 160))).unwrap();
    assert_eq!(content.len(), 4);
    assert_eq!(selected, Some(0..=3));
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((84, 90))).unwrap().1,
        None
    );
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((0, 79))).unwrap().1,
        None
    );
    assert_eq!(
        row_content(&cells, 0x123456, 80, Some((83, 83))).unwrap().1,
        Some(3..=3)
    );
}

#[test]
fn terminal_render_preserves_decorated_spaces_and_combining_marks() {
    let mut cells = [blank(); 8];
    cells[5].background = 0x654321;
    let (content, _) = row_content(&cells, 0x123456, 0, None).unwrap();
    assert_eq!(content.len(), 6);
    assert!(!has_visible_text(content[5]));
    cells[6].flags = CellFlags::UNDERLINE;
    assert_eq!(row_content(&cells, 0x123456, 0, None).unwrap().0.len(), 7);
    assert!(has_visible_text(cells[6]));
    cells[7].combining[0] = '\u{301}';
    assert_eq!(row_content(&cells, 0x123456, 0, None).unwrap().0.len(), 8);
    assert!(has_visible_text(cells[7]));
}
