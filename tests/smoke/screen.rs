//! Opt-in Windows desktop checks. Keep captures in memory and sample only Relay's client area.
use super::*;
use anyhow::{Context as _, ensure};
use appearance::TabAnimation;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        GetDC, GetPixel, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
    },
    UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow},
};

#[derive(Default)]
pub(crate) struct ScreenFixture {
    pub(crate) reference: Cell<bool>,
    pub(crate) missing: Cell<bool>,
    pub(super) pane: Cell<Option<Bounds<Pixels>>>,
    pub(super) status: Cell<Option<Bounds<Pixels>>>,
}

impl Global for ScreenFixture {}

struct Capture {
    dc: HDC,
    bitmap: HGDIOBJ,
    previous: HGDIOBJ,
    scale: f32,
    width: i32,
    height: i32,
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: restore the original bitmap before freeing our private GDI objects.
        unsafe {
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Capture {
    fn read(window: &Window) -> anyhow::Result<Self> {
        let handle =
            HasWindowHandle::window_handle(window).map_err(|error| anyhow::anyhow!("{error}"))?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            anyhow::bail!("Pixel checks require a Windows desktop");
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let mut origin = POINT::default();
        let mut rect = RECT::default();
        // SAFETY: the window is alive throughout this synchronous capture. No
        // drawing contexts or bitmap references escape the current UI thread.
        unsafe {
            ensure!(
                GetForegroundWindow() == hwnd,
                "Keep Relay in the foreground during pixel checks"
            );
            GetClientRect(hwnd, &mut rect)?;
            ensure!(
                ClientToScreen(hwnd, &mut origin).as_bool(),
                "Missing client origin"
            );
            let screen = GetDC(None);
            ensure!(!screen.0.is_null(), "Could not read the desktop");
            let result = (|| {
                let dc = CreateCompatibleDC(Some(screen));
                ensure!(!dc.0.is_null(), "Could not create capture DC");
                let bitmap = CreateCompatibleBitmap(screen, rect.right, rect.bottom);
                if bitmap.0.is_null() {
                    let _ = DeleteDC(dc);
                    anyhow::bail!("Could not create desktop bitmap");
                }
                let bitmap = HGDIOBJ(bitmap.0);
                let previous = SelectObject(dc, bitmap);
                let capture = Self {
                    dc,
                    bitmap,
                    previous,
                    scale: window.scale_factor(),
                    width: rect.right,
                    height: rect.bottom,
                };
                ensure!(!previous.0.is_null(), "Could not select desktop bitmap");
                BitBlt(
                    dc,
                    0,
                    0,
                    rect.right,
                    rect.bottom,
                    Some(screen),
                    origin.x,
                    origin.y,
                    SRCCOPY,
                )?;
                Ok::<_, anyhow::Error>(capture)
            })();
            let _ = ReleaseDC(None, screen);
            result
        }
    }

    fn device(&self, value: Pixels) -> i32 {
        (f32::from(value) * self.scale).round() as i32
    }

    fn pixel(&self, x: i32, y: i32) -> u32 {
        // SAFETY: the selected bitmap is owned by this capture for the whole read.
        unsafe { GetPixel(self.dc, x, y).0 }
    }

    fn crop(&self, area: Bounds<Pixels>) -> anyhow::Result<Vec<u32>> {
        let (left, right) = (self.device(area.left()), self.device(area.right()));
        let (top, bottom) = (self.device(area.top()), self.device(area.bottom()));
        ensure!(
            left >= 0
                && top >= 0
                && right <= self.width
                && bottom <= self.height
                && right > left
                && bottom > top,
            "Invalid screen region {area:?}"
        );
        Ok((top..bottom)
            .flat_map(|y| (left..right).map(move |x| self.pixel(x, y)))
            .collect())
    }
}

async fn capture(cx: &mut AsyncWindowContext) -> anyhow::Result<Capture> {
    painted(cx).await?;
    // Allow the compositor to present the requested frame.
    cx.background_executor()
        .timer(Duration::from_millis(45))
        .await;
    cx.update(|window, _| Capture::read(window))?
}

fn check_edges(image: &Capture, pane: Bounds<Pixels>) -> anyhow::Result<()> {
    let l = image.device(pane.left());
    let r = image.device(pane.right()) - 1;
    let t = image.device(pane.top());
    let b = image.device(pane.bottom()) - 1;
    ensure!(
        l >= 0 && t >= 0 && r < image.width && b < image.height,
        "Clipped terminal canvas"
    );
    // A focus ring covers a whole edge. Ignore individual terminal glyphs and the cursor.
    for (edge, x, y, dx, dy, length, ix, iy) in [
        ("left", l, t, 0, 1, b - t, 3, 0),
        ("right", r, t, 0, 1, b - t, -3, 0),
        ("top", l, t, 1, 0, r - l, 0, 3),
        ("bottom", l, b, 1, 0, r - l, 0, -3),
    ] {
        let same = (1..=40)
            .filter(|i| {
                let offset = i * length / 41;
                let (x, y) = (x + dx * offset, y + dy * offset);
                image.pixel(x, y) == image.pixel(x + ix, y + iy)
            })
            .count();
        ensure!(
            same >= 20,
            "Unexpected {edge} outline on the terminal ({same}/40 samples match the interior)"
        );
    }
    Ok(())
}

pub(super) async fn check(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (previous, motion) = cx.update(|window, cx| {
        let previous = cx.try_global::<TabAnimation>().copied().unwrap_or_default();
        let motion = cx.reduce_motion();
        cx.set_global(ScreenFixture::default());
        cx.set_global(TabAnimation::Off);
        cx.set_reduce_motion(false);
        workspace.update(cx, |view, cx| view.select_tab(1, window, cx));
        window.refresh();
        (previous, motion)
    })?;
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    let baseline = capture(cx).await?;
    let (active, idle, pane, status) = cx.update(|_, cx| {
        let view = workspace.read(cx);
        let scroll = &view.tab_scroll;
        let tab = |index: usize| -> anyhow::Result<_> {
            let mut bounds = scroll
                .bounds_for_item(index)
                .context("Missing visible tab")?;
            bounds.origin += scroll.offset();
            Ok(bounds)
        };
        let fixture = cx.global::<ScreenFixture>();
        Ok::<_, anyhow::Error>((
            tab(view.active)?,
            tab(0)?,
            fixture.pane.get().context("Missing terminal canvas")?,
            fixture.status.get().context("Missing status bar")?,
        ))
    })??;
    check_edges(&baseline, pane)?;
    let bottom = baseline.device(active.bottom()) - 1;
    let middle = baseline.device(active.center().x);
    let divider = baseline.pixel(baseline.device(idle.center().x), bottom);
    let surface = baseline.pixel(middle, bottom);
    ensure!(
        surface != divider && surface == baseline.pixel(middle, bottom - 2),
        "Active tab is separated from the workspace"
    );
    ensure!(
        baseline.pixel(
            baseline.device(active.left()),
            baseline.device(active.center().y)
        ) != surface,
        "Missing active tab side outline"
    );

    // Compare production formatters with independently spelled Unicode at identical DPI and font.
    let labels = |frame: &Capture| -> anyhow::Result<_> {
        let left = Bounds::new(
            status.origin + point(px(18.), px(2.)),
            size(px(300.), status.size.height - px(4.)),
        );
        let right = Bounds::new(
            point(status.right() - px(180.), status.top() + px(2.)),
            size(px(105.), status.size.height - px(4.)),
        );
        Ok((frame.crop(left)?, frame.crop(right)?))
    };
    let actual = labels(&baseline)?;
    cx.update(|window, cx| {
        cx.global::<ScreenFixture>().reference.set(true);
        window.refresh();
    })?;
    let reference = capture(cx).await?;
    let expected = labels(&reference)?;
    // A tofu box can match the reference if the font lacks the glyph.
    // Force an unassigned code point at the same locations to catch that case.
    cx.update(|window, cx| {
        cx.global::<ScreenFixture>().missing.set(true);
        window.refresh();
    })?;
    let fallback = labels(&capture(cx).await?)?;
    for (label, actual, expected, missing) in [
        ("SSH", actual.0, expected.0, fallback.0),
        ("dimensions", actual.1, expected.1, fallback.1),
    ] {
        ensure!(
            expected.iter().any(|pixel| *pixel != expected[0]),
            "Blank {label} reference"
        );
        ensure!(actual == expected, "Incorrect rendered {label} symbols");
        ensure!(actual != missing, "Missing or clipped {label} glyph");
    }
    cx.update(|window, cx| {
        cx.global::<ScreenFixture>().missing.set(false);
        window.refresh();
    })?;
    for effect in [
        TabAnimation::FastLine,
        TabAnimation::Wave,
        TabAnimation::Fire,
        TabAnimation::Lightning,
    ] {
        cx.update(|window, cx| {
            cx.set_global(effect);
            window.refresh();
        })?;
        let mut seen = false;
        for _ in 0..16 {
            let frame = capture(cx).await?;
            let mut changed = 0;
            for tab in [active, idle] {
                let x0 = frame.device(tab.left() + px(8.));
                let x1 = frame.device(tab.right() - px(8.));
                let y0 = frame.device(tab.top() + px(4.));
                let y1 = frame.device(tab.bottom());
                for y in y0..y1 {
                    for x in x0..x1 {
                        if frame.pixel(x, y) != baseline.pixel(x, y) {
                            ensure!(
                                tab == active,
                                "{} painted on an inactive tab",
                                effect.label()
                            );
                            ensure!(
                                y >= (y0 + y1) / 2,
                                "{} painted above the lower half of the tab",
                                effect.label()
                            );
                            changed += 1;
                        }
                    }
                }
            }
            if changed >= 3 {
                seen = true;
                break;
            }
        }
        ensure!(
            seen,
            "{} produced no visible bottom-edge pixels",
            effect.label()
        );
    }
    cx.update(|window, cx| {
        cx.remove_global::<ScreenFixture>();
        cx.set_global(previous);
        cx.set_reduce_motion(motion);
        window.refresh();
    })?;
    println!("GPUI screen pixels passed");
    Ok(())
}
