use super::*;
use crate::terminal_core::Viewport;

#[derive(Default)]
pub(super) struct Commands {
    pub(super) inline: Option<Inline>,
    pending: Option<Submitted>,
    pub(super) history: crate::command_history::History,
}

pub(super) fn production(name: &str) -> bool {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case("prod") || part.eq_ignore_ascii_case("production"))
}

pub(super) fn risky(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.split([';', '|', '&']).any(|command| {
        let mut words = command.split_whitespace().map(|word| {
            word.rsplit(['/', '\\'])
                .next()
                .unwrap_or(word)
                .trim_end_matches(".exe")
        });
        while let Some(word) = words.next() {
            match word {
                "rm" | "rmdir" | "del" | "remove-item" | "shutdown" | "reboot" | "mkfs"
                | "truncate" => return true,
                "kubectl" | "k" => {
                    return words
                        .any(|arg| matches!(arg, "delete" | "drain" | "replace" | "scale"));
                }
                "terraform" | "tofu" => return words.any(|arg| matches!(arg, "destroy" | "apply")),
                "helm" => return words.any(|arg| matches!(arg, "uninstall" | "delete")),
                "drop" if matches!(words.next(), Some("database" | "table" | "schema")) => {
                    return true;
                }
                _ => {}
            }
        }
        false
    })
}

pub(super) fn single_line(text: &str) -> bool {
    !text.trim().is_empty() && !text.chars().any(char::is_control)
}

const MAX_COMMAND: usize = 64 * 1024;

struct Snippets(Vec<String>);
impl Global for Snippets {}

pub(crate) fn saved_snippets(cx: &App) -> &[String] {
    cx.try_global::<Snippets>()
        .map_or(&[], |saved| saved.0.as_slice())
}

pub(crate) fn valid_snippet(command: &str) -> bool {
    command.len() <= MAX_COMMAND && single_line(command)
}

