//! 窗口底色走渲染器清屏，不要在每个重绘区重复光栅化一遍整窗填充。

use std::sync::Arc;

use iced::advanced::graphics::Viewport;
use iced::advanced::renderer;
use iced::application::{Appearance, DefaultStyle};
use iced::widget::container;
use iced::{Background, Length, Rectangle, Size, Theme};
use iced_runtime::user_interface::{Cache, UserInterface};
use tokenscope_runtime::UiSnapshot;

use super::{click_targets::channel, test_app};
use crate::theme::{self, DARK};
use crate::window_form::PanelLayout;
use crate::DesktopApp;

fn raster(
    app: &DesktopApp,
    viewport: &Viewport,
    damage: &[Rectangle],
    appearance: Appearance,
    legacy_backdrop: bool,
) -> tiny_skia::Pixmap {
    let logical = viewport.logical_size();
    let frame = Rectangle::with_size(logical);
    let mut renderer = theme::test_renderer();
    let view = if legacy_backdrop {
        // Recreate the old first fill; the existing window stroke still follows it.
        container(app.view())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style::default().background(DARK.bg))
            .into()
    } else {
        app.view()
    };
    let mut ui = UserInterface::build(view, logical, Cache::default(), &mut renderer);
    ui.draw(
        &mut renderer,
        &Theme::Dark,
        &renderer::Style {
            text_color: appearance.text_color,
        },
        iced::mouse::Cursor::Unavailable,
    );

    let iced::Renderer::Secondary(skia) = &mut renderer else {
        unreachable!("test_renderer always uses tiny-skia")
    };
    let window_quads = skia
        .layers()
        .iter()
        .flat_map(|layer| &layer.quads)
        .filter(|(quad, _)| quad.bounds == frame)
        .collect::<Vec<_>>();
    assert_eq!(
        window_quads
            .iter()
            .filter(|(_, fill)| *fill == Background::Color(DARK.bg))
            .count(),
        usize::from(legacy_backdrop),
        "整窗底色只能在参考帧作为填充块出现"
    );
    assert!(
        window_quads
            .iter()
            .any(|(quad, _)| { quad.border.width == 1.0 && quad.border.color == DARK.line }),
        "整窗描边仍须由面板绘制"
    );

    let physical = viewport.physical_size();
    let mut pixels = tiny_skia::Pixmap::new(physical.width, physical.height).unwrap();
    let mut mask = tiny_skia::Mask::new(physical.width, physical.height).unwrap();
    skia.draw(
        &mut pixels.as_mut(),
        &mut mask,
        viewport,
        damage,
        appearance.background_color,
        &[] as &[&str],
    );
    pixels
}

#[tokio::test]
async fn visibility_tasks_drop_stale_requests_and_reveal_before_foreground() {
    use futures::StreamExt;
    use iced::window::{Id, Mode};
    use iced_runtime::{task::into_stream, window, Action};
    use std::sync::atomic::Ordering;

    let app = test_app("visibility-tasks");
    let id = Id::unique();
    for (requested, latest) in [(true, false), (false, true), (true, true)] {
        let task = app.apply_visibility(requested, requested);
        let mut actions = into_stream(task).expect("look up panel ID");
        let Some(Action::Window(window::Action::GetLatest(reply))) = actions.next().await else {
            panic!("visibility task must look up the panel once");
        };
        app.visible_flag.store(latest, Ordering::Relaxed);
        reply.send(Some(id)).unwrap();
        if requested != latest {
            assert!(actions.next().await.is_none(), "stale visibility request");
        } else {
            assert!(matches!(actions.next().await,
                Some(Action::Window(window::Action::ChangeMode(target, Mode::Windowed))) if target == id));
            assert!(matches!(actions.next().await,
                Some(Action::Window(window::Action::RunWithHandle(target, _))) if target == id));
        }
    }
}

#[cfg(windows)]
#[test]
fn cached_scene_repaints_once_after_windows_reexposes_it() {
    use iced::advanced::graphics::damage;

    let viewport = Rectangle::with_size(Size::new(552.0, 943.0));
    let same_scene = [viewport];
    let unchanged = || damage::diff(&same_scene, &same_scene, |r| vec![*r], |_, _| vec![]);
    assert!(unchanged().is_empty());
    damage::repaint_next_frame();
    let damage = unchanged();
    assert!(!damage.is_empty(), "an empty diff skips the native present");
    assert_eq!(damage::group(damage, viewport), [viewport]);
    assert!(
        unchanged().is_empty(),
        "steady state must keep partial redraws"
    );

    // A fresh surface already reaches group without diff; don't force a second full frame.
    damage::repaint_next_frame();
    assert_eq!(damage::group(vec![viewport], viewport), [viewport]);
    assert!(unchanged().is_empty());
}

#[test]
fn window_background_matches_the_old_fill_on_the_same_damage() {
    for layout in [
        PanelLayout::Single,
        PanelLayout::Double,
        PanelLayout::Thumbnail,
    ] {
        let mut app = test_app(&format!("window-background-{layout:?}"));
        app.win.layout = layout;
        app.snapshot = Arc::new(UiSnapshot {
            channels: (0..6).map(channel).collect::<Vec<_>>().into(),
            home: None,
            services: Default::default(),
        });

        for (font, scale) in [("md", 1.0), ("md", 1.25), ("lg", 1.5), ("xl", 2.0)] {
            app.cfg.font_scale = font.into();
            let size = app.form_logical_size();
            let viewport = Viewport::with_physical_size(
                Size::new(
                    (size.width as f64 * scale).round() as u32,
                    (size.height as f64 * scale).round() as u32,
                ),
                scale,
            );
            let logical = viewport.logical_size();
            let full = [Rectangle::with_size(logical)];
            let partial = [
                Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: logical.width,
                    height: 37.4,
                },
                Rectangle {
                    x: 13.6,
                    y: 118.7,
                    width: logical.width - 29.2,
                    height: 127.3,
                },
                Rectangle {
                    x: 40.4,
                    y: logical.height - 45.3,
                    width: logical.width - 40.4,
                    height: 45.3,
                },
            ];

            for damage in [&full[..], &partial[..]] {
                let old = raster(&app, &viewport, damage, Theme::Dark.default_style(), true);
                let now = raster(
                    &app,
                    &viewport,
                    damage,
                    theme::window_style(&app, &Theme::Dark),
                    false,
                );
                assert!(old.pixels().iter().any(|p| p.alpha() == 255));
                let first_diff = old
                    .pixels()
                    .iter()
                    .zip(now.pixels())
                    .position(|(a, b)| a != b);
                if let Some(i) = first_diff {
                    let width = old.width() as usize;
                    panic!(
                        "{layout:?} {font} @{scale}: ({}, {}) {:?} != {:?}, damage={damage:?}",
                        i % width,
                        i / width,
                        old.pixels()[i],
                        now.pixels()[i]
                    );
                }
            }
        }
    }
}
