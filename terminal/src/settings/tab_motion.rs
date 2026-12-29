//! Shared active-tab animation preferences and inline controls.

use crate::ui::RelayStyle as _;
use crate::*;
use appearance::TabAnimation;
use gpui_component::slider::{Slider, SliderEvent, SliderState};

#[path = "../../../tests/smoke/tab_motion.rs"]
pub(crate) mod smoke;

// Retain the old preference path so saved Wave values become the shared values.
const PREFERENCE: &str = "wave-settings.json";
const MIN: u16 = 50;
const MAX_SIZE: u16 = 150;
const MAX_SPEED: u16 = 200;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct TabMotionSettings {
    pub(crate) effect: Option<TabAnimation>,
    pub(crate) top: bool,
    size: u16,
    speed: u16,
}

impl Default for TabMotionSettings {
    fn default() -> Self {
        Self {
            effect: None,
            top: false,
            size: 100,
            speed: 100,
        }
    }
}

impl Global for TabMotionSettings {}

impl TabMotionSettings {
    pub(crate) fn load() -> gpui_kit::Result<Self> {
        let settings: Self = read_json(&preference_path(PREFERENCE)?)?;
        Ok(Self {
            effect: settings.effect,
            top: settings.top,
            size: settings.size.clamp(MIN, MAX_SIZE),
            speed: settings.speed.clamp(MIN, MAX_SPEED),
        })
    }

    pub(crate) fn scale(self) -> f32 {
        f32::from(self.size) / 100.
    }

    pub(crate) fn duration(self, base_millis: u64) -> Duration {
        Duration::from_millis(base_millis * 100 / u64::from(self.speed))
    }
}

pub(crate) struct TabMotionSliders {
    path: Option<PathBuf>,
    save_error: Option<String>,
    effect: TabAnimation,
    top: bool,
    size: Entity<SliderState>,
    speed: Entity<SliderState>,
}

impl TabMotionSliders {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let settings = *cx.global::<TabMotionSettings>();
        let effect = *cx.global::<TabAnimation>();
        let size = cx.new(|_| {
            SliderState::new()
                .min(f32::from(MIN))
                .max(f32::from(MAX_SIZE))
                .step(5.)
                .default_value(f32::from(settings.size))
        });
        let speed = cx.new(|_| {
            SliderState::new()
                .min(f32::from(MIN))
                .max(f32::from(MAX_SPEED))
                .step(5.)
                .default_value(f32::from(settings.speed))
        });
        for slider in [&size, &speed] {
            cx.subscribe(slider, |view, _, event: &SliderEvent, cx| match event {
                SliderEvent::Change(_) => cx.notify(),
                SliderEvent::Release(_) => view.save(cx),
            })
            .detach();
        }
        Self {
            path: None,
            save_error: None,
            effect,
            top: settings.top,
            size,
            speed,
        }
    }

    fn settings(&self, cx: &App) -> TabMotionSettings {
        TabMotionSettings {
            effect: Some(self.effect),
            top: self.top,
            size: self.size.read(cx).value().end() as u16,
            speed: self.speed.read(cx).value().end() as u16,
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        let result = self
            .path
            .clone()
            .map_or_else(|| preference_path(PREFERENCE), Ok)
            .and_then(|path| {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                write_json(&path, &settings)
            });
        self.save_error = result
            .err()
            .map(|error| format!("Could not save tab animation settings: {error}"));
        if self.save_error.is_none() {
            cx.set_global(settings);
            cx.set_global(self.effect);
            cx.refresh_windows();
        }
        cx.notify();
    }
}

impl Render for TabMotionSliders {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings(cx);
        let accent = cx.theme().ring;
        let effect = self.effect;
        let controls = cx.entity().downgrade();
        let row = |label: &'static str,
                   description: &'static str,
                   percentage: u16,
                   state: &Entity<SliderState>,
                   cx: &App| {
            ui::setting_row(
                cx,
                label,
                description,
                div()
                    .w(px(208.))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(ui::space::SM)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Slider::new(state).w_full().accessibility_label(label)),
                    )
                    .child(
                        div()
                            .w(px(44.))
                            .text_right()
                            .caption_text()
                            .child(format!("{percentage}%")),
                    ),
            )
        };
        ui::preference_stack()
            .children(
                self.save_error
                    .clone()
                    .map(|message| ui::error_text(cx).child(message)),
            )
            .child(ui::setting_row(
                cx,
                "Active tab animation",
                "",
                connections_smoke::track(div(), "tab animation effect", 0, cx).child(
                    ui::button("tab-motion-effect")
                        .outline()
                        .label(effect.label())
                        .icon(Icon::new(IconName::ChevronDown))
                        .accessibility_label(format!("Effect, {}", effect.label()))
                        .dropdown_menu(move |mut menu, _, _| {
                            for option in TabAnimation::ALL {
                                let controls = controls.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(option.label())
                                        .checked(effect == option)
                                        .on_click(move |_, _, cx| {
                                            let _ = controls.update(cx, |view, cx| {
                                                view.effect = option;
                                                view.save(cx);
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                ),
            ))
            .when(effect != TabAnimation::Off, |panel| {
                panel.child(
                    div()
                        .h(px(28.))
                        .overflow_hidden()
                        .rounded(ui::tokens::CONTROL_RADIUS)
                        .bg(cx.theme().tab_active)
                        .map(|preview| {
                            if !cx.reduce_motion() {
                                preview
                                    .with_animation(
                                        ("tab-motion-preview", effect as usize),
                                        effect.animation(settings),
                                        move |preview, phase| {
                                            preview.child(effect.effect(
                                                phase,
                                                accent,
                                                settings.scale(),
                                                settings.top,
                                            ))
                                        },
                                    )
                                    .into_any_element()
                            } else {
                                let phase = if effect == TabAnimation::Lightning {
                                    0.12
                                } else {
                                    0.5
                                };
                                preview
                                    .child(effect.effect(
                                        phase,
                                        accent,
                                        settings.scale(),
                                        settings.top,
                                    ))
                                    .into_any_element()
                            }
                        }),
                )
            })
            .child(ui::setting_row(
                cx,
                "Effect position",
                "",
                ui::button("tab-motion-position")
                    .outline()
                    .label(if settings.top { "Top" } else { "Bottom" })
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.top = !view.top;
                        view.save(cx);
                    })),
            ))
            .child(row("Size", "", settings.size, &self.size, cx))
            .child(row("Speed", "", settings.speed, &self.speed, cx))
    }
}
