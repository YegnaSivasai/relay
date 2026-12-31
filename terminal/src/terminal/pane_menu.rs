//! Commands scoped to the terminal that opened the menu.

use super::*;
use crate::{ClosePane, SplitDown, SplitRight};
use gpui_kit::component::{
    IconName,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
};

impl TerminalView {
    pub(super) fn pane_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal = cx.weak_entity();
        let button = ui::button("pane-actions")
            .ghost()
            .xsmall()
            .icon(Icon::new(IconName::Ellipsis))
            .tooltip("Pane actions")
            .accessibility_label("Pane actions")
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, cx| {
                let Some(view) = terminal.upgrade() else {
                    return menu;
                };
                view.read(cx).pane_menu(menu, &terminal)
            })
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                ui::update_if_changed(&mut view.pane_menu_open, *open, || cx.notify());
            }));
        pane_smoke::track_menu(div().flex_none(), cx.entity_id(), cx).child(button)
    }

    fn pane_menu(&self, menu: PopupMenu, terminal: &WeakEntity<Self>) -> PopupMenu {
        let menu = menu
            .action_context(self.focus.clone())
            .item(PopupMenuItem::new("Split right").action(Box::new(SplitRight)))
            .item(PopupMenuItem::new("Split down").action(Box::new(SplitDown)))
            .separator()
            .item(PopupMenuItem::new("Find in scrollback").action(Box::new(Find)))
            .item(PopupMenuItem::new("Read visible output").action(Box::new(ReadTerminalOutput)))
            .item(pane_item(
                terminal,
                "Command library",
                Self::toggle_commands,
            ))
            .when(self.ssh.is_some(), |menu| {
                let label = if self.sftp_visible {
                    "Hide SFTP files"
                } else {
                    "Show SFTP files"
                };
                menu.item(PopupMenuItem::new(label).action(Box::new(ToggleSftp)))
            })
            .when(self.ssh.is_some() && !self.disconnected, |menu| {
                let label = if self.health_task.is_some() {
                    "Hide live health"
                } else {
                    "Show live health"
                };
                menu.item(pane_item(terminal, label, |view, _, cx| {
                    view.toggle_health(cx)
                }))
            })
            .item(
                pane_item(terminal, "Production guard", |view, _, cx| {
                    view.production = !view.production;
                    cx.notify();
                })
                .checked(self.production),
            );
        menu.separator()
            .when(self.ssh_retry.is_some(), |menu| {
                menu.item(pane_item(terminal, "Cancel retry", |view, window, cx| {
                    view.ssh_retry = None;
                    view.status = Some("Automatic reconnect cancelled".into());
                    window.refresh();
                    cx.notify();
                }))
            })
            .when(self.disconnected, |menu| {
                menu.item(pane_item(terminal, "Reconnect", Self::reconnect))
            })
            .item(
                PopupMenuItem::new("Close pane")
                    .action(Box::new(ClosePane))
                    .danger(),
            )
            .scrollable(true)
    }
}

fn pane_item(
    terminal: &WeakEntity<TerminalView>,
    label: &'static str,
    run: impl Fn(&mut TerminalView, &mut Window, &mut Context<TerminalView>) + 'static,
) -> PopupMenuItem {
    let terminal = terminal.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        let _ = terminal.update(cx, |view, cx| {
            view.focus.focus(window, cx);
            run(view, window, cx);
        });
    })
}

#[path = "../../../tests/smoke/pane_actions.rs"]
pub(crate) mod pane_smoke;
