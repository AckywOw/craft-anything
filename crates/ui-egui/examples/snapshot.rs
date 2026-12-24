//! Render the Craft Anything UI offscreen (no window) and save PNGs of the main screens.
//!
//! ```sh
//! cargo run -p craft-anything-ui-egui --example snapshot -- --out-dir target/snapshots [--scale 2] [--light] [--only NAME] [--width 1440] [--height 900] [--lang fr]
//! ```
//!
//! The README's pictures: `simple-home` → make.png and `project-game` → project-game.png (both
//! `--height 1000`, so Start shows), `project-plan` → project-website.png, `experienced` → workbench.png.
//!
//! Scenes: first run (welcome, brain, purpose), Beginner Home, Beginner Ask (with an evidence
//! card), Experienced workbench, and Home in Studio Light.

use craft_anything_engine::Mode;
use craft_anything_ui_egui::state::{FirstRunStep, Screen};
use craft_anything_ui_egui::{CraftApp, demo};
use std::path::PathBuf;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

/// `--lang`: the UI language for every scene (English when absent).
static LANG: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// `--light`: every scene in Studio Light.
static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn render(out: &std::path::Path, name: &str, w: f32, h: f32, scale: f32, make: impl FnOnce() -> CraftApp + 'static) {
    render_then(out, name, w, h, scale, make, |_| {});
}

