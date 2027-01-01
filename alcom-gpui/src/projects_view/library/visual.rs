// SPDX-License-Identifier: MPL-2.0

//! Full native windows on Linux. Keep reference images read-only during tests.
mod scenes;

use super::*;
use crate::test_support::test_env;
use gpui::{HeadlessAppContext, PlatformTextSystem, size};
use gpui_renderer_wgpu::CosmicTextSystem;
use image::{Rgba, RgbaImage};
use std::fs;

const APPROVED: &str = "tests/visual/approved";
const OUTPUT: &str = "target/visual";

struct Case {
    name: &'static str,
    size: (u32, u32),
    scale: f32,
    language: Language,
    theme: ThemeMode,
    prepare: fn(&mut ProjectsView, &mut Context<ProjectsView>),
}

impl Case {
    fn new(
        name: &'static str,
        size: (u32, u32),
        prepare: fn(&mut ProjectsView, &mut Context<ProjectsView>),
    ) -> Self {
        Self {
            name,
            size,
            scale: 1.,
            language: Language::En,
            theme: ThemeMode::Dark,
            prepare,
        }
    }

    fn light(mut self) -> Self {
        self.theme = ThemeMode::Light;
        self
    }

    fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    fn in_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    fn render(&self, fonts: Arc<CosmicTextSystem>) -> RgbaImage {
        let (env, _home, runtime) = test_env();
        // Some messages, including dependency warnings, use the saved locale.
        runtime.block_on(async {
            let mut config = env.config.load_mut().await.unwrap();
            config.language = self.language.code().into();
            config.save().await.unwrap();
        });
        let mut cx = HeadlessAppContext::with_platform(
            fonts,
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let (w, h) = self.size;
        let window = cx
            .open_window(size(px(w as f32), px(h as f32)), |_, app| {
                app.new(|cx| {
                    let mut view = ProjectsView::new(env);
                    let projects =
                        serde_json::from_str(include_str!("../../../tests/fixtures/library.json"))
                            .unwrap();
                    view.seed_for_capture(
                        projects,
                        CaptureSeed {
                            theme: self.theme,
                            sorting: "lastModified".into(),
                            now_ms: 1_798_473_600_000,
                            app_version: "2.3.0".into(),
                        },
                    );
                    (self.prepare)(&mut view, cx);
                    view
                })
            })
            .unwrap();
        let handle = window.into();
        cx.simulate_window_scale_factor_change(handle, self.scale);
        // Drain asset decoding and the redraw it schedules. Keep hover out of the frame.
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.simulate_mouse_move(gpui::point(px(-1.), px(-1.)), cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let frame = cx.capture_screenshot(handle).unwrap();
        assert_eq!(
            frame.dimensions(),
            (
                (w as f32 * self.scale) as u32,
                (h as f32 * self.scale) as u32
            ),
            "{}",
            self.name
        );
        frame
    }
}

fn compare(name: &str, actual: &RgbaImage) -> &'static str {
    let file = format!("{name}.png");
    let current = Path::new(OUTPUT).join("current").join(&file);
    let reference = Path::new(APPROVED).join(&file);
    if !reference.try_exists().unwrap() {
        actual.save(current).unwrap();
        return "Missing";
    }
    let expected = image::open(&reference).unwrap().into_rgba8();
    if actual == &expected {
        // Reuse the encoded PNG only after comparing every pixel.
        fs::copy(reference, current).unwrap();
        return "Match";
    }
    actual.save(current).unwrap();
    fs::copy(&reference, Path::new(OUTPUT).join("approved").join(&file)).unwrap();
    if actual.dimensions() != expected.dimensions() {
        eprintln!(
            "{name} expected {:?}, got {:?}",
            expected.dimensions(),
            actual.dimensions()
        );
        return "Resized";
    }
    let mut changed = 0;
    let mut diff = expected;
    for (pixel, current) in diff.pixels_mut().zip(actual.pixels()) {
        if pixel != current {
            *pixel = Rgba([255, 67, 115, 255]);
            changed += 1;
        } else {
            *pixel = Rgba([pixel[0] / 3, pixel[1] / 3, pixel[2] / 3, 255]);
        }
    }
    diff.save(Path::new(OUTPUT).join("diff").join(&file))
        .unwrap();
    eprintln!("{name} changed {changed} pixels");
    "Changed"
}

#[test]
#[ignore = "run tests/visual/run.sh with Mesa Lavapipe and Noto fonts on Linux"]
fn approved_workspace() {
    let fonts = Arc::new(CosmicTextSystem::new_without_system_fonts("Noto Sans"));
    let paths = std::env::var("ALCOM_VISUAL_FONTS").expect("use tests/visual/run.sh");
    let faces = paths.lines().map(|p| fs::read(p).unwrap().into()).collect();
    fonts.add_fonts(faces).unwrap();
    for dir in ["current", "approved", "diff"] {
        fs::create_dir_all(Path::new(OUTPUT).join(dir)).unwrap();
    }
    let filter = std::env::var("ALCOM_VISUAL_CASE").unwrap_or_default();
    let mut results = vec![];
    let mut failures = vec![];
    let mut seen = HashSet::new();
    for case in scenes::cases() {
        let name = case.name;
        assert!(seen.insert(name), "duplicate visual case {name}");
        if !filter.is_empty() && filter != name {
            continue;
        }
        let frame = case.render(fonts.clone());
        let status = compare(name, &frame);
        if status != "Match" {
            failures.push(name);
        }
        println!("{status:8} {name}");
        results.push(serde_json::json!({
            "name":name, "status":status, "language":case.language.code(),
            "size":case.size, "scale":case.scale, "theme":case.theme.as_str(),
        }));
    }
    assert!(!results.is_empty(), "unknown visual case {filter}");
    if filter.is_empty() {
        for entry in fs::read_dir(APPROVED).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "png") {
                assert!(
                    seen.contains(path.file_stem().unwrap().to_str().unwrap()),
                    "no scenario for {}",
                    path.display()
                );
            }
        }
    }
    let report = Path::new(OUTPUT).join("index.html");
    let template = include_str!("../../../tests/visual/review.html");
    fs::write(
        &report,
        template.replace("/*CASES*/", &serde_json::to_string(&results).unwrap()),
    )
    .unwrap();
    println!(
        "Checked {}. Review {}",
        results.len(),
        report.canonicalize().unwrap().display()
    );
    assert!(
        failures.is_empty(),
        "visual differences in {}",
        failures.join(", ")
    );
}
