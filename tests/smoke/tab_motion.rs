use super::*;

pub(crate) async fn verify(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    use appearance::TabAnimation;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join(PREFERENCE);
    let (previous_motion, previous_effect) = cx.update(|_, cx| {
        let previous = cx.reduce_motion();
        let effect = *cx.global::<TabAnimation>();
        cx.set_reduce_motion(true);
        (previous, effect)
    })?;
    let (tab, controls) = cx.update(|window, cx| {
        workspace.update(cx, |view, cx| view.open_settings(window, cx));
        let view = workspace.read(cx);
        let WorkspaceTab::Settings(tab) = &view.tabs[view.active] else {
            anyhow::bail!("Settings did not open as a tab");
        };
        anyhow::ensure!(
            view.snapshot(cx).tabs.len() < view.tabs.len(),
            "Settings appeared in the saved workspace"
        );
        let tab = tab.clone();
        let controls = tab.read(cx).motion.clone();
        controls.update(cx, |view, _| view.path = Some(path.clone()));
        Ok::<_, anyhow::Error>((tab, controls))
    })??;
    settings::tab::smoke::verify_settings_layout(workspace, &tab, cx).await?;
    settings::tab::smoke::verify_search(&tab, cx).await?;
    for (effect, keys, size, speed) in [
        (
            TabAnimation::Fire,
            &["down", "down", "down", "enter"][..],
            135,
            75,
        ),
        (
            TabAnimation::Lightning,
            &["down", "down", "down", "down", "enter"][..],
            110,
            125,
        ),
    ] {
        crate::workspace_smoke::painted(cx).await?;
        crate::connections_smoke::click(cx, "tab animation effect").await?;
        crate::connections_smoke::press(cx, keys).await?;
        crate::workspace_smoke::painted(cx).await?;
        let saved: TabMotionSettings = read_json(&path)?;
        anyhow::ensure!(
            saved.effect == Some(effect)
                && cx.update(|_, cx| *cx.global::<TabAnimation>())? == effect,
            "Effect selection did not apply and persist immediately"
        );
        cx.update(|window, cx| {
            let view = controls.read(cx);
            let sliders = [(view.size.clone(), size), (view.speed.clone(), speed)];
            for (slider, value) in sliders {
                slider.update(cx, |state, cx| {
                    state.set_value(f32::from(value), window, cx);
                    cx.emit(SliderEvent::Release(state.value()));
                });
            }
        })?;
        crate::workspace_smoke::painted(cx).await?;
        let current = cx.update(|_, cx| *cx.global::<TabMotionSettings>())?;
        let saved: TabMotionSettings = read_json(&path)?;
        anyhow::ensure!(
            [current, saved]
                .iter()
                .all(|item| item.effect == Some(effect)
                    && item.size == size
                    && item.speed == speed),
            "Slider release did not apply and save tab motion"
        );
    }
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| view.close_tab(view.active, window, cx));
        cx.set_global(previous_effect);
        cx.set_global(TabMotionSettings::default());
        cx.set_reduce_motion(previous_motion);
        window.refresh();
    })?;
    println!("GPUI tab effect selection and slider releases saved automatically");
    Ok(())
}