/// [`render`], after `act` has used the settled screen (a click that opens a list).
fn render_then(
    out: &std::path::Path,
    name: &str,
    w: f32,
    h: f32,
    scale: f32,
    make: impl FnOnce() -> CraftApp + 'static,
    act: impl FnOnce(&mut egui_kittest::Harness<'static, CraftApp>),
) {
    let mut harness =
        egui_kittest::Harness::builder().with_size(egui::vec2(w, h)).with_pixels_per_point(scale).with_max_steps(64).wgpu().build_eframe(move |cc| {
            let mut app = make();
            // A made-up folder: the default names the account of whoever renders the pictures.
            app.settings.projects_dir = Some(PathBuf::from("~/Documents/Craft Anything"));
            if LIGHT.load(std::sync::atomic::Ordering::Relaxed) {
                app.settings.theme = "studio-light".into();
            }
            app.settings.language = LANG.get().cloned().unwrap_or_else(|| "en".into());
            craft_anything_ui_egui::i18n::set_language(&app.settings.language);
            CraftApp::setup_context(&cc.egui_ctx);
            app
        });
    // Let fonts, SVG icons and fades settle.
    for _ in 0..24 {
        harness.step();
    }
    act(&mut harness);
    match harness.render() {
        Ok(img) => {
            let path = out.join(format!("{name}.png"));
            match img.save(&path) {
                Ok(()) => println!("wrote {} ({}×{})", path.display(), img.width(), img.height()),
                Err(e) => eprintln!("{name}: {e}"),
            }
        }
        Err(e) => eprintln!("{name}: render failed: {e}"),
    }
}

/// One part of the UI on the page's colour, drawn by `draw`, in the theme the scenes are in.
fn render_ui(out: &std::path::Path, name: &str, w: f32, h: f32, scale: f32, draw: impl FnMut(&mut egui::Ui) + 'static) {
    render_ui_then(out, name, w, h, scale, draw, |_| {});
}

/// [`render_ui`], after `act` has used the settled screen (the pointer moved onto a row).
fn render_ui_then(
    out: &std::path::Path,
    name: &str,
    w: f32,
    h: f32,
    scale: f32,
    mut draw: impl FnMut(&mut egui::Ui) + 'static,
    act: impl FnOnce(&mut egui_kittest::Harness<'static>),
) {
    use craft_anything_ui_egui::theme::{self, ThemeKind, Tokens};
    let mut ready = false;
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(w, h)).with_pixels_per_point(scale).with_max_steps(64).wgpu().build_ui(move |ui| {
        if !ready {
            CraftApp::setup_context(ui.ctx());
            let light = LIGHT.load(std::sync::atomic::Ordering::Relaxed);
            theme::apply(ui.ctx(), if light { ThemeKind::StudioLight } else { ThemeKind::Studio });
            ready = true;
        }
        let t = Tokens::get(ui.ctx());
        ui.painter().rect_filled(ui.max_rect().expand(16.0), 0.0, t.canvas);
        egui::Frame::new().inner_margin(24).show(ui, |ui| draw(ui));
    });
    for _ in 0..24 {
        harness.step();
    }
    act(&mut harness);
    match harness.render() {
        Ok(img) => {
            let path = out.join(format!("{name}.png"));
            match img.save(&path) {
                Ok(()) => println!("wrote {} ({}×{})", path.display(), img.width(), img.height()),
                Err(e) => eprintln!("{name}: {e}"),
            }
        }
        Err(e) => eprintln!("{name}: render failed: {e}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(arg(&args, "--out-dir").unwrap_or_else(|| "target/snapshots".into()));
    let scale: f32 = arg(&args, "--scale").and_then(|s| s.parse().ok()).unwrap_or(1.5);
    let only = arg(&args, "--only");
    LIGHT.store(args.iter().any(|a| a == "--light"), std::sync::atomic::Ordering::Relaxed);
    if let Some(l) = arg(&args, "--lang") {
        let _ = LANG.set(l);
    }
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("can't create {}: {e}", out.display());
        return;
    }
    let want = |n: &str| only.as_deref().is_none_or(|o| n.contains(o));
    let w = arg(&args, "--width").and_then(|s| s.parse().ok()).unwrap_or(1440.0);
    let h = arg(&args, "--height").and_then(|s| s.parse().ok()).unwrap_or(900.0);

    if want("builder-replacement") {
        render(&out, "builder-replacement", w, h, scale, || {
            let mut app = demo::app(demo::engine(Mode::Beginner, true));
            app.state.make.ai = Some("Previous AI".into());
            app
        });
    }

    if want("first-run-welcome") {
        render(&out, "first-run-welcome", w, h, scale, || demo::app(demo::engine(Mode::Beginner, false)));
    }
    if want("first-run-brain") {
        render(&out, "first-run-brain", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, false));
            a.state.first_run = FirstRunStep::Brain;
            a.detected = Some(demo::detected());
            a.state.backend = Some("Claude Code".into());
            a.backends.clear();
            a
        });
    }
    if want("first-run-purpose") {
        render(&out, "first-run-purpose", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, false));
            a.state.first_run = FirstRunStep::Purpose;
            a
        });
    }
    if want("beginner-home") {
        render(&out, "beginner-home", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            a.state.screen = Screen::Home;
            a
        });
    }
    if want("beginner-ask") {
        render(&out, "beginner-ask", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_ask(&mut a);
            a
        });
    }
    if want("ask-working") {
        render(&out, "ask-working", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_ask(&mut a);
            a.state.chat.truncate(2);
            // A visible job keeps the app busy, so the working row shows.
            a.jobs.spawn("Wait", true, |_| {
                std::thread::sleep(std::time::Duration::from_secs(30));
                Err(String::new())
            });
            a
        });
    }
    if want("experienced") {
        render(&out, "experienced", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Experienced, true));
            demo::fill_workbench(&mut a);
            a
        });
    }
    if want("experienced-hex") {
        render(&out, "experienced-hex", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Experienced, true));
            demo::fill_workbench(&mut a);
            a.state.center = craft_anything_ui_egui::state::CenterTab::Hex;
            a.state.views.clear();
            a.state.right = craft_anything_ui_egui::state::RightTab::Inspector;
            a.state.bottom = craft_anything_ui_egui::state::BottomTab::Jobs;
            a
        });
    }
    if want("first-run-done") {
        render(&out, "first-run-done", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, false));
            a.state.first_run = FirstRunStep::Done;
            a.state.backend = Some("Claude Code".into());
            a
        });
    }
    if want("settings") {
        render(&out, "settings", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_projects(&mut a);
            a.state.settings_open = true;
            a
        });
    }
    // Settings with the language list open: a dropdown's rows, the tick on the chosen one.
    if want("settings-dropdown") {
        render_then(
            &out,
            "settings-dropdown",
            w,
            h,
            scale,
            || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                demo::fill_projects(&mut a);
                a.state.settings_open = true;
                a
            },
            |harness| {
                use egui_kittest::kittest::Queryable as _;
                let current = craft_anything_ui_egui::i18n::LANGUAGES
                    .iter()
                    .find(|lang| lang.code == craft_anything_ui_egui::i18n::language())
                    .map_or("English", |lang| lang.name);
                harness.get_by_value(current).click();
                harness.step();
                // The list fades in on the clock.
                std::thread::sleep(std::time::Duration::from_millis(200));
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    // The title bar's Help menu, open.
    if want("help-menu") {
        render_then(
            &out,
            "help-menu",
            w,
            h,
            scale,
            || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                demo::fill_projects(&mut a);
                a
            },
            |harness| {
                use egui_kittest::kittest::Queryable as _;
                harness.get_by_label(&craft_anything_ui_egui::i18n::tr("Help")).click();
                harness.step();
                std::thread::sleep(std::time::Duration::from_millis(200));
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    if want("palette") {
        render(&out, "palette", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Experienced, true));
            demo::fill_workbench(&mut a);
            a.state.palette.open = true;
            a
        });
    }
    if want("simple-home") {
        render(&out, "simple-home", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_projects(&mut a);
            a
        });
    }
    if want("sidebar-folded") {
        render(&out, "sidebar-folded", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_projects(&mut a);
            a.state.sidebar_folded = true;
            a
        });
    }
    if want("project") {
        render(&out, "project", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_project(&mut a);
            // What the build took and used (side panel and title bar).
            let mut u = craft_anything_engine::workspace::ProjectUsage { work_ms: 725_000, ..Default::default() };
            u.add_turn(1_180_000, 42_000, Some(3.21), true);
            if let Some(root) = a.workspace.as_ref().map(|w| w.root.clone()) {
                a.usage.insert(root, craft_anything_ui_egui::usage::ProjectClock { saved: u.clone(), since: None, unreadable: false });
            }
            a.session_usage = u;
            a
        });
    }
    // The feed's scroll bar with the pointer on it: wider, with its rail showing.
    if want("zz-scroll-bar-hover") {
        render_then(
            &out,
            "zz-scroll-bar-hover",
            w,
            h,
            scale,
            || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                demo::fill_project(&mut a);
                a
            },
            |harness| {
                use egui_kittest::kittest::Queryable as _;
                let bar = harness.get_by_role_and_label(egui::accesskit::Role::ScrollBar, "Project feed").rect();
                // Below the thumb, which sits at the feed's end: the rail shows there.
                harness.hover_at(egui::pos2(bar.center().x, bar.top() + 24.0));
                // The bar widens on the clock.
                std::thread::sleep(std::time::Duration::from_millis(200));
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    // Notes sent while it builds, waiting under the conversation until the builder reads them.
    if want("project-notes") {
        render(&out, "project-notes", w, h, scale, || {
            use craft_anything_ai::rebuild::{RunOptions, RunSet, StandIns};
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_project(&mut a);
            a.state.feed.retain(|i| !matches!(i, craft_anything_ui_egui::state::FeedItem::Ask { .. }));
            a.runs = RunSet::new(1).with_starter(StandIns::new().starter());
            if let Some(ws) = a.workspace.clone() {
                let root = ws.root.clone();
                let _ = a.runs.start(&a.hub, ws, RunOptions::default());
                if let Some(run) = a.runs.get(&root) {
                    run.add_note("Make the header blue".into(), "Make the header blue".into(), Vec::new());
                    run.add_note("And add a contact form".into(), "And add a contact form".into(), Vec::new());
                }
            }
            a
        });
    }
    // The prompt box's bottom row with its approvals and switches: while a build runs (Pause and
    // "Queue for after" beside Send), in the smallest window, at 200%, and folded with its Options
    // menu open.
    let building_root = out.join("demo-building");
    let building = move || {
        use craft_anything_ai::rebuild::{RunOptions, RunSet, StandIns};
        use craft_anything_engine::workspace::{TargetRef, Workspace};
        let mut a = demo::app(demo::engine(Mode::Beginner, true));
        demo::fill_project(&mut a);
        a.state.feed.retain(|i| !matches!(i, craft_anything_ui_egui::state::FeedItem::Ask { .. }));
        // A build needs its project on disk.
        let _ = std::fs::remove_dir_all(&building_root);
        if let Ok(ws) = Workspace::create(&building_root, "Notes", "A notes app", TargetRef::None) {
            a.workspace = Some(ws);
        }
        let runs = StandIns::new();
        a.runs = RunSet::new(1).with_starter(runs.starter());
        if let Some(ws) = a.workspace.clone() {
            let _ = a.runs.start(&a.hub, ws, RunOptions::default());
        }
        // The stand-in build runs as long as its sender lives: for the whole picture.
        std::mem::forget(runs);
        a.state.project_input = "Make the header blue".into();
        a
    };
    let zoomed = |harness: &mut egui_kittest::Harness<'static, CraftApp>| {
        use egui_kittest::kittest::Queryable as _;
        harness.ctx.set_zoom_factor(2.0);
        for _ in 0..12 {
            harness.step();
        }
        // The composer scrolls in a window this small: its bottom row into view.
        harness.get_by_label(&craft_anything_ui_egui::i18n::tr("Send (Enter)")).scroll_to_me();
        for _ in 0..12 {
            harness.step();
        }
    };
    if want("zz-prompt-row-building") {
        render(&out, "zz-prompt-row-building", w, h, scale, building.clone());
    }
    if want("zz-prompt-row-smallest") {
        render(&out, "zz-prompt-row-smallest", 760.0, 520.0, scale, building.clone());
    }
    if want("zz-prompt-row-200") {
        render_then(&out, "zz-prompt-row-200", 760.0, 520.0, scale, building.clone(), zoomed);
    }
    if want("zz-prompt-row-options-open") {
        render_then(&out, "zz-prompt-row-options-open", 760.0, 520.0, scale, building, move |harness| {
            use egui_kittest::kittest::Queryable as _;
            zoomed(harness);
            harness.get_by_role_and_label(egui::accesskit::Role::Button, &craft_anything_ui_egui::i18n::tr("Options")).click();
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(200));
            for _ in 0..12 {
                harness.step();
            }
        });
    }
    // A build the app closed on mid-way: the Continue card.
    if want("project-interrupted") {
        render(&out, "project-interrupted", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_project(&mut a);
            if let Some(ws) = a.workspace.as_mut() {
                ws.manifest.status = craft_anything_engine::workspace::Status::Building;
            }
            a.state.feed.retain(|i| !matches!(i, craft_anything_ui_egui::state::FeedItem::Ask { .. }));
            a
        });
    }
    // Game files: a game's archives, one pak open, and the permission question before saving.
    let game_app = |asking: bool| {
        use serde_json::json;
        let mut a = demo::app(demo::engine(Mode::Beginner, true));
        demo::fill_projects(&mut a);
        demo::deep(&mut a);
        a.state.screen = craft_anything_ui_egui::state::Screen::GameFiles;
        let g = &mut a.state.game;
        g.folder = Some(PathBuf::from("D:/Games/Cave Game"));
        g.archives = vec![
            json!({"path": "D:/Games/Cave Game/CaveGame/Content/Paks/CaveGame-WindowsNoEditor.pak", "name": "CaveGame/Content/Paks/CaveGame-WindowsNoEditor.pak", "kind": "unreal_pak", "size": 2_492_378_800u64, "list_tool": "game_pak_list"}),
            json!({"path": "D:/Games/Cave Game/Engine/Content/Paks/Engine.utoc", "name": "Engine/Content/Paks/Engine.utoc", "kind": "unreal_iostore", "size": 1_204_000u64, "list_tool": "game_iostore_list"}),
        ];
        g.profile = Some(json!({"game": {
            "engine": "Unity 2022.3.62f2",
            "found": {"note": "Its C# code was compiled to native code (IL2CPP), so it reads like any native program."},
            "stack": [
                {"name": "URP", "what": "rendering"},
                {"name": "FishNet", "what": "multiplayer"},
                {"name": "Steamworks.NET", "what": "Steam features"},
                {"name": "A* Pathfinding Project", "what": "characters finding their way"},
                {"name": "TextMeshPro", "what": "text"},
                {"name": "Input System", "what": "controls"},
                {"name": "Newtonsoft.Json", "what": "reading and writing data, often saves"}
            ],
            "other_groups": ["Assembly-CSharp-firstpass", "Assembly-CSharp", "CaveGame (3)"],
            "scenes": 3, "bytes": 6_764_000_000u64, "files": 109
        }}));
        g.open = Some("D:/Games/Cave Game/CaveGame/Content/Paks/CaveGame-WindowsNoEditor.pak".into());
        g.open_kind = "unreal_pak".into();
        g.rows = ["Arrow", "Logo", "Logo_Tagline", "Portrait_Captain", "HUD_Radar_Icon_Cart"]
            .iter()
            .map(|n| json!({"path": format!("CaveGame/Content/Art/UI/{n}.uasset"), "size": 930, "compression": "none"}))
            .collect();
        if asking {
            g.pending = Some(craft_anything_ui_egui::state::PendingPicture {
                archive: g.open.clone().unwrap_or_default(),
                kind: "unreal_pak".into(),
                item: json!({"path": "CaveGame/Content/Art/UI/Logo.uasset"}),
                name: "Logo.png".into(),
            });
            a.state.modal = Some(craft_anything_ui_egui::state::Modal::GamePermission);
        }
        a
    };
    if want("game-files") {
        render(&out, "game-files", w, h, scale, move || game_app(false));
    }
    if want("game-permission") {
        render(&out, "game-permission", w, h, scale, move || game_app(true));
    }
    // Game engines: a Unity game picked while Unity isn't here, the steps to get it, and a download.
    let engine_app = |modal: Option<craft_anything_engines::game::Builder>, downloading: bool| {
        use craft_anything_engines::game::{Builder, Found, Installed, Inventory, Made};
        let mut a = demo::app(demo::engine(Mode::Beginner, true));
        demo::fill_projects(&mut a);
        a.state.make.target = craft_anything_engine::workspace::TargetRef::Local { path: std::env::temp_dir() };
        a.state.make.game = true;
        a.state.make.request = "Recreate this game".into();
        a.state.make.found = Some(Found { engine: Made::Unity, version: Some("2021.3.16f1".into()), clue: "unityplayer.dll".into(), note: None });
        a.game_engines =
            Some(Inventory { engines: vec![Installed { builder: Builder::Rust, version: String::new(), program: "cargo".into() }], ..Default::default() });
        if let Some(b) = modal {
            a.state.modal = Some(craft_anything_ui_egui::state::Modal::Engine(b));
            a.engine_flow.start_after = true;
        }
        if downloading {
            let id = a.jobs.spawn("Getting Godot", true, |j| {
                j.report(craft_anything_engine::Progress { fraction: Some(0.42), message: "63 of 150 MB".into() });
                std::thread::sleep(std::time::Duration::from_secs(30));
                Ok(craft_anything_ui_egui::Done::Nothing)
            });
            a.engine_flow.job = Some((Builder::Godot, id));
        }
        a
    };
    if want("make-engine") {
        render(&out, "make-engine", w, h, scale, move || engine_app(None, false));
    }
    if want("engine-unity") {
        render(&out, "engine-unity", w, h, scale, move || engine_app(Some(craft_anything_engines::game::Builder::Unity), false));
    }
    if want("assets-offer") {
        render(&out, "assets-offer", w, h, scale, move || {
            let mut a = engine_app(None, false);
            a.asset_keys = Some([(craft_anything_engines::assets::fal::ID.to_string(), false)].into());
            a.state.make.generate_assets = true;
            a.state.modal = Some(craft_anything_ui_egui::state::Modal::Assets);
            a
        });
    }
    if want("look-inside") {
        render(&out, "look-inside", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_projects(&mut a);
            a.state.make.look = true;
            a
        });
    }
    if want("make-deep") {
        render(&out, "make-deep", w, h, scale, move || {
            let mut a = engine_app(None, false);
            a.settings.engines.store_dir = Some(std::env::temp_dir().join("ca-no-ghidra"));
            a.settings.deep_mode = true;
            a
        });
    }
    if want("make-deep-ready") {
        render(&out, "make-deep-ready", w, h, scale, move || {
            let mut a = engine_app(None, false);
            let support = a.settings.engine_store_dir().join(craft_anything_engines::ghidra::get::ID).join("standin").join("support");
            let launcher = if cfg!(windows) { "analyzeHeadless.bat" } else { "analyzeHeadless" };
            let _ = std::fs::create_dir_all(&support).and_then(|_| std::fs::write(support.join(launcher), b""));
            a.settings.deep_mode = true;
            a
        });
    }
    if want("ghidra-offer") {
        render(&out, "ghidra-offer", w, h, scale, move || {
            let mut a = engine_app(None, false);
            a.settings.engines.store_dir = Some(std::env::temp_dir().join("ca-no-ghidra"));
            a.settings.deep_mode = true;
            a.ghidra.start_after = Some(Box::new(a.state.make.clone()));
            a.state.modal = Some(craft_anything_ui_egui::state::Modal::Ghidra);
            a
        });
    }
    if want("settings-engines") {
        render(&out, "settings-engines", w, h, scale, move || {
            let mut a = engine_app(None, false);
            a.state.settings_open = true;
            a.state.settings_tab = craft_anything_ui_egui::state::SettingsTab::Engines;
            a
        });
    }
    for (name, tab) in [
        ("settings-builds", craft_anything_ui_egui::state::SettingsTab::Builds),
        ("settings-plugins", craft_anything_ui_egui::state::SettingsTab::Plugins),
        ("settings-safety", craft_anything_ui_egui::state::SettingsTab::Safety),
    ] {
        if want(name) {
            render(&out, name, w, h, scale, move || {
                let mut a = engine_app(None, false);
                a.state.settings_open = true;
                a.state.settings_tab = tab;
                a
            });
        }
    }
    // Every settings tab in Advanced mode, the denser type the people who live in Settings see.
    {
        use craft_anything_ui_egui::state::SettingsTab as T;
        for (name, tab) in [
            ("advanced-settings", T::General),
            ("advanced-settings-engines", T::Engines),
            ("advanced-settings-ai", T::Ai),
            ("advanced-settings-builds", T::Builds),
            ("advanced-settings-plugins", T::Plugins),
            ("advanced-settings-safety", T::Safety),
        ] {
            if want(name) {
                render(&out, name, w, h, scale, move || {
                    let mut a = demo::app(demo::engine(Mode::Experienced, true));
                    demo::fill_projects(&mut a);
                    a.state.settings_open = true;
                    a.state.settings_tab = tab;
                    a
                });
            }
        }
    }
    // Settings → AI: each asset provider's key (none saved yet), and three AIs: one in use, one
    // building, one extracting a game's files; settings-ai-error adds a save that failed.
    let ai_app = move |error: bool| {
        use craft_anything_ai::{BackendConfig, BackendKind};
        let mut a = engine_app(None, false);
        a.state.settings_open = true;
        a.state.settings_tab = craft_anything_ui_egui::state::SettingsTab::Ai;
        a.asset_keys = Some([(craft_anything_engines::assets::fal::ID.to_string(), false)].into());
        let b = |name: &str, kind, model: &str| BackendConfig { name: name.into(), kind, model: model.into(), base_url: None, ssh_host: None, enabled: true };
        a.backends = vec![
            b("Claude Code", BackendKind::AgentCli, "claude-code"),
            b("Kimi K3.1 Pro (OpenRouter)", BackendKind::Openrouter, "moonshotai/kimi-k3.1-pro"),
            b("Claude", BackendKind::Anthropic, "claude-opus-5-5"),
        ];
        a.state.backend = Some("Claude".into());
        a.builder = Some("Claude Code".into());
        a.extractor = Some("Kimi K3.1 Pro (OpenRouter)".into());
        if error {
            a.toast("Couldn't save C:/Users/me/AppData/Roaming/craft-anything/config.toml: access is denied.", true);
        }
        a
    };
    if want("settings-ai") {
        render(&out, "settings-ai", w, h, scale, move || ai_app(false));
    }
    if want("settings-ai-error") {
        render(&out, "settings-ai-error", w, h, scale, move || ai_app(true));
    }
    if want("engine-godot") {
        render(&out, "engine-godot", w, h, scale, move || engine_app(Some(craft_anything_engines::game::Builder::Godot), true));
    }
    if want("project-game") {
        // A finished game: a workspace with what `cargo build` leaves behind (nothing is run).
        use craft_anything_engine::workspace::{Status, TargetRef, Workspace};
        let root = out.join("demo-projects");
        let _ = std::fs::remove_dir_all(&root);
        if let Ok(mut ws) = Workspace::create(&root, "Snake", "A snake game", TargetRef::None) {
            let debug = ws.app_dir().join("target/debug");
            let _ = std::fs::create_dir_all(&debug);
            let _ = std::fs::write(ws.app_dir().join("Cargo.toml"), "[package]");
            let _ = std::fs::write(debug.join(if cfg!(windows) { "snake.exe" } else { "snake" }), "x");
            ws.manifest.status = Status::Ready;
            ws.manifest.stack = "Rust + macroquad".into();
            let _ = ws.save();
            render(&out, "project-game", w, h, scale, move || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                a.state.feed = vec![
                    craft_anything_ui_egui::state::FeedItem::User(craft_anything_ui_egui::state::UserItem::Text("A snake game".into())),
                    craft_anything_ui_egui::state::FeedItem::Agent {
                        text: "Your snake game is ready: arrow keys to steer, eat the dots to grow, and the speed goes up as you score.".into(),
                        streaming: false,
                    },
                ]
                .into();
                a.workspace = Some(ws);
                a.state.screen = Screen::Project;
                a
            });
        }
    }
    if want("project-plan") {
        render(&out, "project-plan", w, h, scale, || {
            use craft_anything_ui_egui::state::{FeedItem, PlanStatus, PlanStep};
            let step = |text: &str, status| PlanStep { text: text.into(), doing: text.into(), status };
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_project(&mut a);
            a.state.feed.push(FeedItem::Plan(vec![
                step("Study the page's layout and colours", PlanStatus::Done),
                step("Build the heading and the card", PlanStatus::Done),
                step("Add the contact form", PlanStatus::Doing),
                step("Match the spacing on phones", PlanStatus::Todo),
            ]));
            a
        });
    }
    if want("project-long-prompt") {
        render(&out, "project-long-prompt", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_project(&mut a);
            let text =
                format!("{}https://example.com/{}", "Make it exactly like the original, with the same menus, weapons and maps. ".repeat(6), "a".repeat(160));
            a.state.feed.push(craft_anything_ui_egui::state::FeedItem::User(craft_anything_ui_egui::state::UserItem::Text(text)));
            a
        });
    }
    if want("light-project") {
        render(&out, "light-project", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            a.settings.theme = "studio-light".into();
            demo::fill_project(&mut a);
            a
        });
    }
    if want("light-home") {
        render(&out, "light-home", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            a.settings.theme = "studio-light".into();
            a
        });
    }
    if want("light-ask") {
        render(&out, "light-ask", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            a.settings.theme = "studio-light".into();
            demo::fill_ask(&mut a);
            a
        });
    }
    // The project's bar with a website to open, and its More menu open.
    let finished_site = || {
        let mut a = demo::app(demo::engine(Mode::Beginner, true));
        demo::fill_project(&mut a);
        a.facts.site = true;
        a
    };
    if want("zz-more-menu-open") {
        render_then(&out, "zz-more-menu-open", w, h, scale, finished_site, |harness| {
            use egui_kittest::kittest::Queryable as _;
            harness.get_by_role_and_label(egui::accesskit::Role::Button, "More").click();
            harness.step();
            // The menu fades in on the clock.
            std::thread::sleep(std::time::Duration::from_millis(200));
            for _ in 0..12 {
                harness.step();
            }
        });
    }
    // The panes folded from their tabs, one or both, and the side panel made wider.
    let panes = |sidebar: bool, side: bool, side_width: Option<f32>| {
        move || {
            let mut a = finished_site();
            demo::fill_projects(&mut a);
            a.state.sidebar_folded = sidebar;
            a.state.side_folded = side;
            if let Some(w) = side_width {
                a.state.side_width = w;
            }
            a
        }
    };
    for (name, sidebar, side, width) in [
        ("zz-side-folded", false, true, None),
        ("zz-sidebar-folded", true, false, None),
        ("zz-both-folded", true, true, None),
        ("zz-side-wide", false, false, Some(480.0)),
    ] {
        if want(name) {
            render(&out, name, w, h, scale, panes(sidebar, side, width));
        }
    }
    // The smallest window: the side panel opened from its tab, over the feed; and the sidebar.
    for (name, tab) in [("zz-narrow-side-over-feed", "Show the side panel"), ("zz-narrow-sidebar-over", "Show the sidebar")] {
        if want(name) {
            render_then(&out, name, 760.0, 520.0, scale, panes(false, false, None), |harness| {
                use egui_kittest::kittest::Queryable as _;
                harness.get_by_label(&craft_anything_ui_egui::i18n::tr(tab)).click();
                for _ in 0..12 {
                    harness.step();
                }
            });
        }
    }
    // The keyboard (R2.14): the palette with each command's keys; the palette's key held, waiting
    // for a second; the find bar over the conversation; the list of shortcuts.
    let settle = |harness: &mut egui_kittest::Harness<'static, CraftApp>| {
        for _ in 0..12 {
            harness.step();
        }
    };
    if want("zz-palette-shortcuts") {
        render_then(&out, "zz-palette-shortcuts", w, h, scale, panes(false, false, None), |harness| {
            harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
            settle(harness);
        });
    }
    if want("zz-chord-pending") {
        render_then(&out, "zz-chord-pending", w, h, scale, panes(false, false, None), |harness| {
            harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
            harness.event(egui::Event::Key { key: egui::Key::K, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
            settle(harness);
        });
    }
    if want("zz-find-in-feed") {
        render_then(&out, "zz-find-in-feed", w, h, scale, panes(false, false, None), |harness| {
            harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
            settle(harness);
            harness.event(egui::Event::Text("layout".into()));
            for _ in 0..30 {
                harness.step();
            }
        });
    }
    if want("zz-shortcuts-list") {
        let make = panes(false, false, None);
        render(&out, "zz-shortcuts-list", w, h, scale, move || {
            let mut a = make();
            a.state.modal = Some(craft_anything_ui_egui::state::Modal::Shortcuts);
            a
        });
    }
    // The smallest window (R2.14): the palette's long rows beside their keys at 200%; the
    // workbench at 100%, and at 200% (half the points, twice the pixels), where its panes show one
    // at a time; the same with the side panel's pane chosen.
    if want("zz-palette-200") {
        render(&out, "zz-palette-200", 380.0, 260.0, scale * 2.0, || {
            let mut a = demo::app(demo::engine(Mode::Experienced, true));
            demo::fill_workbench(&mut a);
            a.state.palette.open = true;
            a.state.palette.query = "the side panel".into();
            a
        });
    }
    for (name, width, height, zoom, details) in [
        ("zz-workbench-smallest", 760.0, 520.0, 1.0, false),
        ("zz-workbench-200", 380.0, 260.0, 2.0, false),
        ("zz-workbench-200-details", 380.0, 260.0, 2.0, true),
    ] {
        if want(name) {
            render(&out, name, width, height, scale * zoom, move || {
                let mut a = demo::app(demo::engine(Mode::Experienced, true));
                demo::fill_workbench(&mut a);
                if details {
                    a.state.workbench_pane = craft_anything_ui_egui::state::WorkbenchPane::Details;
                }
                a
            });
        }
    }
    // "Tell me when it needs me" (R2.14): mixed choices; where notifications can't be shown; a
    // failed test; and the smallest window, also at 200% (half the points, twice the pixels). Never
    // the system's notifications: a stand-in or none.
    for (name, width, height, zoom, available, fail) in [
        ("zz-tell-me-mixed", w, h, 1.0, true, false),
        ("zz-tell-me-unavailable", w, h, 1.0, false, false),
        ("zz-tell-me-test-failed", w, h, 1.0, true, true),
        ("zz-tell-me-smallest", 760.0, 520.0, 1.0, true, false),
        ("zz-tell-me-smallest-200", 380.0, 260.0, 2.0, true, false),
    ] {
        if !want(name) {
            continue;
        }
        render_then(
            &out,
            name,
            width,
            height,
            scale * zoom,
            move || {
                use craft_anything_engine::settings::TellBy;
                use craft_anything_ui_egui::tell::Notifier;
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                a.state.settings_open = true;
                a.notifier = if !available { Notifier::default() } else { Notifier::stand_in(fail.then_some("refused")) };
                a.settings.tell.finished = TellBy::Flash;
                a.settings.tell.stuck = TellBy::Off;
                a
            },
            move |harness| {
                use egui_kittest::kittest::Queryable as _;
                // The group's last control: the test button, or where there is none the last row.
                let last =
                    if available { "Send a test notification".to_string() } else { format!("Off, {}", craft_anything_ui_egui::tell::Event::Stuck.title()) };
                for _ in 0..2 {
                    harness.get_by_label(&last).scroll_to_me();
                    for _ in 0..8 {
                        harness.step();
                    }
                    if fail {
                        harness.get_by_label(&last).hover();
                        harness.step();
                        harness.step();
                        harness.get_by_label(&last).click();
                        for _ in 0..8 {
                            harness.step();
                        }
                    }
                }
                // What came of the test sits under the button.
                if fail {
                    harness.get_by(|n| n.value().is_some_and(|v| v.starts_with("The test notification"))).scroll_to_me();
                    for _ in 0..8 {
                        harness.step();
                    }
                }
            },
        );
    }
    // Sample requests (R2.14), Make's ideas with "Start fresh": the first screen of someone who has
    // made nothing, the same with projects, Make right after one was pressed, and the smallest
    // window (scrolled to the first sample), also at 200%.
    for (name, width, height, zoom, made, press) in [
        ("zz-samples-first-screen", w, h, 1.0, false, None),
        ("zz-samples-with-projects", w, h, 1.0, true, None),
        ("zz-samples-picked", w, h, 1.0, false, Some(true)),
        ("zz-samples-smallest", 760.0, 520.0, 1.0, false, Some(false)),
        ("zz-samples-smallest-200", 380.0, 260.0, 2.0, false, Some(false)),
    ] {
        if !want(name) {
            continue;
        }
        render_then(
            &out,
            name,
            width,
            height,
            scale * zoom,
            move || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                a.projects_listed = true;
                if made {
                    demo::fill_projects(&mut a);
                    a.state.screen = craft_anything_ui_egui::state::Screen::Home;
                    a.state.make = Default::default();
                }
                a
            },
            move |harness| {
                use egui_kittest::kittest::Queryable as _;
                let Some(press) = press else { return };
                let first = craft_anything_ui_egui::samples::SAMPLES[0].title;
                let tile = move |n: &egui_kittest::kittest::AccessKitNode<'_>| {
                    n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.starts_with(first))
                };
                harness.get_by(tile).scroll_to_me();
                for _ in 0..8 {
                    harness.step();
                }
                if press {
                    harness.get_by(tile).focus();
                    harness.step();
                    harness.key_press(egui::Key::Enter);
                    for _ in 0..12 {
                        harness.step();
                    }
                }
            },
        );
    }
    // Consistency (R2.14): every kind of notice together, and each kind of control's chosen,
    // hovered and focused looks side by side.
    if want("zz-notices") {
        render_ui(&out, "zz-notices", 760.0, 620.0, scale, |ui| {
            use craft_anything_ui_egui::notice::{self, Notice};
            use craft_anything_ui_egui::theme;
            ui.set_max_width(560.0);
            let gap = |ui: &mut egui::Ui| ui.add_space(theme::space::SM);
            let _ = Notice::info("What changed in each round is recorded from the next build.").show(ui);
            gap(ui);
            let _ = Notice::success("Claude Code builds what you make.").show(ui);
            gap(ui);
            let _ = Notice::warning("Ghidra isn't on this computer yet, so the built-in decompiler stands in.").action(Some("download"), "Get Ghidra").show(ui);
            gap(ui);
            let _ = Notice::danger("Couldn't save the settings: the disk is full.").dismissable().show(ui);
            gap(ui);
            let _ = notice::failure(
                ui,
                "The build stopped with a problem: cargo exited with code 101.",
                Some("Sign in to the builder again, then try once more."),
                Some(std::path::Path::new("~/Documents/Craft Anything/logs/build.log")),
                |_| {},
            );
        });
    }
    if want("zz-selection") {
        render_ui_then(
            &out,
            "zz-selection",
            760.0,
            560.0,
            scale,
            |ui| {
                use craft_anything_ui_egui::{theme, widgets};
                ui.set_max_width(420.0);
                widgets::caption(ui, "List rows: chosen, hovered, focused, plain");
                for (i, label) in ["Chosen row", "Hovered row", "Focused row", "Plain row"].into_iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == 0, label));
                    if i == 2 && !resp.has_focus() {
                        resp.request_focus();
                    }
                    let ink = widgets::list_row_look(ui, &resp, rect, i == 0);
                    craft_anything_ui_egui::icons::paint(
                        ui,
                        egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), egui::Vec2::splat(16.0)),
                        "folder",
                        16.0,
                        ink.icon,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 38.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(theme::SMALL),
                        ink.text,
                    );
                }
                ui.add_space(theme::space::LG);
                widgets::caption(ui, "Tabs and switches");
                let segments = [widgets::Segment { icon: Some("gauge"), label: "Overview" }, widgets::Segment { icon: Some("list-checks"), label: "Checks" }];
                let _ = widgets::segmented_icons(ui, &segments, 0, theme::ControlSize::Medium, 300.0);
                ui.add_space(theme::space::LG);
                widgets::caption(ui, "Choices");
                let tiles = [
                    widgets::Tile { icon: "globe", label: "A website", blurb: "Chosen", on: true },
                    widgets::Tile { icon: "app-window", label: "An app", blurb: "Not chosen", on: false },
                ];
                let _ = widgets::choice_tiles(ui, &tiles, 2, 64.0);
            },
            |harness| {
                use egui_kittest::kittest::Queryable as _;
                harness.get_by_label("Hovered row").hover();
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    // The smallest window with a long name: the name is cut short before the buttons lose words.
    if want("zz-narrow-title-bar") {
        render(&out, "zz-narrow-title-bar", 760.0, 520.0, scale, move || {
            let mut a = finished_site();
            if let Some(ws) = a.workspace.as_mut() {
                ws.manifest.name = "A project with a name much longer than any window has room for".into();
            }
            a
        });
    }
    // Make in Advanced mode, whose title bar holds the most (the AI picker, the mode switch,
    // Settings and what the AI has used), and Make's "Work on my project".
    if want("zz-make-advanced") {
        render_then(
            &out,
            "zz-make-advanced",
            w,
            h,
            scale,
            || {
                let mut a = demo::app(demo::engine(Mode::Experienced, true));
                demo::fill_projects(&mut a);
                a.state.backend = Some("Claude Code".into());
                a.session_usage.add_turn(60_000, 4_000, Some(0.42), true);
                a
            },
            // Advanced mode opens on the workbench; Make is a click away (Home).
            |harness| {
                harness.state_mut().state.screen = Screen::Home;
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    // The same with the title bar's More menu open, in a window narrow enough to have one.
    if want("zz-title-more-open") {
        render_then(
            &out,
            "zz-title-more-open",
            w,
            h,
            scale,
            || {
                let mut a = demo::app(demo::engine(Mode::Experienced, true));
                demo::fill_projects(&mut a);
                a.state.backend = Some("Claude Code".into());
                a.session_usage.add_turn(60_000, 4_000, Some(0.42), true);
                a
            },
            |harness| {
                use egui_kittest::kittest::Queryable as _;
                harness.state_mut().state.screen = Screen::Home;
                for _ in 0..6 {
                    harness.step();
                }
                if let Some(more) = harness.query_all_by_label("More").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())) {
                    more.click();
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
                for _ in 0..12 {
                    harness.step();
                }
            },
        );
    }
    if want("zz-make-mine") {
        render(&out, "zz-make-mine", w, h, scale, || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            demo::fill_projects(&mut a);
            a.state.make.mine = true;
            a
        });
    }
    side_scenes(&out, w, h, scale, &want);
    estimate_scenes(&out, w, h, scale, &want);
    outline_scenes(&out, w, h, scale, &want);
    needs_you_scenes(&out, w, h, scale, &want);
}

/// "Needs you" holding each kind of approval in place of the demo's command: a file written
/// outside the project (its content under Details), the spending limit and a tool's consent (both
/// plain words), and the command; the file write also at the smallest window and at 200% there.
fn needs_you_scenes(out: &std::path::Path, w: f32, h: f32, scale: f32, want: &dyn Fn(&str) -> bool) {
    use craft_anything_ui_egui::state::FeedItem;
    fn with(request: Option<(&'static str, String, Option<&'static str>)>) -> CraftApp {
        let mut a = demo::app(demo::engine(Mode::Beginner, true));
        demo::fill_project(&mut a);
        a.facts.open_questions.clear();
        if let Some((title, detail, action)) = request {
            for item in a.state.feed.iter_mut() {
                if let FeedItem::Ask { request: r, answer: None, .. } = item {
                    r.title = title.into();
                    r.detail = detail.clone();
                    r.action = action.map(Into::into);
                }
            }
        }
        a
    }
    let write = || {
        let input = serde_json::json!({
            "file_path": "~/.config/shop/settings.toml",
            "content": "[server]\nport = 8080\nhost = \"0.0.0.0\"\n\n[next]\nopen_browser = true\n",
        });
        Some(("Write ~/.config/shop/settings.toml, outside the project", serde_json::to_string_pretty(&input).unwrap_or_default(), Some("edit-outside")))
    };
    let spending = || {
        Some((
            "Keep building past this project's $5.00 spending limit",
            "API keys have been billed $5.12 for this project's builds. Allow to raise the limit to $10.00 and carry on; don't allow to stop the build here."
                .to_string(),
            None,
        ))
    };
    let consent = || {
        Some((
            "Allow: Install an app on a connected phone",
            "To try the rebuilt app on the phone the original runs on, the builder wants to install it there.".to_string(),
            Some("tool:adb_install"),
        ))
    };
    if want("zz-needs-you-write") {
        render(out, "zz-needs-you-write", w, h, scale, move || with(write()));
    }
    if want("zz-needs-you-write-details") {
        render_then(
            out,
            "zz-needs-you-write-details",
            w,
            h,
            scale,
            move || with(write()),
            |h| {
                use egui_kittest::kittest::Queryable as _;
                if let Some(d) = h.query_by(|n| n.role() == egui::accesskit::Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Details"))) {
                    d.click();
                }
                for _ in 0..12 {
                    h.step();
                }
            },
        );
    }
    if want("zz-needs-you-spending") {
        render(out, "zz-needs-you-spending", w, h, scale, move || with(spending()));
    }
    if want("zz-needs-you-consent") {
        render(out, "zz-needs-you-consent", w, h, scale, move || with(consent()));
    }
    if want("zz-needs-you-command") {
        render(out, "zz-needs-you-command", w, h, scale, || with(None));
    }
    if want("zz-needs-you-smallest") {
        render(out, "zz-needs-you-smallest", 760.0, 520.0, scale, move || with(write()));
    }
    if want("zz-needs-you-smallest-spending") {
        render(out, "zz-needs-you-smallest-spending", 760.0, 520.0, scale, move || with(spending()));
    }
    if want("zz-needs-you-smallest-200") {
        render_then(
            out,
            "zz-needs-you-smallest-200",
            760.0,
            520.0,
            scale,
            move || with(write()),
            |h| {
                h.ctx.set_zoom_factor(2.0);
                for _ in 0..24 {
                    h.step();
                }
            },
        );
    }
}

/// Advanced mode's outline of the conversation and its starred messages (R2.14): the outline over
/// a varied conversation with one message starred, filters on, a filter that keeps nothing, the
/// narrowest side panel, the smallest window, 200%, and the same project in Simple mode.
fn outline_scenes(out: &std::path::Path, w: f32, h: f32, scale: f32, want: &dyn Fn(&str) -> bool) {
    use craft_anything_engine::inbox::{Request, RequestKind};
    use craft_anything_engine::workspace::{CheckResult, TargetRef, Workspace, stars};
    use craft_anything_ui_egui::state::{FeedItem, SideTab, UserItem};
    use egui_kittest::kittest::Queryable as _;
    let project = |name: &str| -> Option<Workspace> {
        let root = out.join(format!("demo-outline-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let ws = Workspace::create(&root, "Notes", "A notes app", TargetRef::None).ok()?;
        let step = |text: &str| FeedItem::Step { step: craft_anything_ai::rebuild::Step::Build, text: text.into() };
        let tools = |names: &[&str], ok: bool| FeedItem::Work { tools: names.iter().map(|n| (n.to_string(), Some(ok))).collect(), notes: Vec::new() };
        let question = FeedItem::Ask {
            request: Request {
                id: "q1".into(),
                kind: RequestKind::Question,
                title: "Keep notes on this device only, or sync them?".into(),
                detail: String::new(),
                choices: vec!["This device".into(), "Sync".into()],
                allow_text: false,
                action: None,
                created_ms: 0,
            },
            answer: Some("This device".into()),
            submission: None,
        };
        let items = vec![
            FeedItem::User(UserItem::Text("Make a notes app with tags and a dark theme".into())),
            step("Planning the app"),
            tools(&["read", "write", "write", "bash"], true),
            FeedItem::Agent { text: "The list and the editor are in place. Notes save as you type.\n\nNext I'll add tags.".into(), streaming: false },
            question,
            step("Adding tags"),
            tools(&["write", "bash", "bash"], true),
            FeedItem::Check(CheckResult { similarity: Some(71.0), ..CheckResult::new(CheckResult::WEB_VISUAL, 1, false, "compared") }),
            FeedItem::Error { message: "npm couldn't install react-markdown.".into(), remediation: None, log: None },
            FeedItem::User(UserItem::Text("Use plain text for now, no markdown".into())),
            tools(&["write", "bash"], true),
            FeedItem::Check(CheckResult { similarity: Some(86.0), ..CheckResult::new(CheckResult::WEB_VISUAL, 2, true, "compared") }),
            FeedItem::Agent { text: "Done: tags filter the list, and the dark theme follows the system.".into(), streaming: false },
        ];
        let mut f = craft_anything_engine::feed::load_for_write(&ws);
        f.clear();
        f.extend(items);
        craft_anything_engine::feed::save(&ws.root, &mut f).ok()?;
        // The builder's first reply is starred.
        let first_reply = craft_anything_engine::feed::load(&ws).entries().find(|e| matches!(e.item, FeedItem::Agent { .. })).and_then(|e| e.id.number())?;
        stars::add(&ws, first_reply).ok()?;
        Some(ws)
    };
    let settle = |harness: &mut egui_kittest::Harness<'static, CraftApp>| {
        for _ in 0..40 {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    };
    let app = |ws: Workspace, mode: Mode, side_width: Option<f32>| {
        move || {
            let mut a = demo::app(demo::engine(mode, true));
            a.state.side_tab = SideTab::Outline;
            if let Some(width) = side_width {
                a.state.side_width = width;
            }
            a.open_workspace(ws);
            a
        }
    };
    for (name, width, height, mode, side, chips, zoom) in [
        ("zz-outline", w, h, Mode::Experienced, None, &[][..], 1.0),
        ("zz-outline-filters", w, h, Mode::Experienced, None, &["Checks", "Problems"][..], 1.0),
        ("zz-outline-empty", w, h, Mode::Experienced, None, &["Problems", "Starred"][..], 1.0),
        ("zz-outline-starred", w, h, Mode::Experienced, None, &["Starred"][..], 1.0),
        ("zz-outline-narrowest", w, h, Mode::Experienced, Some(260.0), &[][..], 1.0),
        ("zz-outline-smallest", 760.0, 520.0, Mode::Experienced, None, &[][..], 1.0),
        ("zz-outline-200", w, h, Mode::Experienced, Some(260.0), &[][..], 2.0),
        ("zz-outline-simple", w, h, Mode::Beginner, None, &[][..], 1.0),
    ] {
        if !want(name) {
            continue;
        }
        let Some(ws) = project(name) else { continue };
        render_then(out, name, width, height, scale, app(ws, mode, side), move |harness| {
            settle(harness);
            if zoom != 1.0 {
                harness.ctx.set_zoom_factor(zoom);
                settle(harness);
            }
            // In the smallest window the side panel opens over the feed.
            if !craft_anything_ui_egui::panes::is_open(harness.state(), craft_anything_ui_egui::panes::Pane::Side) {
                craft_anything_ui_egui::panes::set_open(harness.state_mut(), craft_anything_ui_egui::panes::Pane::Side, true);
                settle(harness);
            }
            for chip in chips {
                if let Some(button) = harness.query_by_role_and_label(egui::accesskit::Role::Button, chip) {
                    button.click();
                }
                settle(harness);
            }
            // The starred message chosen in the outline: in view in the feed, with the keyboard.
            if name == "zz-outline-starred"
                && let Some(row) = harness.query_by_role(egui::accesskit::Role::ListItem)
            {
                row.click();
                settle(harness);
            }
        });
    }
}

/// Make with the estimate under Start: several earlier builds, one, ones that reported no price,
/// none at all, and the smallest window.
fn estimate_scenes(out: &std::path::Path, w: f32, h: f32, scale: f32, want: &dyn Fn(&str) -> bool) {
    use craft_anything_engine::workspace::rounds::{self, RoundEnd, RoundRecord, RoundUsage};
    use craft_anything_engine::workspace::{TargetRef, Workspace};
    use egui_kittest::kittest::Queryable as _;
    // Earlier website builds by Claude, the demo's builder: minutes per build, and each build's
    // reported cost (the coding agent's own estimate), if any.
    let app = |builds: Vec<(u64, Option<f64>)>| {
        move || {
            let engine = demo::engine(Mode::Beginner, true);
            let projects = engine.session().settings.projects_dir();
            let _ = std::fs::create_dir_all(&projects);
            for (i, (minutes, cost)) in builds.into_iter().enumerate() {
                let Ok(ws) = Workspace::create(&projects, &format!("Site {i}"), "Recreate it", TargetRef::Website { url: "https://example.com".into() }) else {
                    continue;
                };
                let mut usage = RoundUsage::default();
                usage.add_turn(400_000, 20_000, false, cost, true);
                let r = RoundRecord {
                    round: 0,
                    started_ms: 1_000_000,
                    ended_ms: 1_000_000 + minutes * 60_000,
                    ended: RoundEnd::Checked,
                    builder_worked: true,
                    usage,
                    files: None,
                    files_not_counted: None,
                    check: None,
                    changes: None,
                    next: Vec::new(),
                    builder: Some("Claude".into()),
                    request_started_ms: None,
                };
                let _ = rounds::record(&ws.root, r);
            }
            let mut a = demo::app(engine);
            a.state.screen = Screen::Home;
            a.state.make.url = "example.com".into();
            a.state.make.request = "Recreate this website".into();
            a
        }
    };
    // The estimate comes from a worker; then Start and the lines under it are brought into view.
    let to_start = |harness: &mut egui_kittest::Harness<'static, CraftApp>| {
        for _ in 0..40 {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Change limits").scroll_to_me();
        for _ in 0..8 {
            harness.step();
        }
    };
    let several = || vec![(42, Some(1.6)), (55, Some(2.1)), (80, Some(3.0)), (64, Some(2.4))];
    for (name, width, height, builds) in [
        ("zz-make-estimate-several", w, h, several()),
        ("zz-make-estimate-one", w, h, vec![(82, Some(2.3))]),
        ("zz-make-estimate-time-only", w, h, vec![(42, None), (70, None)]),
        ("zz-make-estimate-none", w, h, Vec::new()),
        ("zz-make-estimate-narrowest", 760.0, 520.0, several()),
    ] {
        if want(name) {
            render_then(out, name, width, height, scale, app(builds), to_start);
        }
    }
}
/// A website project with three rounds behind it, as `rounds.json` keeps them: the first checked
/// at 71% with its list matched, the second stopped with a problem before its check, the third
/// checked at 88% with a list no file backs. With `pictures`, the last check's two pictures are
/// kept (drawn here: a page with a header, a card and lines of text, the build a little off).
fn rounds_project(root: &std::path::Path, pictures: bool) -> Option<craft_anything_engine::workspace::Workspace> {
    use craft_anything_engine::tools::web_common::{Image, encode_png};
    use craft_anything_engine::workspace::rounds::{self, ChangeItem, ChangeList, FileChanges, ListVerdict, RoundCheck, RoundEnd, RoundRecord, RoundUsage};
    use craft_anything_engine::workspace::{CheckResult, Claim, Status, TargetRef, Workspace};
    let _ = std::fs::remove_dir_all(root);
    let mut ws = Workspace::create(root, "example.com", "Recreate this website", TargetRef::Website { url: "https://example.com".into() }).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or_default();
    let minutes = |m: u64| now.saturating_sub(m * 60_000);
    let claim = |t: &str, ok, why: &str| Claim::new(t, ok, why);
    let check = |round: u32, s: f64, at_ms, claims| CheckResult {
        similarity: Some(s),
        at_ms,
        claims,
        ..CheckResult::new(CheckResult::WEB_VISUAL, round, true, "compared")
    };
    ws.manifest.checks = vec![
        check(
            1,
            71.2,
            minutes(95),
            vec![
                claim("The start page loads every file it asks for", true, ""),
                claim("The start page doesn't scroll sideways at 390 px", false, "it's 436 px wide"),
            ],
        ),
        check(
            2,
            79.6,
            minutes(70),
            vec![claim("The start page loads every file it asks for", true, ""), claim("The start page doesn't scroll sideways at 390 px", true, "")],
        ),
        check(
            3,
            88.4,
            minutes(12),
            vec![
                claim("The start page loads every file it asks for", true, ""),
                claim("The start page doesn't scroll sideways at 390 px", true, ""),
                claim("/about doesn't scroll sideways at 390 px", false, "it's 412 px wide"),
            ],
        ),
    ];
    ws.manifest.number_checks();
    ws.manifest.status = Status::Ready;
    ws.manifest.stack = "React + Vite".into();
    ws.save().ok()?;
    let item = |text: &str, file: &str, matched| ChangeItem { text: text.into(), files: vec![file.into()], matched };
    let usage = |cost_usd| RoundUsage { turns: 6, input_tokens: 420_000, output_tokens: 18_000, cost_usd, ..RoundUsage::default() };
    let files = |added, modified, plus, minus| Some(FileChanges { added, modified, lines_added: plus, lines_removed: minus, ..FileChanges::default() });
    let rec = |started: u64, ended: u64, end, usage, files, check: Option<u32>, changes| RoundRecord {
        round: 0,
        started_ms: minutes(started),
        ended_ms: minutes(ended),
        ended: end,
        builder_worked: true,
        usage,
        files,
        files_not_counted: None,
        check: check.map(|round| RoundCheck { round, reused: false, results: Vec::new() }),
        changes,
        next: Vec::new(),
        builder: None,
        request_started_ms: None,
    };
    let first = ChangeList {
        items: vec![
            item("Built the page: a header, one centred card and a footer.", "src/App.jsx", Some(true)),
            item("Matched the card's font sizes and spacing to the original.", "src/index.css", Some(true)),
        ],
        verdict: ListVerdict::Checked,
        uncovered_files: 2,
        cut: false,
    };
    let second = ChangeList {
        items: vec![item("Made the card fit a phone's width.", "src/index.css", Some(true)), item("Added the /about page.", "src/About.jsx", Some(true))],
        verdict: ListVerdict::Checked,
        uncovered_files: 0,
        cut: false,
    };
    let third = ChangeList {
        items: vec![
            item("Made the header's blue match the original.", "src/index.css", Some(false)),
            item("Moved the link under the second paragraph.", "src/App.jsx", Some(false)),
        ],
        verdict: ListVerdict::Unverified,
        uncovered_files: 0,
        cut: false,
    };
    let records = [
        rec(110, 95, RoundEnd::Checked, usage(Some(1.42)), files(9, 0, 412, 0), Some(1), Some(first)),
        rec(94, 70, RoundEnd::Checked, usage(Some(0.88)), files(1, 3, 96, 31), Some(2), Some(second)),
        rec(69, 60, RoundEnd::Failed { why: "npm couldn't install react-router: the network was down.".into() }, usage(None), None, None, None),
        rec(30, 12, RoundEnd::Checked, usage(None), Some(FileChanges::default()), Some(3), Some(third)),
    ];
    for r in records {
        rounds::record(&ws.root, r).ok()?;
    }
    if pictures {
        // A page drawn from rectangles: the original, and the build with its header a shade off
        // and its card a little lower.
        let page = |header: [u8; 3], card_top: u32| {
            let (w, h) = (720u32, 900u32);
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let in_card = (110..610).contains(&x) && (card_top..card_top + 420).contains(&y);
                    let line =
                        in_card && (150..570).contains(&x) && [60, 110, 140, 170, 230, 260].iter().any(|t| (card_top + t..card_top + t + 12).contains(&y));
                    let c = if y < 72 {
                        header
                    } else if line {
                        [70, 74, 82]
                    } else if in_card {
                        [255, 255, 255]
                    } else {
                        [238, 240, 244]
                    };
                    rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
            encode_png(&Image { width: w, height: h, rgba }).ok()
        };
        let width = craft_anything_engine::settings::BuildSettings::default().widths().first().copied().unwrap_or(1440);
        let shot = format!("screenshot-{width}.png");
        // The check of the last round is the project's third: its pictures are kept by that number.
        let built = ws.checks_dir().join("round-3");
        let _ = std::fs::create_dir_all(&built);
        let _ = std::fs::create_dir_all(ws.capture_dir());
        if let (Some(original), Some(yours)) = (page([37, 99, 235], 140), page([59, 130, 246], 168)) {
            let _ = std::fs::write(ws.capture_dir().join(&shot), original);
            let _ = std::fs::write(built.join(&shot), yours);
        }
    }
    Some(ws)
}

/// The side panel's Overview and Checks over a project with rounds behind it.
fn side_scenes(out: &std::path::Path, w: f32, h: f32, scale: f32, want: &dyn Fn(&str) -> bool) {
    use craft_anything_ui_egui::state::{FeedItem, SideTab, UserItem};
    // Both pictures load in the background: wait for them before the picture is taken.
    let settle = |harness: &mut egui_kittest::Harness<'static, CraftApp>| {
        for _ in 0..40 {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    };
    let feed = || -> Vec<FeedItem> {
        vec![
            FeedItem::User(UserItem::Text("Recreate this website".into())),
            FeedItem::Agent {
                text: "Round 4 is checked: 88% alike. The header's blue and the link's place are closer now; /about still scrolls sideways on a phone.".into(),
                streaming: false,
            },
        ]
    };
    let usage = || {
        // Two rounds reported a price; the last two didn't, so the total is a part estimate.
        let mut u = craft_anything_engine::workspace::ProjectUsage { work_ms: 4_920_000, ..Default::default() };
        u.add_turn(840_000, 36_000, Some(2.30), true);
        u.add_turn(840_000, 36_000, None, false);
        craft_anything_ui_egui::usage::ProjectClock { saved: u, since: None, unreadable: false }
    };
    let app = move |ws: craft_anything_engine::workspace::Workspace, tab: SideTab| {
        move || {
            let mut a = demo::app(demo::engine(Mode::Beginner, true));
            a.usage.insert(ws.root.clone(), usage());
            a.state.feed = feed().into();
            a.workspace = Some(ws);
            a.state.screen = Screen::Project;
            a.state.side_tab = tab;
            a
        }
    };
    if want("zz-overview-ready")
        && let Some(ws) = rounds_project(&out.join("demo-rounds-ready"), true)
    {
        render(out, "zz-overview-ready", w, h, scale, app(ws, SideTab::Overview));
    }
    if want("zz-overview-narrowest")
        && let Some(ws) = rounds_project(&out.join("demo-rounds-narrow"), true)
    {
        let make = app(ws, SideTab::Overview);
        render(out, "zz-overview-narrowest", w, h, scale, move || {
            let mut a = make();
            a.state.side_width = 260.0;
            a
        });
    }
    if want("zz-checks")
        && let Some(ws) = rounds_project(&out.join("demo-rounds-checks"), true)
    {
        render_then(out, "zz-checks", w, h, scale, app(ws, SideTab::Checks), settle);
    }
    if want("zz-checks-no-pictures")
        && let Some(ws) = rounds_project(&out.join("demo-rounds-bare"), false)
    {
        render_then(out, "zz-checks-no-pictures", w, h, scale, app(ws, SideTab::Checks), settle);
    }
    // Mid-build, with the builder quiet past the warning's threshold (shortened here, so the
    // picture needn't wait three minutes). A follow-up's first round: the rounds before it belong
    // to earlier builds, and the run loop words its step "Improving the build…".
    // The second lists the project in the sidebar, whose row then says it may be stuck (R2.14).
    for (name, dir, listed) in [("zz-overview-building", "demo-rounds-building", false), ("zz-tell-me-sidebar-stuck", "demo-rounds-stuck", true)] {
        if !want(name) {
            continue;
        }
        let Some(mut ws) = rounds_project(&out.join(dir), false) else { continue };
        use craft_anything_ai::rebuild::{RunOptions, RunSet, StandIns, Step};
        ws.manifest.status = craft_anything_engine::workspace::Status::Building;
        let _ = ws.save();
        let make = app(ws, SideTab::Overview);
        render_then(
            out,
            name,
            w,
            h,
            scale,
            move || {
                let mut a = make();
                a.stall_after = std::time::Duration::from_secs(1);
                a.runs = RunSet::new(1).with_starter(StandIns::new().starter());
                if let Some(ws) = a.workspace.clone() {
                    if listed {
                        a.projects.push(ws.clone());
                    }
                    let _ = a.runs.start(&a.hub, ws, RunOptions::default());
                }
                a.state.feed.push(FeedItem::Step { step: Step::Build, text: "Improving the build…".into() });
                a
            },
            |harness| {
                std::thread::sleep(std::time::Duration::from_millis(2_100));
                for _ in 0..8 {
                    harness.step();
                }
            },
        );
    }
    // Suggested next requests after a finished build: the fix for the requirement the last check
    // left unmet, then what the builder proposed in one more round.
    let proposing = |root: std::path::PathBuf, next: Vec<&'static str>| {
        use craft_anything_engine::workspace::rounds::{self, OpenRound, RoundEnd};
        let ws = rounds_project(&root, true)?;
        let mut r = OpenRound::check_only().finish(&ws, RoundEnd::Checked, None, &craft_anything_engine::CancelToken::default());
        r.next = next.into_iter().map(String::from).collect();
        rounds::record(&ws.root, r).ok()?;
        Some(ws)
    };
    const LONG: &str = "Make every page of the site load faster on slow phone connections and keep its pictures sharp";
    for (name, width, height, next) in [
        ("zz-try-next", w, h, vec!["Add a dark theme", "Add a contact form"]),
        ("zz-try-next-narrowest", 760.0, 520.0, vec!["Add a dark theme", "Add a contact form"]),
        ("zz-try-next-long", w, h, vec![LONG, "Add a dark theme"]),
        ("zz-try-next-long-narrowest", 760.0, 520.0, vec![LONG, "Add a dark theme"]),
    ] {
        if want(name)
            && let Some(ws) = proposing(out.join(format!("demo-{name}")), next)
        {
            render_then(out, name, width, height, scale, app(ws, SideTab::Overview), settle);
        }
    }
    // Requests queued for after the build (R2.14): "Queue for after" beside Send while it builds;
    // two queued, the line closed, then open; held after a build that stopped before it was ready,
    // with "Send now"; and the smallest window with the list open. Stand-in builds only.
    for (name, width, height, queued, open, failed) in [
        ("zz-queued-building", w, h, 0, false, false),
        ("zz-queued-two", w, h, 2, false, false),
        ("zz-queued-open", w, h, 2, true, false),
        ("zz-queued-held-failed", w, h, 2, true, true),
        ("zz-queued-smallest-open", 760.0, 520.0, 3, true, false),
    ] {
        use craft_anything_ai::rebuild::{RunEvent, RunOptions, RunSet, StandIns};
        use craft_anything_engine::workspace::follow_ups;
        if !want(name) {
            continue;
        }
        let Some(ws) = rounds_project(&out.join(format!("demo-{name}")), false) else { continue };
        let requests = ["Add a contact form", "Then a dark theme\nThe same colours as the original's, darker.", "Make the menu open on a tap"];
        for text in requests.iter().take(queued) {
            let _ = follow_ups::add(&ws.root, text);
        }
        let (runs, root) = (StandIns::new(), ws.root.clone());
        let make = app(ws, SideTab::Overview);
        let starter = runs.clone();
        render_then(
            out,
            name,
            width,
            height,
            scale,
            move || {
                let mut a = make();
                a.runs = RunSet::new(1).with_starter(starter.starter());
                if let Some(ws) = a.workspace.clone() {
                    let _ = a.runs.start(&a.hub, ws, RunOptions::default());
                }
                a.state.project_input = if queued == 0 { "Add a contact form".into() } else { String::new() };
                a
            },
            move |harness| {
                use egui_kittest::kittest::Queryable as _;
                if failed {
                    runs.send(&root, RunEvent::Finished { ok: false, message: "npm couldn't install react.".into(), paused: false });
                }
                settle(harness);
                if open
                    && let Some(line) =
                        harness.query_by(|n| n.role() == egui::accesskit::Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Queued (")))
                {
                    line.click();
                }
                settle(harness);
            },
        );
    }
    if want("zz-overview-new-project") {
        let root = out.join("demo-new-project");
        let _ = std::fs::remove_dir_all(&root);
        if let Ok(ws) = craft_anything_engine::workspace::Workspace::create(&root, "Snake", "A snake game", craft_anything_engine::workspace::TargetRef::None) {
            render(out, "zz-overview-new-project", w, h, scale, move || {
                let mut a = demo::app(demo::engine(Mode::Beginner, true));
                a.state.feed = vec![FeedItem::User(UserItem::Text("A snake game".into()))].into();
                a.workspace = Some(ws);
                a.state.screen = Screen::Project;
                a
            });
        }
    }
}
