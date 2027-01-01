//! Workspace title bar, tab strip, and tab switching menus.

use crate::ui::RelayStyle as _;
use crate::*;
use gpui_kit::component::{menu::ContextMenuExt as _, tooltip::Tooltip};
use terminal_view::SshTabState;

#[derive(Clone)]
struct DraggedTab {
    id: EntityId,
    pinned: bool,
    title: SharedString,
    scroll: ScrollHandle,
    last_scroll: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct TabHover {
    target: Option<EntityId>,
    transition: Option<((Pixels, Pixels), Instant)>,
    pub(crate) painted: Rc<Cell<Option<(Pixels, Pixels)>>>,
    painted_pinned: Rc<Cell<bool>>,
}

pub(crate) struct TabReorder {
    offsets: HashMap<EntityId, Pixels>,
    started: Instant,
}

const TAB_RADIUS: Pixels = px(6.);

fn connected_tab(active: bool, surface: Hsla, outline: Hsla) -> Div {
    // Reserve identical space for the outline so switching tabs never moves the label.
    div()
        .border_t_1()
        .border_l_1()
        .border_r_1()
        .rounded_t(TAB_RADIUS)
        .border_color(outline.opacity(0.))
        .when(active, |tab| tab.bg(surface).border_color(outline))
}

fn update_hover<T: Copy + Eq>(target: &mut Option<T>, id: T, hovered: bool) -> bool {
    if hovered == (*target == Some(id)) {
        return false;
    }
    *target = hovered.then_some(id);
    true
}

impl TabReorder {
    const DURATION: Duration = Duration::from_millis(150);

    fn remaining(&self) -> f32 {
        (1. - self.started.elapsed().as_secs_f32() / Self::DURATION.as_secs_f32())
            .max(0.)
            .powi(3)
    }
}

fn animation_phase(started: Instant, duration: Duration, now: Instant) -> Option<f32> {
    let elapsed = now.saturating_duration_since(started);
    (elapsed < duration).then(|| elapsed.as_secs_f32() / duration.as_secs_f32())
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The drag preview is painted only while dragging. Keep scrolling even
        // when the pointer stays still, without a timer surviving the drop.
        let strip = self.scroll.bounds();
        let cursor = window.mouse_position();
        let edge = px(32.).min(strip.size.width * 0.5);
        let pressure = if strip.contains(&cursor) {
            let left = (edge - (cursor.x - strip.left())).max(px(0.));
            let right = (edge - (strip.right() - cursor.x)).max(px(0.));
            left - right
        } else {
            px(0.)
        };
        let last = self.last_scroll.take();
        if pressure != px(0.) {
            // Preserve the original speed at 60 Hz. Slow frames can catch up,
            // but a single frame must not skip the visible drop zone.
            let now = Instant::now();
            let elapsed = last.map_or(1. / 60., |time| now.duration_since(time).as_secs_f32());
            let limit = (strip.size.width - edge * 2.).max(px(0.)).min(px(80.));
            let step = (pressure * (30. * elapsed)).clamp(-limit, limit);
            let mut offset = self.scroll.offset();
            let next = (offset.x + step).clamp(-self.scroll.max_offset().x, px(0.));
            if next != offset.x {
                self.last_scroll = Some(now);
                offset.x = next;
                self.scroll.set_offset(offset);
                window.on_next_frame(|window, _| window.refresh());
            }
        }
        div()
            .px(ui::space::MD)
            .py(ui::density(cx).control_gap())
            .bg(cx.theme().tab_active)
            .text_color(cx.theme().tab_active_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .child(self.title.clone())
    }
}

impl Workspace {
    pub(super) fn animate_tab_reorder(&mut self, source: usize, destination: usize, cx: &App) {
        if !appearance::TabAnimation::motion_allowed(cx) {
            self.tab_reorder = None;
            return;
        }
        let (scroll, from_index) = self.tab_scroll_slot(source);
        let (_, to_index) = self.tab_scroll_slot(destination);
        let (Some(from), Some(to)) = (
            scroll.bounds_for_item(from_index),
            scroll.bounds_for_item(to_index),
        ) else {
            return;
        };
        let (moved, neighbor) = if source < destination {
            (from.right() - to.right(), from.size.width)
        } else {
            (from.left() - to.left(), -from.size.width)
        };
        let mut offsets = HashMap::new();
        if let Some(previous) = self.tab_reorder.take() {
            let remaining = previous.remaining();
            if remaining > 0. {
                offsets.extend(
                    previous
                        .offsets
                        .into_iter()
                        .map(|(id, offset)| (id, offset * remaining)),
                );
            }
        }
        let moved_tab = self.tabs[source].id();
        for tab in &self.tabs[source.min(destination)..=source.max(destination)] {
            let id = tab.id();
            let delta = if id == moved_tab { moved } else { neighbor };
            *offsets.entry(id).or_insert(px(0.)) += delta;
        }
        self.tab_reorder = Some(TabReorder {
            offsets,
            started: Instant::now(),
        });
    }

