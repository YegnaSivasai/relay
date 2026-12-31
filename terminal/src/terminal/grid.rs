use crate::terminal_core::{CellFlags, CursorShape, DisplayCell, SearchPattern, Session, Viewport};
use crate::terminal_font::TerminalTypography;
use crate::terminal_view::TerminalView;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use std::{cell::RefCell, rc::Rc, sync::Arc};

const HORIZONTAL_GUTTER: Pixels = px(3.);
const VERTICAL_GUTTER: Pixels = px(1.);

fn grid_bounds(bounds: Bounds<Pixels>, typography: TerminalTypography) -> Bounds<Pixels> {
    let padding = px(f32::from(typography.layout.padding));
    let x = (HORIZONTAL_GUTTER + padding).min(bounds.size.width / 2.);
    let y = (VERTICAL_GUTTER + padding).min(bounds.size.height / 2.);
    Bounds::new(
        point(bounds.origin.x + x, bounds.origin.y + y),
        size(bounds.size.width - x * 2., bounds.size.height - y * 2.),
    )
}
pub(crate) fn grid_size(
    bounds: Bounds<Pixels>,
    typography: TerminalTypography,
) -> crate::terminal_core::Size {
    cells_that_fit(grid_bounds(bounds, typography).size, typography.cell)
}

fn cells_that_fit(bounds: Size<Pixels>, cell: Size<Pixels>) -> crate::terminal_core::Size {
    crate::terminal_core::Size {
        columns: ((bounds.width / cell.width) as u16).clamp(2, 500),
        rows: ((bounds.height / cell.height) as u16).clamp(1, 300),
    }
}

#[path = "../../../tests/smoke/terminal.rs"]
pub(crate) mod terminal_smoke;

pub const SMOKE_MARKER: &str = "__RELAY_GPUI_SMOKE__";

#[derive(Default)]
pub struct Frame {
    pub typography: TerminalTypography,
    pub viewport: Option<Viewport>,
    pub cells: Vec<DisplayCell>,
    pub(super) search_hits: Vec<u8>,
    pub bounds: Option<Bounds<Pixels>>,
    pub(super) copied_command: Option<(usize, std::time::Instant)>,
    copy_targets: Vec<(Bounds<Pixels>, usize)>,
    paint_text: String,
    command_times: std::collections::VecDeque<CommandTime>,
    pending_command: Option<CommandSubmission>,
    paste: Option<(usize, Vec<u64>)>,
    resizing: bool,
    requested_size: Option<(u16, u16)>,
    smoke_reported: bool,
}

impl Frame {
    pub(super) fn highlight_search(
        &mut self,
        pattern: Option<&SearchPattern>,
        current: Option<(usize, usize)>,
    ) {
        self.search_hits.clear();
        let Some(view) = self.viewport else { return };
        let Some(pattern) = pattern else { return };
        self.search_hits.resize(self.cells.len(), 0);
        let mut line = String::with_capacity(view.columns);
        for (row, (cells, hits)) in self
            .cells
            .chunks_exact(view.columns)
            .zip(self.search_hits.chunks_exact_mut(view.columns))
            .enumerate()
        {
            let active = current
                .filter(|&(line, _)| line == row)
                .map(|(_, index)| index);
            highlight_matches(cells, pattern, &mut line, hits, active);
        }
    }

    pub fn new(typography: TerminalTypography) -> Self {
        Self {
            typography,
            ..Self::default()
        }
    }

    pub(crate) fn resize_in_flight(&self) -> bool {
        self.resizing
    }

    pub fn has_blinking_cursor(&self) -> bool {
        self.viewport
            .is_some_and(|view| view.cursor.is_some() && view.cursor_blinking && !view.ended)
    }
}

// Map search UTF-8 byte ranges back
// to grid columns, including combining marks and both halves of a wide glyph.
const MATCH: u8 = 1;
const CURRENT_MATCH: u8 = 2;

