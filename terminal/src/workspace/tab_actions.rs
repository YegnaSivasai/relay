//! Context menu and naming dialog for terminal tabs.

use crate::*;

impl Workspace {
    pub(super) fn session_tab_menu(
        menu: PopupMenu,
        id: EntityId,
        workspace: &WeakEntity<Self>,
        cx: &App,
    ) -> PopupMenu {
        let Some(entity) = workspace.upgrade() else {
            return menu;
        };
        let Some(tab) = entity.read(cx).tabs.iter().find(|tab| tab.id() == id) else {
            return menu;
        };
        let pinned = tab.is_pinned();
        let renamed = tab
            .terminal()
            .is_some_and(|tab| tab.organization.title.is_some());
        let toggle = workspace.clone();
        let rename = workspace.clone();
        let reset = workspace.clone();
        let close = workspace.clone();
        menu.item(
            PopupMenuItem::new(if pinned { "Unpin tab" } else { "Pin tab" })
                .icon(Icon::default().path("icons/pin.svg"))
                .on_click(move |_, _, cx| {
                    let _ = toggle.update(cx, |workspace, cx| workspace.toggle_tab_pin(id, cx));
                }),
        )
        .item(
            PopupMenuItem::new("Rename tab…")
                .icon(Icon::default().path("icons/pencil.svg"))
                .on_click(move |_, window, _| {
                    let rename = rename.clone();
                    window.on_next_frame(move |window, cx| {
                        let _ =
                            rename.update(cx, |workspace, cx| workspace.rename_tab(id, window, cx));
                    });
                }),
        )
        .when(renamed, |menu| {
            menu.item(
                PopupMenuItem::new("Reset tab name").on_click(move |_, _, cx| {
                    let _ = reset.update(cx, |workspace, cx| workspace.set_tab_title(id, "", cx));
                }),
            )
        })
        .separator()
        .item(
            PopupMenuItem::new("Close tab").on_click(move |_, window, cx| {
                let _ = close.update(cx, |workspace, cx| {
                    if let Some(index) = workspace.tabs.iter().position(|tab| tab.id() == id) {
                        workspace.close_tab(index, window, cx);
                    }
                });
            }),
        )
    }

    fn rename_tab(&self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| tab.id() == id)
            .and_then(WorkspaceTab::terminal)
        else {
            return;
        };
        let initial = tab
            .organization
            .title
            .clone()
            .unwrap_or_else(|| tab.profile.name.clone());
        let name = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(tab.profile.name.clone());
            input.set_value(initial, window, cx);
            input
        });
        let first = Cell::new(true);
        let target = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                name.focus_handle(cx).focus(window, cx);
                name.update(cx, |name, cx| name.select_all(window, cx));
            }
            let field = name.clone();
            let target = target.clone();
            dialog
                .title("Rename tab")
                .description("Clear the name to use the profile name.")
                .child(ui::input(&name).aria_label("Tab name"))
                .show_cancel(true)
                .ok_text("Save name")
                .on_ok(move |_, _, cx| {
                    let title = field.read(cx).value();
                    let _ =
                        target.update(cx, |workspace, cx| workspace.set_tab_title(id, &title, cx));
                    true
                })
        });
    }
}

#[path = "../../../tests/smoke/tab_organization.rs"]
pub(crate) mod smoke;