    pub(crate) fn tab_switcher_items(
        mut menu: PopupMenu,
        tabs: &[(EntityId, String)],
        active: usize,
        workspace: &WeakEntity<Self>,
    ) -> PopupMenu {
        for (index, (id, title)) in tabs.iter().enumerate() {
            let id = *id;
            let workspace = workspace.clone();
            menu = menu.item(
                PopupMenuItem::new(format!("{}  {}", index + 1, title))
                    .checked(index == active)
                    .on_click(move |_, window, cx| {
                        let _ = workspace.update(cx, |workspace, cx| {
                            if let Some(index) =
                                workspace.tabs.iter().position(|tab| tab.id() == id)
                            {
                                if workspace.profiles_open {
                                    workspace.toggle_profiles(window, cx);
                                }
                                workspace.select_tab(index, window, cx);
                            }
                        });
                    }),
            );
        }
        menu.scrollable(true)
    }

    pub(crate) fn title_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use appearance::TabAnimation;

        let spacing = cx.theme().spacing_tokens();
        use settings::tab_motion::TabMotionSettings;

        let tab_animation = *cx.global::<TabAnimation>();
        let tab_motion = *cx.global::<TabMotionSettings>();
        let frame_time = Instant::now();
        let window_active = window.is_window_active();
        let animate_tab = window_active && TabAnimation::motion_allowed(cx);
        let animate_effect =
            window_active && !cx.reduce_motion() && tab_animation != TabAnimation::Off;
        let reordering = self
            .tab_reorder
            .as_ref()
            .filter(|_| animate_tab)
            .and_then(|reorder| {
                let remaining = reorder.remaining();
                (remaining > 0.).then_some((reorder, remaining))
            });
        let ripple = self
            .new_tab_ripple
            .filter(|_| animate_tab)
            .and_then(|started| animation_phase(started, Duration::from_millis(240), frame_time));
        let outline = cx.theme().title_bar_border;
        let surface = cx.theme().background;
        let radius = TAB_RADIUS;
        // Keep the strip line continuous right up to both sides of the active tab.
        let strip_width = (window.viewport_size().width - px(330.)).max(px(0.));
        let pinned_count = self.pinned_tab_count();
        let regular_count = self.tabs.len() - pinned_count;
        let pinned_limit = if regular_count == 0 {
            strip_width
        } else {
            strip_width * 0.45
        };
        let pinned_width = px(132.).min(pinned_limit);
        let wanted_pinned = pinned_width * pinned_count as f32;
        let pinned_extent = wanted_pinned.min(pinned_limit);
        let regular_extent = strip_width - pinned_extent;
        let regular_width = px(180.);
        let overflow = self.tabs.len() > 1
            && (wanted_pinned > pinned_extent
                || regular_width * regular_count as f32 > regular_extent);
        let strip = |id, width, scroll: &ScrollHandle| {
            div()
                .id(id)
                .flex()
                .h_full()
                .min_w_0()
                .flex_shrink(0.)
                .max_w(width)
                .overflow_x_scroll()
                .track_scroll(scroll)
        };
        let mut pinned_tabs = strip("pinned-tabs", pinned_extent, &self.pinned_tab_scroll);
        let mut tabs = strip("regular-tabs", regular_extent, &self.tab_scroll);
        let workspace = cx.weak_entity();
        let hover_target = self.tab_hover.target.filter(|_| reordering.is_none());
        let mut needs_frame = reordering.is_some() || ripple.is_some();
        let mut hover_index = None;
        for (index, tab) in self.tabs.iter().enumerate() {
            let id = tab.id();
            let pinned = index < pinned_count;
            let tab_width = if pinned { pinned_width } else { regular_width };
            let scroll_lane = if pinned {
                &self.pinned_tab_scroll
            } else {
                &self.tab_scroll
            };
            let label = SharedString::from(tab.title().to_owned());
            if hover_target == Some(id) {
                hover_index = Some(index);
            }
            let title_scroll =
                window.use_keyed_state(("tab-title", id), cx, |_, _| ScrollHandle::new());
            let scroll = title_scroll.read(cx).clone();
            let title = div().flex_none().whitespace_nowrap().child(label.clone());
            let title = if hover_target == Some(id) && animate_tab && scroll.max_offset().x > px(0.)
            {
                let distance = f32::from(scroll.max_offset().x);
                let duration = Duration::from_secs_f32(1.2 + distance / 40.);
                let handle = scroll.clone();
                title
                    .with_animation(
                        ("title-scroll", id),
                        Animation::new(duration).repeat(),
                        move |title, phase| {
                            let progress =
                                ((phase * duration.as_secs_f32() - 0.6) * 40.).clamp(0., distance);
                            handle.set_offset(point(px(-progress), px(0.)));
                            title
                        },
                    )
                    .into_any_element()
            } else {
                if scroll.offset().x != px(0.) {
                    scroll.set_offset(point(px(0.), px(0.)));
                }
                title.into_any_element()
            };
            let active = index == self.active;
            let terminal = tab
                .terminal()
                .and_then(|tab| {
                    let dock = tab.dock.read(cx);
                    terminal_target(dock, window, cx, tab.last_focus.as_ref())
                        .and_then(|(_, id, _)| dock.panel(id))
                })
                .and_then(|panel| panel.view().downcast::<TerminalView>().ok());
            let terminal = terminal.as_ref().map(|terminal| terminal.read(cx));
            let ssh_state = tab.terminal().and_then(|tab| tab.ssh_state(cx));
            let disconnected = terminal.is_some_and(TerminalView::is_disconnected)
                || ssh_state == Some(SshTabState::Disconnected);
            let description = match (pinned, ssh_state) {
                (true, Some(state)) => Some(format!("Pinned Â· {}", state.label())),
                (true, None) => Some("Pinned".into()),
                (false, Some(state)) => Some(state.label().into()),
                (false, None) if disconnected => Some("Disconnected".into()),
                _ => None,
            };
            let tooltip = description
                .as_ref()
                .map(|detail| format!("{label} Â· {detail}"));
            let reconnect = terminal
                .filter(|_| animate_tab && !disconnected)
                .and_then(TerminalView::ssh_reconnected_at)
                .and_then(|started| {
                    animation_phase(started, Duration::from_millis(500), frame_time)
                });
            needs_frame |= reconnect.is_some();
            let offset = reordering
                .and_then(|(reorder, remaining)| {
                    reorder.offsets.get(&id).map(|offset| *offset * remaining)
                })
                .unwrap_or(px(0.));
            let accent = if disconnected {
                cx.theme().danger
            } else {
                cx.theme().ring
            };
            let item =
                // Keep the layout slot still while the tab slides into it.
                div().flex().h_full().pt(ui::space::XS).flex_none().child(
                    connected_tab(active, surface, if disconnected { accent } else { outline })
                        .id(("workspace-tab", id))
                        .role(Role::Tab)
                        .aria_label(label.clone())
                        .aria_selected(active)
                        .when_some(description, |tab, description| tab.aria_description(description))
                        .when_some(tooltip, |tab, tooltip| {
                            tab.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                        })
                        .group("workspace-tab")
                        .relative()
                        .left(offset)
                        .flex()
                        .items_center()
                        .occlude()
                        .h_full()
                        .flex_none()
                        .w(tab_width)
                        .px(spacing.xs)
                        .gap(spacing.xs)
                        .when(!active, |tab| {
                            tab.hover(|style| style.bg(cx.theme().secondary_hover))
                        })
                        .body_text(cx)
                        .cursor_pointer()
                        .tab_index(0)
                        .on_hover(cx.listener(move |workspace, hovered: &bool, _, cx| {
                            let hover = &mut workspace.tab_hover;
                            if update_hover(&mut hover.target, id, *hovered) {
                                if *hovered {
                                    hover.transition = (hover.painted_pinned.get() == pinned)
                                        .then(|| hover.painted.get())
                                        .flatten()
                                        .map(|from| (from, Instant::now()));
                                }
                                cx.notify();
                            }
                        }))
                        .active(|style| style.bg(cx.theme().secondary_active))
                        .focus_visible(|style| style.border_color(cx.theme().ring))
                        .text_color(if disconnected {
                            accent
                        } else if active {
                            cx.theme().tab_active_foreground
                        } else {
                            cx.theme().tab_foreground
                        })
                        .map(|tab| {
                            if !active {
                                return tab;
                            }
                            let border = div().absolute().inset_0().mx(radius);
                            if animate_effect {
                                tab.child(border.with_animation(
                                    (tab_animation.label(), id),
                                    tab_animation.animation(tab_motion),
                                    move |border, phase| {
                                        border.child(tab_animation.effect(
                                            phase,
                                            accent,
                                            tab_motion.scale(),
                                            tab_motion.top,
                                        ))
                                    },
                                ))
                            } else if tab_animation == TabAnimation::FastLine {
                                tab.child(border.child(tab_animation.effect(
                                    0.25,
                                    accent,
                                    tab_motion.scale(),
                                    tab_motion.top,
                                )))
                            } else {
                                tab
                            }
                        })
                        .when_some(reconnect, |tab, phase| {
                            let glow = (std::f32::consts::PI * phase).sin();
                            tab.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .border_2()
                                    .border_color(cx.theme().success.opacity(glow)),
                            )
                        })
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_drag(
                            DraggedTab {
                                id,
                                pinned,
                                title: label,
                                scroll: scroll_lane.clone(),
                                last_scroll: None,
                            },
                            |drag, _, _, cx| cx.new(|_| drag.clone()),
                        )
                        .drag_over::<DraggedTab>(move |style, drag, _, cx| {
                            if drag.pinned == pinned {
                                style.bg(cx.theme().tab_active.blend(cx.theme().ring.opacity(0.25)))
                            } else {
                                style
                            }
                        })
                        .on_drop(cx.listener(move |workspace, drag: &DraggedTab, _, cx| {
                            workspace.move_tab(drag.id, index, cx);
                        }))
                        .on_click(cx.listener(move |workspace, _, window, cx| {
                            workspace.select_tab(index, window, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |workspace, _, window, cx| {
                                workspace.close_tab(index, window, cx)
                            }),
                        )
                        .when(disconnected && ssh_state.is_none(), |tab| {
                            tab.child(div().size(spacing.xs).flex_none().rounded_full().bg(accent))
                        })
                        .children(tab.terminal().map(|tab| {
                            let color = match &tab.profile.transport {
                                Transport::Local { .. } => cx.theme().ring,
                                Transport::Ssh(_) => cx.theme().success,
                                Transport::Serial { .. } | Transport::Telnet { .. } => {
                                    cx.theme().warning
                                }
                            };
                            div()
                                .size(px(18.))
                                .flex_none()
                                .rounded(ui::tokens::CONTROL_RADIUS)
                                .bg(color.opacity(0.18))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    if pinned {
                                        Icon::default().path("icons/pin.svg")
                                    } else {
                                        appearance::profile_icon(&tab.profile.transport)
                                    }.size(px(14.)),
                                )
                        }))
                        .when_some(ssh_state, |tab, state| tab.child(ssh_tab_badge(state, cx)))
                        .child(
                            div()
                                .id(("title-clip", id))
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .overflow_x_hidden()
                                .track_scroll(&scroll)
                                .child(title),
                        )
                        .when(!pinned || tab_width >= px(104.), |tab| tab.child(
                            div()
                                .flex_none()
                                .opacity(if active { 1. } else { 0. })
                                .group_hover("workspace-tab", |style| style.opacity(1.))
                                .child(
                                    ui::button(("close-workspace-tab", index))
                                        .ghost()
                                        .xsmall()
                                        .icon(Icon::default().path("icons/close.svg"))
                                        .tab_stop(active)
                                        .tooltip_with_action(
                                            "Close tab",
                                            &CloseTab,
                                            Some("Workspace"),
                                        )
                                        .accessibility_label("Close tab")
                                        .on_click(cx.listener(move |workspace, _, window, cx| {
                                            cx.stop_propagation();
                                            workspace.close_tab(index, window, cx);
                                        })),
                                ),
                        ))
                        .map(|element| {
                            if tab.terminal().is_some() {
                                let workspace = workspace.clone();
                                element.context_menu(move |menu, _, cx| {
                                    Self::session_tab_menu(menu, id, &workspace, cx)
                                }).into_any_element()
                            } else {
                                element.into_any_element()
                            }
                        }),
                );
            if pinned {
                pinned_tabs = pinned_tabs.child(item);
            } else {
                tabs = tabs.child(item);
            }
        }
        if needs_frame {
            window.request_animation_frame();
        }
        if let Some(index) = hover_index {
            let pinned = index < pinned_count;
            let (scroll, slot) = self.tab_scroll_slot(index);
            let scroll = scroll.clone();
            let transition = self.tab_hover.transition.filter(|_| animate_tab);
            let painted = self.tab_hover.painted.clone();
            let painted_pinned = self.tab_hover.painted_pinned.clone();
            let color = cx.theme().ring.opacity(0.65);
            let active_index = self.active;
            let underline = canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let Some(tab) = scroll.bounds_for_item(slot) else {
                        return;
                    };
                    let strip = scroll.bounds();
                    let target = (tab.left() - strip.left(), tab.size.width);
                    let (left, width) = if let Some(((left, width), started)) = transition {
                        let progress = (started.elapsed().as_secs_f32() / 0.11).min(1.);
                        if progress < 1. {
                            window.request_animation_frame();
                        }
                        let eased = 1. - (1. - progress).powi(3);
                        (
                            left + (target.0 - left) * eased,
                            width + (target.1 - width) * eased,
                        )
                    } else {
                        target
                    };
                    painted.set(Some((left, width)));
                    painted_pinned.set(pinned);
                    let left = strip.left() + scroll.offset().x + left;
                    let right = (left + width).min(strip.right());
                    let left = left.max(strip.left());
                    // Keep the hover stroke clear of the curved shoulders.
                    let inset = if index == active_index {
                        radius
                    } else {
                        px(0.)
                    };
                    let left = left + inset;
                    let right = right - inset;
                    if right > left {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(left, appearance::tab_effect_y(&strip, px(2.))),
                                size(right - left, px(2.)),
                            ),
                            color,
                        ));
                    }
                },
            )
            .absolute()
            .inset_0();
            if pinned {
                pinned_tabs = pinned_tabs.child(underline);
            } else {
                tabs = tabs.child(underline);
            }
        } else {
            self.tab_hover.painted.set(None);
        }
        let button = |id, label: &'static str, icon: Icon| {
            ui::button(id)
                .ghost()
                .icon(icon)
                .tooltip(label)
                .accessibility_label(label)
        };
        // The title bar owns the divider under both tabs and window controls.
        // Let the active tab cover its segment of the one-pixel border.
        TitleBar::new().h(px(32.)).pl_0().child(
            div()
                .flex()
                .items_center()
                .w_full()
                .h(px(32.))
                .mb(px(-1.))
                .min_w_0()
                .relative()
                .child(
                    div()
                        .id("shared-tabs")
                        .role(Role::TabList)
                        .aria_label("Workspace tabs")
                        .flex()
                        .h_full()
                        .min_w_0()
                        .flex_none()
                        .when(pinned_count > 0, |strip| strip.child(pinned_tabs))
                        .child(tabs),
                )
                .child(
                    connections_smoke::track(div(), "launcher", 1, cx)
                        .id("workspace-controls")
                        .occlude()
                        .capture_any_mouse_down(cx.listener(|workspace, _, window, cx| {
                            workspace.remember_focus(window, cx);
                        }))
                        .h_full()
                        .flex()
                        .items_center()
                        .flex_none()
                        .gap(ui::space::XS)
                        .px(ui::space::XS)
                        .when(overflow, |controls| {
                            controls
                                .child(
                                    button(
                                        "previous-tab",
                                        "Previous tab (Shift-click for first)",
                                        Icon::new(IconName::ChevronLeft),
                                    )
                                    .on_click(cx.listener(
                                        |workspace, _, window, cx| {
                                            if window.modifiers().shift {
                                                workspace.select_tab(0, window, cx);
                                            } else {
                                                workspace.cycle_tab(false, window, cx);
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        "next-tab",
                                        "Next tab (Shift-click for last)",
                                        Icon::new(IconName::ChevronRight),
                                    )
                                    .on_click(cx.listener(
                                        |workspace, _, window, cx| {
                                            if window.modifiers().shift {
                                                workspace.select_tab(
                                                    workspace.tabs.len().saturating_sub(1),
                                                    window,
                                                    cx,
                                                );
                                            } else {
                                                workspace.cycle_tab(true, window, cx);
                                            }
                                        },
                                    )),
                                )
                        })
                        .child(
                            div()
                                .relative()
                                .child(
                                    button(
                                        "new-tab",
                                        "New tab",
                                        Icon::default().path(appearance::NEW_TAB),
                                    )
                                    .tooltip_with_action("New tab", &NewTab, Some("Workspace"))
                                    .on_click(cx.listener(
                                        |workspace, _, window, cx| {
                                            workspace.open_default_profile(None, window, cx);
                                        },
                                    )),
                                )
                                .when_some(ripple, |button, phase| {
                                    button.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                div()
                                                    .size(px(9. + 24. * phase))
                                                    .flex_none()
                                                    .rounded_full()
                                                    .border_1()
                                                    .border_color(
                                                        cx.theme().ring.opacity(0.8 * (1. - phase)),
                                                    ),
                                            ),
                                    )
                                }),
                        )
                        .child(self.quick_launch_menu(cx)),
                )
                .child(
                    div()
                        .id("titlebar-drag-region")
                        .flex_1()
                        .min_w(px(12.))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
                .child(
                    div()
                        .id("split-controls")
                        .occlude()
                        .capture_any_mouse_down(cx.listener(|workspace, _, window, cx| {
                            workspace.remember_focus(window, cx);
                        }))
                        .h_full()
                        .flex()
                        .items_center()
                        .flex_none()
                        .gap(ui::space::XS)
                        .px(ui::space::XS)
                        .when(
                            crate::settings::tab::feature_enabled(
                                crate::settings::tab::QUICK_SWITCHER,
                                cx,
                            ),
                            |bar| {
                                bar.child(
                                    button(
                                        "quick-switcher",
                                        "Quick switcher",
                                        Icon::new(IconName::Search),
                                    )
                                    .tooltip_with_action(
                                        "Quick switcher",
                                        &OpenQuickSwitcher,
                                        Some("Workspace"),
                                    )
                                    .on_click(cx.listener(
                                        |workspace, _, window, cx| {
                                            workspace.open_quick_switcher(window, cx);
                                        },
                                    )),
                                )
                            },
                        )
                        .child(
                            button("profiles", "Settings", Icon::new(IconName::Settings)).on_click(
                                cx.listener(|workspace, _, window, cx| {
                                    workspace.open_settings(window, cx)
                                }),
                            ),
                        )
                        .child(
                            button(
                                "split-right",
                                "Split right",
                                Icon::new(IconName::PanelRight),
                            )
                            .tooltip_with_action("Split right", &SplitRight, Some("Workspace"))
                            .on_click(cx.listener(
                                |workspace, _, window, cx| {
                                    workspace.open_default_profile(
                                        Some(Placement::Right),
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            button("split-down", "Split down", Icon::new(IconName::PanelBottom))
                                .tooltip_with_action("Split down", &SplitDown, Some("Workspace"))
                                .on_click(cx.listener(|workspace, _, window, cx| {
                                    workspace.open_default_profile(
                                        Some(Placement::Bottom),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
    }
}

fn ssh_tab_badge(state: SshTabState, cx: &App) -> Icon {
    let (icon, color) = match state {
        SshTabState::Connected => (IconName::CircleCheck, cx.theme().success),
        SshTabState::Connecting => (IconName::LoaderCircle, cx.theme().muted_foreground),
        SshTabState::Reconnecting => (IconName::RefreshCw, cx.theme().warning),
        SshTabState::Disconnected => (IconName::CircleX, cx.theme().danger),
        SshTabState::AwaitingAction => (IconName::CircleAlert, cx.theme().warning),
    };
    Icon::new(icon).size(px(14.)).flex_none().text_color(color)
}

#[cfg(test)]
#[path = "../../../tests/unit/tab_redraw.rs"]
mod redraw_tests;