fn highlight_matches(
    cells: &[DisplayCell],
    pattern: &SearchPattern,
    line: &mut String,
    hits: &mut [u8],
    current: Option<usize>,
) {
    let marker = |index| {
        if current == Some(index) {
            CURRENT_MATCH
        } else {
            MATCH
        }
    };
    line.clear();
    for cell in cells {
        cell.append_text(line);
    }
    let text = if pattern.search_padding {
        line.as_str()
    } else {
        line.trim_end_matches(' ')
    };
    if line.is_ascii() && line.len() == cells.len() {
        for (index, range) in pattern.matches(text).enumerate() {
            hits[range].fill(marker(index));
        }
        return;
    }
    let mut spans = pattern.matches(text).enumerate().peekable();
    let mut offset = 0;
    for (column, cell) in cells.iter().enumerate() {
        if cell.is_spacer() {
            continue;
        }
        while spans.peek().is_some_and(|(_, span)| span.end <= offset) {
            spans.next();
        }
        let Some((index, span)) = spans.peek() else {
            break;
        };
        offset += std::iter::once(cell.character)
            .chain(cell.combining.into_iter().take_while(|mark| *mark != '\0'))
            .map(char::len_utf8)
            .sum::<usize>();
        if span.start < offset {
            hits[column] = marker(*index);
            if cell.flags.contains(CellFlags::WIDE_CHAR) && column + 1 < hits.len() {
                hits[column + 1] = marker(*index);
            }
        }
    }
}

struct CommandSubmission {
    line: usize,
    columns: usize,
    prompt_end: usize,
    prompt_hash: u64,
    remaining: usize,
    pasted_lines: Vec<u64>,
    submitted: std::time::Instant,
    time: String,
}

struct CommandTime {
    line: usize,
    continuation: bool,
    fingerprint: u64,
    label: SharedString,
}

fn visible_command_times(
    stamps: &std::collections::VecDeque<CommandTime>,
    top: usize,
    rows: usize,
) -> impl DoubleEndedIterator<Item = &CommandTime> {
    let first = stamps.partition_point(|stamp| stamp.line < top);
    let end = stamps.partition_point(|stamp| stamp.line < top.saturating_add(rows));
    stamps.range(first..end)
}

fn line_fingerprint(cells: &[DisplayCell]) -> u64 {
    text_fingerprint(cells.iter().map(|cell| cell.character))
}

fn text_fingerprint(chars: impl Iterator<Item = char>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for ch in chars {
        ch.hash(&mut hash);
    }
    hash.finish()
}

// Empty cells on the right change when a pane resizes, even if the command stays put.
fn command_fingerprint(cells: &[DisplayCell]) -> u64 {
    let end = cells
        .iter()
        .rposition(|cell| cell.character != ' ')
        .map_or(0, |index| index + 1);
    line_fingerprint(&cells[..end])
}

impl Frame {
    pub(super) fn output_at(
        &self,
        position: Point<Pixels>,
    ) -> Option<(usize, Option<usize>, bool)> {
        let (_, line) = self
            .copy_targets
            .iter()
            .find(|(bounds, _)| bounds.contains(&position))?;
        let next = self.command_times.iter().find(|stamp| stamp.line > *line);
        let stamp = self
            .command_times
            .iter()
            .find(|stamp| stamp.line == *line)?;
        Some((*line, next.map(|stamp| stamp.line), stamp.continuation))
    }

    // Bracketed paste can echo several input rows under a single shell prompt.
    // Keep only fingerprints until Enter so unrelated output never becomes a copy target.
    pub(super) fn track_input(&mut self, text: &str) {
        if let Some(paste) = text
            .strip_prefix("\x1b[200~")
            .and_then(|s| s.strip_suffix("\x1b[201~"))
        {
            let Some(view) = self.viewport else { return };
            let Some((row, _, _)) = view.cursor else {
                return;
            };
            let lines = paste
                .split('\r')
                .skip(1)
                .take(511)
                .map(|line| text_fingerprint(line.trim_end_matches(' ').chars()))
                .collect();
            self.paste = Some((view.history_size + row, lines));
        } else if text.contains('\r') {
            self.command_enter(text.matches('\r').count());
        } else if text == "\x03" || text == "\x15" {
            self.paste = None;
        }
    }

