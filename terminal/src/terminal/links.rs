//! Terminal link detection and the one-shot browser handoff for AWS sign-in.
use crate::terminal_core::{CellFlags, DisplayCell, TermMode, Viewport};
use std::time::{Duration, Instant};

pub(super) struct BrowserRequest {
    first_line: usize,
    started: Instant,
}

impl BrowserRequest {
    pub(super) fn after_enter(view: Viewport) -> Option<Self> {
        let (row, _, _) = view.cursor?;
        (view.display_offset == 0 && !view.mode.contains(TermMode::ALT_SCREEN)).then(|| Self {
            first_line: view.history_size + row + 1,
            started: Instant::now(),
        })
    }

    pub(super) fn poll(
        pending: &mut Option<Self>,
        cells: &[DisplayCell],
        view: Viewport,
    ) -> Option<String> {
        let request = pending.as_ref()?;
        if request.started.elapsed() > Duration::from_secs(60)
            || view.mode.contains(TermMode::ALT_SCREEN)
        {
            *pending = None;
            return None;
        }
        if view.display_offset != 0 {
            return None;
        }
        // Only completed rows printed since Enter can contain a browser handoff.
        let (cursor, _, _) = view.cursor?;
        let start = request.first_line.saturating_sub(view.history_size);
        let rows = cells.get(start * view.columns..cursor * view.columns)?;
        let url = aws_browser_link(rows, view.columns)?;
        *pending = None;
        Some(url)
    }
}

// Only follow the CLI's explicit browser handoff. Banners and ordinary links
// remain clickable, and a partial network read must never launch a partial URL.
pub(super) fn aws_browser_link(cells: &[DisplayCell], columns: usize) -> Option<String> {
    let mut prompted = false;
    let mut line = String::new();
    for row in cells.chunks_exact(columns) {
        line.extend(row.iter().map(|cell| cell.character));
        if row[columns - 1].flags.contains(CellFlags::WRAPLINE) {
            continue;
        }
        let text = line.trim();
        if prompted && !text.is_empty() {
            let url = text.strip_prefix("https://")?;
            let (host, path) = url.split_once('/')?;
            if !host.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }) || !text
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'<' | b'>'))
            {
                return None;
            }
            let device = host.ends_with(".portal.amazonaws.com") && path == "#/device";
            let authorize = host.starts_with("oidc.")
                && host.ends_with(".amazonaws.com")
                && path.starts_with("authorize?");
            return (device || authorize).then(|| text.to_owned());
        }
        prompted |=
            text.ends_with("open the following URL:") || text.ends_with("open the following URL.");
        line.clear();
    }
    None
}

pub(super) fn web_link_at(cells: &[DisplayCell], columns: usize, index: usize) -> Option<String> {
    let separator = |cell: &DisplayCell| {
        cell.character.is_whitespace()
            || matches!(cell.character, '<' | '>' | '"' | '\'' | '`' | '\\')
    };
    if columns == 0 || separator(cells.get(index)?) {
        return None;
    }
    let mut start = index;
    while start > 0
        && !separator(&cells[start - 1])
        && (!start.is_multiple_of(columns) || cells[start - 1].flags.contains(CellFlags::WRAPLINE))
    {
        start -= 1;
    }
    let mut end = index + 1;
    while end < cells.len()
        && !separator(&cells[end])
        && (!end.is_multiple_of(columns) || cells[end - 1].flags.contains(CellFlags::WRAPLINE))
    {
        end += 1;
    }
    let token: String = cells[start..end]
        .iter()
        .map(|cell| cell.character)
        .collect();
    let url = token
        .trim_start_matches(['(', '[', '{'])
        .trim_end_matches(['.', ',', ';', '!', ']', '}']);
    let url = if url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
        &url[..url.len() - 1]
    } else {
        url
    };
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@') && !url.chars().any(char::is_control))
        .then(|| url.to_owned())
}