pub(crate) enum SnippetChange<'a> {
    Add(&'a str),
    Edit {
        original: &'a str,
        replacement: &'a str,
    },
    Delete(&'a str),
}

pub(crate) fn save_snippets(
    path: &std::path::Path,
    change: SnippetChange<'_>,
) -> gpui_kit::Result<Vec<String>> {
    let mut saved: Vec<String> = crate::read_json(path)?;
    match change {
        SnippetChange::Add(command) => {
            saved.retain(|item| item != command);
            saved.insert(0, command.to_owned());
        }
        SnippetChange::Edit {
            original,
            replacement,
        } => {
            let Some(index) = saved.iter().position(|item| item == original) else {
                anyhow::bail!("This command is no longer saved");
            };
            anyhow::ensure!(
                valid_snippet(replacement),
                "Enter a valid single-line command"
            );
            if replacement == original {
                return Ok(saved);
            }
            anyhow::ensure!(
                !saved.iter().any(|item| item == replacement),
                "That command is already in My commands"
            );
            saved[index] = replacement.to_owned();
        }
        SnippetChange::Delete(original) => {
            let before = saved.len();
            saved.retain(|item| item != original);
            anyhow::ensure!(saved.len() < before, "This command is no longer saved");
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::write_json(path, &saved)?;
    Ok(saved)
}

pub(crate) fn publish_snippets(saved: Vec<String>, cx: &mut App) {
    cx.set_global(Snippets(saved));
}

pub(crate) fn load_snippets(cx: &mut App) {
    let saved = crate::preference_path("snippets.json")
        .and_then(|path| crate::read_json(&path))
        .unwrap_or_default();
    cx.set_global(Snippets(saved));
}

// Track cursor coordinates, never an unconfirmed stream of keystrokes.
pub(super) struct Inline {
    row: usize,
    column: usize,
    suffix: Option<SharedString>,
    generation: u64,
    start: Option<usize>,
    resize_echo: Option<ResizeEcho>,
}

struct ResizeEcho {
    prefix: Vec<DisplayCell>,
    deadline: Instant,
    pending: bool,
}

impl Inline {
    fn waiting_for_resize_echo(&self) -> bool {
        self.resize_echo.as_ref().is_some_and(|echo| echo.pending)
    }
}

fn cursor_prefix(view: Viewport, cells: &[DisplayCell]) -> Option<&[DisplayCell]> {
    let (row, column, _) = view.cursor?;
    let start = row * view.columns;
    cells.get(start..start + column)
}

struct Submitted {
    row: usize,
    start: usize,
    end: usize,
    generation: u64,
    at: std::time::Instant,
}

pub(crate) fn learnable(command: &str) -> bool {
    if !single_line(command) || command.starts_with(char::is_whitespace) || risky(command) {
        return false;
    }
    let lower = command.to_ascii_lowercase();
    ![
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "api-key",
        "api_key",
        "apikey",
        "access-key",
        "access_key",
        "private-key",
        "private_key",
        "credential",
        "authorization",
        "bearer ",
        "cookie",
        "://",
        "=",
        "--pass",
        "--auth",
        " -p",
        " -u ",
        " login",
        "ghp_",
        "github_pat_",
        "sk-",
        "basic ",
        "sshpass",
        "auth-key",
        "client_key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        && !command.split_whitespace().any(|word| {
            (word.len() >= 32 || word.starts_with("AKIA") || word.starts_with("ASIA"))
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}

fn at_prompt(row: &[DisplayCell], col: usize) -> bool {
    let Some(prompt) = row.get(..col) else {
        return false;
    };
    let last = if prompt.last().is_some_and(|cell| cell.character == ' ') {
        prompt.get(prompt.len().saturating_sub(2))
    } else {
        prompt.last()
    };
    last.is_some_and(|cell| matches!(cell.character, '$' | '#' | '>' | '%' | '\u{276f}'))
        && row[col..].iter().all(|cell| cell.character == ' ')
}

fn prompt_prefix(row: &[DisplayCell], col: usize) -> Option<String> {
    if col >= row.len() || row[col..].iter().any(|cell| cell.character != ' ') {
        return None;
    }
    let prompt = row[..col]
        .iter()
        .position(|cell| matches!(cell.character, '$' | '#' | '>' | '%' | '\u{276f}'))?;
    let mut start = prompt + 1;
    if row[start].character == ' ' {
        start += 1;
    }
    let cells = row.get(start..col)?;
    if cells.is_empty()
        || cells
            .iter()
            .any(|cell| !cell.character.is_ascii() || cell.combining[0] != '\0')
    {
        return None;
    }
    Some(cells.iter().map(|cell| cell.character).collect())
}

fn completion<'a>(
    items: impl Iterator<Item = &'a String>,
    prefix: &str,
    space: usize,
) -> Option<SharedString> {
    if prefix.is_empty() {
        return None;
    }
    items
        .filter_map(|item| {
            let literal = item
                .split_once("{{")
                .map_or(item.as_str(), |(head, _)| head);
            let suffix = literal.strip_prefix(prefix)?;
            (!suffix.is_empty()
                && suffix.len() <= space
                && suffix.is_ascii()
                && !suffix.chars().any(char::is_control))
            .then(|| SharedString::from(suffix.to_owned()))
        })
        .next()
}

impl Commands {
    pub(super) fn new(profile: &Profile, cx: &mut App) -> Self {
        Self {
            history: crate::command_history::History::open(profile, cx),
            ..Self::default()
        }
    }
    pub(super) fn suggestion(&self) -> Option<SharedString> {
        let inline = self.inline.as_ref()?;
        let suffix = inline.suffix.as_ref()?;
        (inline.generation == self.history.generation()).then(|| suffix.clone())
    }

    pub(super) fn expect_echo(&self, frame: &Frame, text: &str) -> Option<Inline> {
        let view = frame.viewport?;
        if view.display_offset != 0 || view.ended || view.mode.contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let (row, col, _) = view.cursor?;
        let previous = self
            .inline
            .as_ref()
            .filter(|i| i.row == row && !i.waiting_for_resize_echo());
        let current = previous.map_or(col, |i| i.column);
        let column = match text {
            "\x7f" => current.checked_sub(1)?,
            _ if text.len() == 1 && text.is_ascii() && !text.as_bytes()[0].is_ascii_control() => {
                current + 1
            }
            _ => return None,
        };
        let start = match previous {
            Some(i) => i.start,
            None => at_prompt(
                &frame.cells[row * view.columns..(row + 1) * view.columns],
                col,
            )
            .then_some(col),
        };
        (column < view.columns).then_some(Inline {
            start,
            row,
            column,
            suffix: None,
            generation: self.history.generation(),
            resize_echo: None,
        })
    }

    // Only learn a submitted line that the shell echoed at the original prompt.
    // The final echo can arrive after Enter, particularly over SSH.
    pub(super) fn submitted(&mut self, frame: &mut Frame, inline: Inline) {
        let Some(start) = inline.start else { return };
        if inline.column <= start
            || inline.generation != self.history.generation()
            || inline.waiting_for_resize_echo()
        {
            return;
        }
        self.pending = Some(Submitted {
            row: inline.row,
            start,
            end: inline.column,
            generation: inline.generation,
            at: std::time::Instant::now(),
        });
        self.collect_submission(frame);
    }

    fn collect_submission(&mut self, frame: &mut Frame) {
        let Some(item) = self.pending.take() else {
            return;
        };
        let Some(view) = frame.viewport else { return };
        if item.generation != self.history.generation()
            || item.at.elapsed() > Duration::from_secs(2)
            || view.display_offset != 0
            || view.mode.contains(TermMode::ALT_SCREEN)
            || item.row >= view.rows
            || item.end >= view.columns
        {
            return;
        }
        let row = &frame.cells[item.row * view.columns..(item.row + 1) * view.columns];
        if row[item.end - 1].character == ' ' {
            if view
                .cursor
                .is_some_and(|(r, c, _)| r == item.row && c < item.end)
            {
                self.pending = Some(item);
            }
            return;
        }
        if let Some(command) = prompt_prefix(row, item.end)
            && command.len() == item.end - item.start
        {
            frame.mark_command(item.row);
            self.history.remember(command, true);
        }
    }

    pub(super) fn reanchor_inline_on_resize(
        &mut self,
        frame: &Frame,
        next: Viewport,
        cells: &[DisplayCell],
    ) {
        let (Some(inline), Some(previous)) = (self.inline.as_mut(), frame.viewport) else {
            return;
        };
        if next.display_offset != 0 || next.ended || next.mode.contains(TermMode::ALT_SCREEN) {
            self.inline = None;
            return;
        }
        let resizing = frame.resize_in_flight()
            || (previous.columns, previous.rows) != (next.columns, next.rows);
        if !resizing && inline.resize_echo.is_none() {
            return;
        }
        let now = Instant::now();
        let deadline = now + Duration::from_secs(2);
        // ConPTY can temporarily erase or move the cursor before repainting the
        // prompt. Remember the echoed input across those snapshots.
        if resizing {
            if let Some(echo) = &mut inline.resize_echo {
                echo.deadline = deadline;
            } else if previous
                .cursor
                .is_some_and(|(row, column, _)| row == inline.row && column == inline.column)
                && let Some(prefix) = cursor_prefix(previous, &frame.cells)
            {
                inline.resize_echo = Some(ResizeEcho {
                    prefix: prefix.to_vec(),
                    deadline,
                    pending: false,
                });
            }
        }
        let Some(echo) = &mut inline.resize_echo else {
            return;
        };
        if now >= echo.deadline {
            if echo.pending {
                self.inline = None;
            } else {
                inline.resize_echo = None;
            }
            return;
        }
        echo.pending = !cursor_prefix(next, cells).is_some_and(|prefix| {
            prefix.len() == echo.prefix.len()
                && prefix.iter().zip(&echo.prefix).all(|(new, old)| {
                    new.character == old.character && new.combining == old.combining
                })
        });
        if !echo.pending
            && let Some((row, _, _)) = next.cursor
        {
            inline.row = row;
        }
    }

    pub(super) fn refresh_inline(&mut self, frame: &mut Frame, cx: &App) {
        self.collect_submission(frame);
        let Some(inline) = &mut self.inline else {
            return;
        };
        inline.suffix = None;
        if inline.waiting_for_resize_echo() {
            return;
        }
        let Some(view) = frame.viewport else { return };
        let Some((row, col, _)) = view.cursor else {
            self.inline = None;
            return;
        };
        if row != inline.row
            || view.display_offset != 0
            || view.ended
            || view.mode.contains(TermMode::ALT_SCREEN)
        {
            self.inline = None;
            return;
        }
        let state = self.history.read();
        if col != inline.column
            || (state.entries.is_empty()
                && cx.try_global::<Snippets>().is_none_or(|s| s.0.is_empty()))
        {
            return;
        }
        let cells = &frame.cells[row * view.columns..(row + 1) * view.columns];
        if let Some(prefix) = prompt_prefix(cells, col) {
            let saved = cx
                .try_global::<Snippets>()
                .into_iter()
                .flat_map(|items| items.0.iter());
            inline.suffix = completion(
                state.entries.iter().chain(saved),
                &prefix,
                view.columns - col,
            );
        }
    }
}

impl TerminalView {
    pub(super) fn command_risky(&self) -> bool {
        let frame = self.frame.borrow();
        let Some(view) = frame.viewport else {
            return false;
        };
        let Some((row, _, _)) = view.cursor else {
            return false;
        };
        if view.mode.contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let mut start = row * view.columns;
        while start > 0 && frame.cells[start - 1].flags.contains(CellFlags::WRAPLINE) {
            start -= view.columns;
        }
        let mut end = (row + 1) * view.columns;
        while end < frame.cells.len() && frame.cells[end - 1].flags.contains(CellFlags::WRAPLINE) {
            end += view.columns;
        }
        risky(
            &frame.cells[start..end]
                .iter()
                .map(|cell| cell.character)
                .collect::<String>(),
        )
    }

    pub(super) fn confirm_input(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.as_ref().map(Arc::downgrade) else {
            return;
        };
        // The desktop fixture supplies a deterministic dialog response for its local pane.
        let response = smoke::prompt_response(&text, cx);
        let prompt = response.is_none().then(|| {
            window.prompt(
                PromptLevel::Warning,
                "Production guard",
                Some("This input may run a destructive command or paste multiple lines. Continue in this pane?"),
                &["Cancel", "Continue"],
                cx,
            )
        });
        cx.spawn(async move |view, cx| {
            let choice = match prompt {
                Some(prompt) => prompt.await.ok(),
                None => response,
            };
            if choice == Some(1) {
                let _ = view.update(cx, |view, cx| {
                    if view
                        .session
                        .as_ref()
                        .is_some_and(|s| session.ptr_eq(&Arc::downgrade(s)))
                    {
                        view.send(text, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn toggle_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commands.inline = None;
        if self.library.is_some() {
            self.dismiss_command_library(window, cx);
        } else {
            window.dispatch_action(Box::new(crate::OpenCommandLibrary), cx);
        }
        cx.notify();
    }
}

pub(super) fn highlight(row: &mut [DisplayCell], colors: &crate::terminal_core::Palette) {
    let Some(default) = colors.foreground else {
        return;
    };
    let mut start = 0;
    while start < row.len() {
        if !row[start].character.is_ascii_alphanumeric() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < row.len()
            && matches!(row[end].character,'a'..='z'|'A'..='Z'|'0'..='9'|'.'|':'|'_'|'-')
        {
            end += 1;
        }
        let offset = start;
        let token = &row[start..end];
        start = end;
        if !(3..=19).contains(&token.len()) || token[0].foreground != default {
            continue;
        }
        let mut bytes = [0u8; 19];
        for (byte, cell) in bytes.iter_mut().zip(token.iter()) {
            *byte = (cell.character as u8).to_ascii_lowercase();
        }
        let word = &bytes[..token.len()];
        let word = word.strip_suffix(b":").unwrap_or(word);
        let color = match word {
            b"error" | b"failed" | b"fatal" | b"panic" | b"critical" => 1,
            b"warn" | b"warning" => 3,
            b"success" | b"healthy" => 2,
            b"info" => 6,
            [h1, h2, b':', m1, m2, b':', s1, s2]
                if [h1, h2, m1, m2, s1, s2].iter().all(|c| c.is_ascii_digit()) =>
            {
                5
            }
            [code @ b'1'..=b'5', b'0'..=b'9', b'0'..=b'9'] if row_prefix_http(&row[..offset]) => {
                match code {
                    b'5' => 1,
                    b'4' => 3,
                    b'2' => 2,
                    _ => 6,
                }
            }
            _ if word.contains(&b'.')
                && std::str::from_utf8(word).is_ok_and(|s| {
                    s.split(':')
                        .next()
                        .unwrap_or_default()
                        .parse::<std::net::Ipv4Addr>()
                        .is_ok()
                }) =>
            {
                6
            }
            _ => continue,
        };
        if let Some(fg) = colors.ansi[color] {
            for cell in &mut row[offset..end] {
                if cell.foreground == default && Some(cell.background) == colors.background {
                    cell.foreground = fg;
                }
            }
        }
    }
}

fn row_prefix_http(prefix: &[DisplayCell]) -> bool {
    prefix
        .iter()
        .rev()
        .take(16)
        .any(|cell| cell.character == '/')
        && prefix[prefix.len().saturating_sub(16)..]
            .windows(5)
            .any(|w| {
                w.iter()
                    .map(|cell| cell.character.to_ascii_lowercase())
                    .eq("http/".chars())
            })
}

#[cfg(test)]
#[path = "../../../tests/unit/commands.rs"]
mod tests;

#[path = "../../../tests/smoke/commands.rs"]
pub(crate) mod smoke;