    fn command_enter(&mut self, submissions: usize) {
        let paste = self.paste.take();
        let Some(view) = self.viewport else { return };
        if view.display_offset != 0
            || view
                .mode
                .contains(crate::terminal_core::TermMode::ALT_SCREEN)
        {
            return;
        }
        let Some((row, col, _)) = view.cursor else {
            return;
        };
        let (line, pasted_lines) = paste.unwrap_or_else(|| (view.history_size + row, Vec::new()));
        let Some(row) = line.checked_sub(view.history_size) else {
            return;
        };
        let start = row * view.columns;
        if row >= view.rows {
            return;
        }
        let width = if pasted_lines.is_empty() {
            col
        } else {
            view.columns
        };
        let cells = &self.cells[start..start + width];
        let Some(prompt) = cells
            .iter()
            .position(|cell| matches!(cell.character, '$' | '#' | '>' | '%' | '❯'))
        else {
            return;
        };
        let prompt_end = prompt + 1;
        let prompt_hash = line_fingerprint(&cells[..prompt_end]);
        if let Some(pending) = &mut self.pending_command
            && pending.prompt_hash == prompt_hash
            && pending.columns == view.columns
            && pending.line <= view.history_size + row
            && pending.submitted.elapsed() < std::time::Duration::from_secs(30)
        {
            pending.remaining = pending.remaining.saturating_add(submissions);
            return;
        }
        self.pending_command = Some(CommandSubmission {
            line: view.history_size + row,
            columns: view.columns,
            prompt_end,
            prompt_hash,
            remaining: submissions,
            pasted_lines,
            submitted: std::time::Instant::now(),
            time: crate::command_history::local_timestamp(),
        });
    }

    pub(super) fn resolve_command_time(&mut self) {
        let Some(mut pending) = self.pending_command.take() else {
            return;
        };
        let Some(view) = self.viewport else { return };
        if pending.columns != view.columns
            || view.display_offset != 0
            || view
                .mode
                .contains(crate::terminal_core::TermMode::ALT_SCREEN)
            || pending.submitted.elapsed() > std::time::Duration::from_secs(30)
        {
            return;
        }
        let Some((cursor, _, _)) = view.cursor else {
            self.pending_command = Some(pending);
            return;
        };
        let first = pending.line.saturating_sub(view.history_size);
        if cursor < first {
            return;
        }
        // The cursor may still be editing the last line of a bracketed paste.
        if cursor <= first + pending.pasted_lines.len() {
            self.pending_command = Some(pending);
            return;
        }
        for row in first..cursor {
            let start = row * view.columns;
            let cells = &self.cells[start..start + view.columns];
            if line_fingerprint(&cells[..pending.prompt_end]) != pending.prompt_hash {
                continue;
            }
            if cells[pending.prompt_end..]
                .iter()
                .any(|cell| cell.character != ' ')
            {
                self.mark_command_at(row, pending.time.clone(), false);
                for index in 0..pending.pasted_lines.len() {
                    let continuation = row + index + 1;
                    if continuation >= cursor {
                        break;
                    }
                    let start = continuation * view.columns;
                    let cells = &self.cells[start..start + view.columns];
                    if command_fingerprint(cells) != pending.pasted_lines[index] {
                        break;
                    }
                    if cells.iter().any(|cell| cell.character != ' ') {
                        self.mark_command_at(continuation, pending.time.clone(), true);
                    }
                }
            }
            pending.remaining -= 1;
            if pending.remaining == 0 {
                return;
            }
        }
        pending.line = view.history_size + cursor;
        self.pending_command = Some(pending);
    }

    pub(super) fn mark_command(&mut self, row: usize) {
        // A pending echo already carries the time captured on Enter.
        if self.pending_command.is_none() {
            self.mark_command_at(row, crate::command_history::local_timestamp(), false);
        }
    }

    fn mark_command_at(&mut self, row: usize, timestamp: String, continuation: bool) {
        let Some(view) = self.viewport else { return };
        let line = view.history_size + row;
        let cells = &self.cells[row * view.columns..(row + 1) * view.columns];
        let fingerprint = command_fingerprint(cells);
        while self
            .command_times
            .back()
            .is_some_and(|entry| entry.line >= line)
        {
            self.command_times.pop_back();
        }
        if self.command_times.len() >= 512 {
            self.command_times.pop_front();
        }
        self.command_times.push_back(CommandTime {
            line,
            continuation,
            fingerprint,
            label: timestamp[11..].to_owned().into(),
        });
    }
}

pub struct TerminalOverlay {
    pub terminal: WeakEntity<TerminalView>,
    pub session: Arc<Session>,
    pub frame: Rc<RefCell<Frame>>,
    pub cursor_visible: bool,
    pub suggestion: Option<SharedString>,
    #[cfg(all(test, windows))]
    pub grid: EntityId,
}

