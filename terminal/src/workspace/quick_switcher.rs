//! Search and open existing workspace destinations from one dialog.

use crate::ui::RelayStyle as _;
use crate::*;
use gpui_kit::component::{
    IndexPath,
    dialog::DialogEntrance,
    list::{List, ListDelegate, ListItem, ListState},
};

#[derive(Clone)]
enum Destination {
    Tab(EntityId),
    Connection { id: String, managed: bool },
    Action(SwitcherAction),
}

#[derive(Clone, Copy)]
enum SwitcherAction {
    NewTab,
    Settings,
    Connections,
    CommandLibrary,
    SplitRight,
    SplitDown,
    Kubernetes,
    SaveWorkspace,
}

impl SwitcherAction {
    const ALL: [Self; 8] = [
        Self::NewTab,
        Self::Settings,
        Self::Connections,
        Self::CommandLibrary,
        Self::SplitRight,
        Self::SplitDown,
        Self::Kubernetes,
        Self::SaveWorkspace,
    ];

    fn available(self, workspace: &Workspace) -> bool {
        match self {
            Self::CommandLibrary | Self::SplitRight | Self::SplitDown => workspace
                .tabs
                .get(workspace.active)
                .is_some_and(|tab| tab.terminal().is_some()),
            Self::SaveWorkspace => workspace.layout_path.is_some() && !workspace.saving,
            _ => true,
        }
    }

    fn entry(self) -> Entry {
        let (title, keywords, icon) = match self {
            Self::NewTab => ("New tab", "default shell terminal", IconName::Plus),
            Self::Settings => (
                "Open Settings",
                "preferences appearance theme",
                IconName::Settings,
            ),
            Self::Connections => (
                "Open Connections",
                "manage profiles logins",
                IconName::Folder,
            ),
            Self::CommandLibrary => (
                "Open command library",
                "snippets history",
                IconName::BookOpen,
            ),
            Self::SplitRight => ("Split right", "pane side by side", IconName::PanelRight),
            Self::SplitDown => ("Split down", "pane below", IconName::PanelBottom),
            Self::Kubernetes => (
                "Open Kubernetes dashboard",
                "kubectl clusters",
                IconName::LayoutDashboard,
            ),
            Self::SaveWorkspace => ("Save workspace", "layout", IconName::HardDrive),
        };
        Entry::new(
            Destination::Action(self),
            title,
            "Action",
            keywords,
            Icon::new(icon),
        )
    }

    fn run(self, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        match self {
            Self::NewTab => workspace.open_default_profile(None, window, cx),
            Self::Settings => workspace.open_settings(window, cx),
            Self::Connections if workspace.profiles_open => {
                workspace.profiles_focus.focus(window, cx)
            }
            Self::Connections => workspace.toggle_profiles(window, cx),
            Self::CommandLibrary => workspace.open_command_library(window, cx),
            Self::SplitRight => workspace.open_default_profile(Some(Placement::Right), window, cx),
            Self::SplitDown => workspace.open_default_profile(Some(Placement::Bottom), window, cx),
            Self::Kubernetes => workspace.open_kubernetes(window, cx),
            Self::SaveWorkspace => workspace.save(cx),
        }
    }
}

struct Entry {
    destination: Destination,
    title: SharedString,
    detail: SharedString,
    icon: Icon,
    title_key: String,
    search_key: String,
}

impl Entry {
    fn new(
        destination: Destination,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        keywords: &str,
        icon: Icon,
    ) -> Self {
        let title = title.into();
        let detail = detail.into();
        let title_key = title.to_lowercase();
        let search_key = format!("{title_key} {detail} {keywords}").to_lowercase();
        Self {
            destination,
            title,
            detail,
            icon,
            title_key,
            search_key,
        }
    }

    fn connection(profile: &Profile, managed: bool, folder: &str) -> Self {
        let endpoint = match &profile.transport {
            Transport::Ssh(ssh) => format!("{}@{}", ssh.user, ssh.host),
            Transport::Telnet { host, port } => format!("{host}:{port}"),
            Transport::Serial { port, .. } => port.clone(),
            Transport::Local { .. } => String::new(),
        };
        Self::new(
            Destination::Connection {
                id: profile.id.clone(),
                managed,
            },
            profile.name.clone(),
            format!("{folder} · {endpoint}"),
            "saved connection",
            appearance::profile_icon(&profile.transport),
        )
    }
}

fn ranked_matches(entries: &[Entry], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut matches: Vec<_> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| terms.iter().all(|term| entry.search_key.contains(term)))
        .map(|(index, entry)| {
            let rank = if entry.title_key == query {
                0
            } else if entry.title_key.starts_with(&query) {
                1
            } else if terms.iter().all(|term| entry.title_key.contains(term)) {
                2
            } else {
                3
            };
            (rank, index)
        })
        .collect();
    matches.sort_unstable();
    matches.into_iter().map(|(_, index)| index).collect()
}