impl Element for TerminalOverlay {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut frame = self.frame.borrow_mut();
        let bounds = grid_bounds(bounds, frame.typography);
        let size = cells_that_fit(bounds.size, frame.typography.cell);
        frame.bounds = Some(bounds);
        let desired = (size.columns, size.rows);
        if !frame.resizing
            && frame.requested_size != Some(desired)
            && frame.viewport.is_some_and(|view| {
                !view.ended
                    && (view.columns, view.rows) != (usize::from(desired.0), usize::from(desired.1))
            })
        {
            frame.resizing = true;
            frame.requested_size = Some(desired);
            let frame = self.frame.clone();
            let session = Arc::downgrade(&self.session);
            let terminal = self.terminal.clone();
            #[cfg(all(test, windows))]
            let timing =
                crate::mixed_workload::trace_resize(self.grid, bounds.size.width, size, cx);
            let resize = cx.background_executor().spawn(async move {
                #[cfg(all(test, windows))]
                let started = std::time::Instant::now();
                let result = if let Some(session) = session.upgrade() {
                    session.resize(desired.0, desired.1)
                } else {
                    Ok(())
                };
                #[cfg(all(test, windows))]
                if let Some(timing) = timing {
                    timing.resize_finished(started);
                }
                result
            });
            window
                .spawn(cx, async move |cx| {
                    let resized = match resize.await {
                        Ok(()) => true,
                        Err(error) => {
                            eprintln!("Terminal resize: {error}");
                            false
                        }
                    };
                    frame.borrow_mut().resizing = false;
                    let _ = terminal.update(cx, |terminal, cx| {
                        terminal.finish_resize(&frame, resized, cx);
                    });
                })
                .detach();
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let frame = self.frame.borrow();
        let Some(view) = frame.viewport else {
            return;
        };
        let cell = frame.typography.cell;
        if let Some((row, col, shape)) = view.cursor {
            let grid = grid_bounds(bounds, frame.typography);
            let origin = point(
                grid.origin.x + cell.width * col as f32,
                grid.origin.y + cell.height * row as f32,
            );
            if let Some(text) = &self.suggestion {
                let run = TextRun {
                    len: text.len(),
                    font: frame.typography.font(),
                    color: Hsla::from(rgb(view.cursor_color)).opacity(0.55),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window.with_content_mask(Some(ContentMask { bounds: grid }), |window| {
                    paint_text_run(
                        window,
                        cx,
                        origin,
                        frame.typography,
                        text.clone(),
                        run,
                        Some(cell.width),
                    );
                });
            }
            if !self.cursor_visible && view.cursor_blinking {
                return;
            }
            let cursor = match shape {
                CursorShape::Beam => Bounds::new(origin, size(px(2.), cell.height)),
                CursorShape::Underline => Bounds::new(
                    point(origin.x, origin.y + cell.height - px(2.)),
                    size(cell.width, px(2.)),
                ),
                _ => Bounds::new(origin, cell),
            };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(cursor, rgba((view.cursor_color << 8) | 0x80)));
            });
        }
    }
}

pub struct TerminalGrid {
    pub frame: Rc<RefCell<Frame>>,
    pub smoke: bool,
}

impl Render for TerminalGrid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let smoke = self.smoke.then(|| cx.entity().downgrade());
        #[cfg(all(test, windows))]
        let grid = cx.entity_id();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let mut frame = frame.borrow_mut();
                paint_grid(&mut frame, smoke.as_ref(), bounds, window, cx);
                #[cfg(all(test, windows))]
                crate::mixed_workload::observe_paint(grid, &frame, cx);
            },
        )
        .size_full()
    }
}

fn paint_text_run(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    typography: TerminalTypography,
    text: SharedString,
    run: TextRun,
    cell_width: Option<Pixels>,
) {
    let line = window
        .text_system()
        .shape_line(text, typography.font_size_px(), &[run], cell_width);
    let painted = line.paint(
        origin,
        typography.cell.height,
        TextAlign::Left,
        None,
        window,
        cx,
    );
    if painted.is_ok() {
        terminal_smoke::record_shared_text(&line.text, cx);
    }
}