struct Switcher {
    workspace: WeakEntity<Workspace>,
    entries: Vec<Entry>,
    matches: Vec<usize>,
    selected: Option<IndexPath>,
}

impl ListDelegate for Switcher {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.matches = ranked_matches(&self.entries, query);
        // A query can bring results back after the list's rendered rows were empty.
        cx.defer_in(window, |list, window, cx| {
            let first = (!list.delegate().matches.is_empty()).then(IndexPath::default);
            list.set_selected_index(first, window, cx);
            cx.notify();
        });
        Task::ready(())
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.matches.len()
    }

    fn render_item(
        &mut self,
        index: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let entry = self.entries.get(*self.matches.get(index.row)?)?;
        Some(
            ListItem::new(("quick-switcher-result", index.row))
                .accessibility_label(format!("{}, {}", entry.title, entry.detail))
                .h(px(44.))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(ui::space::SM)
                        .child(entry.icon.clone().size(px(16.)).flex_none())
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_ellipsis()
                                        .body_text(cx)
                                        .child(entry.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_ellipsis()
                                        .caption_text()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(entry.detail.clone()),
                                ),
                        ),
                ),
        )
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        ui::empty_state(cx)
            .px(ui::space::SM)
            .child("No matching tabs, connections, or actions")
    }

    fn set_selected_index(
        &mut self,
        index: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = index;
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let Some(destination) = self
            .selected
            .and_then(|index| self.matches.get(index.row))
            .map(|&index| self.entries[index].destination.clone())
        else {
            return;
        };
        window.close_dialog(cx);
        let _ = self.workspace.update(cx, |workspace, cx| {
            workspace.open_switcher_destination(destination, window, cx)
        });
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        window.close_dialog(cx);
    }
}

impl Workspace {
    fn switcher_entries(&self) -> Vec<Entry> {
        let mut entries: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let mut detail = format!("Tab {}", index + 1);
                if index == self.active {
                    detail.push_str(" · Current");
                }
                if tab.is_pinned() {
                    detail.push_str(" · Pinned");
                }
                if let Some(terminal) = tab.terminal()
                    && terminal.organization.title.is_some()
                {
                    detail.push_str(" · ");
                    detail.push_str(&terminal.profile.name);
                }
                let icon = tab.terminal().map_or_else(
                    || Icon::new(IconName::Square),
                    |tab| appearance::profile_icon(&tab.profile.transport),
                );
                Entry::new(
                    Destination::Tab(tab.id()),
                    tab.title().to_owned(),
                    detail,
                    "open tab",
                    icon,
                )
            })
            .collect();
        entries.extend(
            self.connection_groups()
                .into_iter()
                .flat_map(|(folder, connections)| {
                    connections
                        .into_iter()
                        .map(move |(managed, profile)| Entry::connection(profile, managed, &folder))
                }),
        );
        entries.extend(
            SwitcherAction::ALL
                .into_iter()
                .filter(|action| action.available(self))
                .map(SwitcherAction::entry),
        );
        entries
    }

    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        self.remember_focus(window, cx);
        let entries = self.switcher_entries();
        let search = Switcher {
            matches: (0..entries.len()).collect(),
            workspace: cx.weak_entity(),
            entries,
            selected: None,
        };
        let list = cx.new(|cx| ListState::new(search, window, cx).searchable(true));
        smoke::track(&list, cx);
        list.update(cx, |list, cx| {
            list.set_selected_index(Some(IndexPath::default()), window, cx)
        });
        let first_paint = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_paint.replace(false) {
                list.focus_handle(cx).focus(window, cx);
            }
            let height = (window.viewport_size().height * 0.55).clamp(px(135.), px(360.));
            dialog
                .title("Quick switcher")
                .w(px(560.))
                .entrance(DialogEntrance::None)
                .child(div().h(height).child(
                    List::new(&list).search_placeholder("Search tabs, connections, and actions"),
                ))
                .child(
                    div()
                        .caption_text()
                        .text_color(cx.theme().muted_foreground)
                        .child("↑ ↓ Select    Enter Open    Esc Close"),
                )
        });
    }

    fn open_switcher_destination(
        &mut self,
        target: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Destination::Tab(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) {
                    if self.profiles_open {
                        self.toggle_profiles(window, cx);
                    }
                    self.select_tab(index, window, cx);
                }
            }
            Destination::Connection { id, managed } => {
                let profiles = if managed {
                    &self.saved_logins.profiles
                } else {
                    &self.profiles.profiles
                };
                if let Some(profile) = profiles.iter().find(|profile| profile.id == id).cloned() {
                    if self.profiles_open {
                        self.toggle_profiles(window, cx);
                    }
                    self.open_selected_profile(profile, managed, None, window, cx);
                }
            }
            Destination::Action(action) => action.run(self, window, cx),
        }
    }
}

#[path = "../../../tests/smoke/quick_switcher.rs"]
pub(crate) mod smoke;

#[cfg(test)]
#[path = "../../../tests/unit/quick_switcher.rs"]
mod tests;