fn paint_grid(
    frame: &mut Frame,
    smoke: Option<&WeakEntity<TerminalGrid>>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(grid) = smoke {
        terminal_smoke::check_painted_marker(frame, grid, window);
    }
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let background = frame
            .viewport
            .map_or(cx.theme().background, |view| rgb(view.background).into());
        window.paint_quad(fill(bounds, background));
        let bounds = grid_bounds(bounds, frame.typography);
        let Some(view) = frame.viewport else { return };
        let default_background = view.background;
        let typography = frame.typography;
        let font = typography.font();
        let selection = view.visible_selection();
        let selection_colors = view.selection_color.map(|background| {
            let red = background >> 16 & 0xff;
            let green = background >> 8 & 0xff;
            let blue = background & 0xff;
            let foreground = if 299 * red + 587 * green + 114 * blue >= 145_000 {
                0x000000
            } else {
                0xffffff
            };
            (background, foreground)
        });
        frame.copy_targets.clear();
        // Paint separately so copying a command never includes its time.
        if !view
            .mode
            .contains(crate::terminal_core::TermMode::ALT_SCREEN)
            && !typography.layout.hide_command_times
            && view.columns >= 10
        {
            let top = view.history_size.saturating_sub(view.display_offset);
            for stamp in visible_command_times(&frame.command_times, top, view.rows).rev() {
                let row = stamp.line - top;
                if view.cursor.is_some_and(|(r, _, _)| r == row) {
                    continue;
                }
                let start = row * view.columns;
                let cells = &frame.cells[start..start + view.columns];
                if cells[view.columns - 10..]
                    .iter()
                    .any(|c| c.character != ' ' || c.background != default_background)
                    || command_fingerprint(cells) != stamp.fingerprint
                {
                    continue;
                }
                let copied = frame
                    .copied_command
                    .is_some_and(|(line, _)| line == stamp.line);
                let label = if copied {
                    SharedString::from("Copied!")
                } else {
                    stamp.label.clone()
                };
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: cx.theme().primary,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let origin = point(
                    bounds.origin.x + typography.cell.width * (view.columns - 8) as f32,
                    bounds.origin.y + typography.cell.height * row as f32,
                );
                if view.columns >= 13
                    && cells[view.columns - 13..view.columns - 10]
                        .iter()
                        .all(|c| c.character == ' ' && c.background == default_background)
                {
                    let target = Bounds::new(
                        point(origin.x - typography.cell.width * 3., origin.y),
                        size(typography.cell.width * 3., typography.cell.height),
                    );
                    frame.copy_targets.push((target, stamp.line));
                    let side = typography.cell.height.min(target.size.width) * 0.46;
                    let color = cx.theme().primary;
                    for delta in [-0.11, 0.11] {
                        let offset = side * delta;
                        let corner = target.center() - point(side * 0.5, side * 0.5)
                            + point(offset, -offset);
                        window.paint_quad(fill(Bounds::new(corner, size(side, side)), color));
                        window.paint_quad(fill(
                            Bounds::new(
                                corner + point(px(1.), px(1.)),
                                size(side - px(2.), side - px(2.)),
                            ),
                            rgb(default_background),
                        ));
                    }
                }
                paint_text_run(
                    window,
                    cx,
                    origin,
                    typography,
                    label,
                    run,
                    Some(typography.cell.width),
                );
            }
        }
        let text = &mut frame.paint_text;
        for (row, cells) in frame.cells.chunks_exact(view.columns).enumerate() {
            let index = row * view.columns;
            let y = bounds.origin.y + typography.cell.height * row as f32;
            paint_row(
                window,
                cx,
                point(bounds.origin.x, y),
                cells,
                &font,
                typography,
                text,
                default_background,
                index,
                selection,
                selection_colors,
                frame
                    .search_hits
                    .get(index..index + view.columns)
                    .unwrap_or_default(),
            );
        }
    });
}

type RowContent<'a> = (&'a [DisplayCell], Option<std::ops::RangeInclusive<usize>>);

fn row_content<'a>(
    cells: &'a [DisplayCell],
    default_background: u32,
    first: usize,
    selection: Option<(usize, usize)>,
    search_hits: &[u8],
) -> Option<RowContent<'a>> {
    // Keep selection visible on terminal content without coloring its empty padding.
    // The selection range itself still includes blank lines when copied.
    // The grid fill already covers trailing blank cells in the default color.
    let last = cells.iter().enumerate().rposition(|(column, cell)| {
        cell.character != ' '
            || cell.combining[0] != '\0'
            || cell.background != default_background
            || cell.flags.contains(CellFlags::UNDERLINE)
            || search_hits.get(column).is_some_and(|hit| *hit != 0)
    })?;
    let cells = &cells[..=last];
    let selection = selection.and_then(|(start, end)| {
        if end < first || start > first + last {
            return None;
        }
        let start = start.saturating_sub(first);
        let end = (end - first).min(last);
        Some(start..=end)
    });
    Some((cells, selection))
}

#[allow(
    clippy::too_many_arguments,
    reason = "Pass the row's borrowed paint inputs directly"
)]
fn paint_row(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    cells: &[DisplayCell],
    base_font: &Font,
    typography: TerminalTypography,
    text: &mut String,
    default_background: u32,
    first: usize,
    selection: Option<(usize, usize)>,
    selection_colors: Option<(u32, u32)>,
    search_hits: &[u8],
) {
    let cell_size = typography.cell;
    let Some((cells, selection)) =
        row_content(cells, default_background, first, selection, search_hits)
    else {
        return;
    };
    let is_selected = |column: usize| {
        selection
            .as_ref()
            .is_some_and(|range| range.contains(&column))
    };
    let background = |column: usize| {
        if is_selected(column) {
            selection_colors.map_or(0x294969, |(background, _)| background)
        } else if search_hits.get(column) == Some(&CURRENT_MATCH) {
            0xff9638
        } else if search_hits.get(column) == Some(&MATCH) {
            0xffd65a
        } else {
            cells[column].background
        }
    };
    let foreground = |column: usize| {
        if is_selected(column) {
            selection_colors.map_or(cells[column].foreground, |(_, foreground)| foreground)
        } else if search_hits.get(column).is_some_and(|hit| *hit != 0) {
            0x17130a
        } else {
            cells[column].foreground
        }
    };
    let mut column = 0;
    while column < cells.len() {
        let start = column;
        let color = background(start);
        column += 1;
        while column < cells.len() && background(column) == color {
            column += 1;
        }
        if color != default_background {
            window.paint_quad(fill(
                Bounds::new(
                    point(origin.x + cell_size.width * start as f32, origin.y),
                    size(cell_size.width * (column - start) as f32, cell_size.height),
                ),
                rgb(color),
            ));
        }
    }

    // Backgrounds and selection are already painted. Leave the trailing
    // text-free cells out of shaping, even when they have their own background.
    let Some(last_text_column) = cells.iter().rposition(|cell| has_visible_text(*cell)) else {
        return;
    };
    let cells = &cells[..=last_text_column];
    let ignored_font_styles = CellFlags::BOLD | CellFlags::ITALIC;
    let mut column = 0;
    while let Some(cell) = cells.get(column).copied() {
        let start = column;
        column += 1;
        if !has_visible_text(cell) {
            continue;
        }
        text.clear();
        cell.append_text(text);
        let foreground_color = foreground(start);
        let flags = cell.flags.difference(ignored_font_styles);
        if cell.character.is_ascii() && cell.combining[0] == '\0' {
            while let Some(next) = cells.get(column).copied() {
                if !next.character.is_ascii()
                    || next.combining[0] != '\0'
                    || foreground(column) != foreground_color
                    || next.flags.difference(ignored_font_styles) != flags
                {
                    break;
                }
                next.append_text(text);
                column += 1;
            }
            if !cell.flags.contains(CellFlags::UNDERLINE) {
                text.truncate(text.trim_end_matches(' ').len());
            }
        }
        let color = rgb(foreground_color).into();
        let run = TextRun {
            len: text.len(),
            font: base_font.clone(),
            color,
            background_color: None,
            underline: cell
                .flags
                .contains(CellFlags::UNDERLINE)
                .then(|| UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
            strikethrough: None,
        };
        paint_text_run(
            window,
            cx,
            point(origin.x + cell_size.width * start as f32, origin.y),
            typography,
            text.as_str().into(),
            run,
            text.is_ascii().then_some(cell_size.width),
        );
    }
}

fn has_visible_text(cell: DisplayCell) -> bool {
    !cell.is_spacer()
        && !cell.flags.contains(CellFlags::HIDDEN)
        && (cell.character != ' '
            || cell.combining[0] != '\0'
            || cell.flags.contains(CellFlags::UNDERLINE))
}

#[cfg(test)]
#[path = "../../../tests/unit/terminal_grid.rs"]
mod tests;
