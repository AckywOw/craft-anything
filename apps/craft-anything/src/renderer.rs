//! Windows: which way the window draws, and the next one to try after a start that failed (#794).
//!
//! DX12 on the graphics card is the usual way. Some systems refuse it in a way no driver update
//! fixes: there `CreatePipelineState` rejects egui's own pipeline (`egui_pipeline`, "The parameter
//! is incorrect", 0x80070057) on AMD, Intel and NVIDIA cards alike, and on WARP too, while Vulkan or
//! OpenGL draw fine. Software (WARP) alone was the only retry, so such a start failed every time.
//!
//! So the renderers form a chain, DX12 → WARP → Vulkan → OpenGL. Each start writes the renderer it
//! uses here before the window is asked for; a start that never opened its window (see
//! [`crate::start_guard`]) makes the next one take the next renderer, and a renderer that worked is
//! kept. That covers a driver that crashes the process natively as well as a wgpu error the app
//! catches. Vulkan and OpenGL come last because loading their drivers is what crashed some Intel
//! systems before any window (#196, #394): they are reached only once DX12 has failed.
//!
//! The choice is kept for this app version only: an update starts from DX12 again, so a system that
//! was fixed meanwhile is back on the fast way. `WGPU_BACKEND` and `CRAFT_ANYTHING_RENDERER` still
//! decide when set, and then nothing here is used.
//!
//! The person may also choose a renderer in Settings (R5.2: a Radeon that keeps a core busy on DX12
//! idles on OpenGL). Then every start uses it and the chain's file is left alone, unless a start
//! with it never opened its window: that is kept in a second file beside the first ([`Mark`]), and
//! from the next start the chain decides again, as with Automatic, until a start happens with
//! another choice (or the app is updated). A choice whose mark can't be saved isn't used at all,
//! so a failing one can't be picked again and again. Settings itself is never rewritten; the app
//! says why the choice is set aside.

use craft_anything_engine::settings::RendererChoice;
use std::path::{Path, PathBuf};

/// Beside the settings, with `desktop.log` and the start mark.
const FILE: &str = "renderer";
/// Beside it: the renderer chosen in Settings that the last start used, and whether it failed.
const CHOSEN_FILE: &str = "chosen-renderer";
/// The file's own format, so a later one can read it or start afresh.
const FORMAT: u32 = 1;

/// A way to draw the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    /// DX12 on the graphics card.
    Dx12,
    /// DX12 with Windows' software renderer.
    Warp,
    Vulkan,
    Gl,
}

/// The order they are tried in.
const CHAIN: [Renderer; 4] = [Renderer::Dx12, Renderer::Warp, Renderer::Vulkan, Renderer::Gl];

impl Renderer {
    /// The same renderer as Settings names it: its word and title are the ones used here.
    pub fn choice(self) -> RendererChoice {
        match self {
            Renderer::Dx12 => RendererChoice::Dx12,
            Renderer::Warp => RendererChoice::Warp,
            Renderer::Vulkan => RendererChoice::Vulkan,
            Renderer::Gl => RendererChoice::Gl,
        }
    }

    /// The renderer chosen in Settings; `None` for Automatic.
    pub fn chosen(choice: RendererChoice) -> Option<Self> {
        CHAIN.into_iter().find(|r| r.choice() == choice)
    }

    pub fn name(self) -> &'static str {
        self.choice().name()
    }

    /// What people read in the start-failure dialog (and in Settings).
    #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows picks its renderer"))]
    pub fn title(self) -> &'static str {
        self.choice().title()
    }

    fn from_name(name: &str) -> Option<Self> {
        CHAIN.into_iter().find(|r| r.name() == name)
    }

    /// The one to try after this one failed; `None` after the last.
    pub fn next(self) -> Option<Self> {
        CHAIN.iter().position(|r| *r == self).and_then(|i| CHAIN.get(i.saturating_add(1))).copied()
    }

    /// Whether this one draws with WARP.
    #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows picks its renderer"))]
    pub fn software(self) -> bool {
        self == Renderer::Warp
    }

    #[cfg(windows)]
    pub fn backends(self) -> eframe::wgpu::Backends {
        use eframe::wgpu::Backends;
        match self {
            Renderer::Dx12 | Renderer::Warp => Backends::DX12,
            Renderer::Vulkan => Backends::VULKAN,
            Renderer::Gl => Backends::GL,
        }
    }
}

/// The renderer for this start: the remembered one, or the next after it when the last start never
/// opened its window. After the last there's nothing new to try, so it starts over from DX12 (the
/// driver may have been updated meanwhile) rather than staying on one that failed.
pub fn choose(remembered: Option<Renderer>, last_start_failed: bool) -> Renderer {
    let current = remembered.unwrap_or(Renderer::Dx12);
    if last_start_failed { current.next().unwrap_or(Renderer::Dx12) } else { current }
}

/// Whether a start that failed before its window should start again at once with the next
/// renderer, and which: only when wgpu said what went wrong (any other early bug isn't the
/// renderer's fault, and the next start moves on anyway), and only while there is a next one, so
/// it never loops.
pub fn relaunch_with(current: Renderer, error: &str) -> Option<Renderer> {
    if graphics_error(error) { current.next() } else { None }
}

fn graphics_error(error: &str) -> bool {
    error.to_ascii_lowercase().contains("wgpu")
}

/// What the start before this one did with the renderer chosen in Settings, for this app version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// No choice was used (Automatic, or the environment decided), or the mark is another version's.
    None,
    /// A start used this choice; whether its window opened is the start mark's to say.
    Trying(Renderer),
    /// A start with this choice never opened its window: it is set aside until another is chosen.
    Failed(Renderer),
}

/// The person's choice, set aside for this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetAside {
    pub chosen: Renderer,
    pub why: Why,
}

/// Why the chosen renderer isn't used this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The start before this one used it and never opened its window.
    JustFailed,
    /// An earlier start with it never opened its window, and it is still the choice.
    Failed,
    /// Its mark couldn't be saved, so a start with it that failed would be tried again and again:
    /// it isn't used until the mark can be saved.
    MarkNotSaved,
}

/// How this start draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// `WGPU_BACKEND` or `CRAFT_ANYTHING_RENDERER` decide.
    Environment,
    /// The renderer chosen in Settings; `then` is what the next start draws with if this one never
    /// opens its window.
    Chosen { renderer: Renderer, then: Renderer },
    /// The chain, as with Automatic; `set_aside` when it stands in for a choice that failed.
    Chain { renderer: Renderer, set_aside: Option<SetAside> },
}

/// The renderer for this start, in this order: the environment, the person's choice in Settings
/// (`chosen`, `None` for Automatic) unless a start with it never opened its window, then the chain
/// ([`choose`]). A choice that failed doesn't move the chain on, as the chain's own renderer wasn't
/// the one that failed, unless it is that same renderer.
pub fn decide(environment: bool, chosen: Option<Renderer>, mark: Mark, remembered: Option<Renderer>, last_start_failed: bool) -> Pick {
    if environment {
        return Pick::Environment;
    }
    match chosen {
        Some(c) if mark == Mark::Failed(c) => {
            Pick::Chain { renderer: choose(remembered, last_start_failed), set_aside: Some(SetAside { chosen: c, why: Why::Failed }) }
        }
        Some(c) if last_start_failed && mark == Mark::Trying(c) => {
            Pick::Chain { renderer: after_choice_failed(remembered, c), set_aside: Some(SetAside { chosen: c, why: Why::JustFailed }) }
        }
        Some(c) => Pick::Chosen { renderer: c, then: after_choice_failed(remembered, c) },
        None => Pick::Chain { renderer: choose(remembered, last_start_failed), set_aside: None },
    }
}

/// The pick this start really uses, once [`set_mark`] said whether the chosen renderer's `trying`
/// mark was saved. Without it the next start couldn't tell that this one failed with the choice,
/// and would pick it again (and an automatic relaunch would loop): so the chain decides, exactly as
/// with Automatic, and the choice is set aside for this start. Any other pick is kept.
pub fn with_mark_saved(pick: Pick, mark_saved: bool, remembered: Option<Renderer>, last_start_failed: bool) -> Pick {
    match pick {
        Pick::Chosen { renderer, .. } if !mark_saved => {
            Pick::Chain { renderer: choose(remembered, last_start_failed), set_aside: Some(SetAside { chosen: renderer, why: Why::MarkNotSaved }) }
        }
        other => other,
    }
}

/// The chain's renderer after a start with the chosen `failed` never opened its window: the chain
/// stays where it was, unless it was on that same renderer.
fn after_choice_failed(remembered: Option<Renderer>, failed: Renderer) -> Renderer {
    choose(remembered, remembered.unwrap_or(Renderer::Dx12) == failed)
}

impl Pick {
    /// The renderer this start draws with; `None` when the environment decides.
    pub fn renderer(self) -> Option<Renderer> {
        match self {
            Pick::Environment => None,
            Pick::Chosen { renderer, .. } | Pick::Chain { renderer, .. } => Some(renderer),
        }
    }

    /// What the next start draws with if this one never opens its window.
    pub fn after_failure(self) -> Option<Renderer> {
        match self {
            Pick::Environment => None,
            Pick::Chosen { then, .. } => Some(then),
            Pick::Chain { renderer, .. } => Some(choose(Some(renderer), true)),
        }
    }

    /// Whether a start that failed before its window should start again at once, and with which
    /// renderer (see [`relaunch_with`]). After the chosen renderer the chain takes over (a choice is
    /// only used once its `trying` mark is saved, [`with_mark_saved`], so the next start sees it
    /// failed), and the chain ends after OpenGL. The caller relaunches only when this start's mark
    /// or remembered renderer was saved, so the next start can see where this one got to.
    pub fn relaunch_with(self, error: &str) -> Option<Renderer> {
        match self {
            Pick::Environment => None,
            Pick::Chosen { then, .. } => graphics_error(error).then_some(then),
            Pick::Chain { renderer, .. } => relaunch_with(renderer, error),
        }
    }
}

fn chosen_file(dir: &Path) -> PathBuf {
    dir.join(CHOSEN_FILE)
}

/// What the last start did with the chosen renderer, for this app version. A file from another
/// version or format, or one that can't be read, means [`Mark::None`].
pub fn mark(dir: &Path, app_version: &str) -> Mark {
    let Ok(text) = std::fs::read_to_string(chosen_file(dir)) else { return Mark::None };
    let mut format = None;
    let mut version = None;
    let mut renderer = None;
    let mut state = None;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("format", v)) => format = v.trim().parse::<u32>().ok(),
            Some(("app", v)) => version = Some(v.trim()),
            Some(("renderer", v)) => renderer = Renderer::from_name(v.trim()),
            Some(("state", v)) => state = Some(v.trim()),
            _ => {}
        }
    }
    match (format == Some(FORMAT) && version == Some(app_version), renderer, state) {
        (true, Some(r), Some("trying")) => Mark::Trying(r),
        (true, Some(r), Some("failed")) => Mark::Failed(r),
        _ => Mark::None,
    }
}

/// Keeps what this start does with the chosen renderer, before the window is asked for;
/// [`Mark::None`] removes the file. Whether that worked: a mark that couldn't be saved is logged,
/// and the caller must not use the choice ([`with_mark_saved`]).
pub fn set_mark(dir: &Path, app_version: &str, mark: Mark) -> bool {
    let (renderer, state) = match mark {
        Mark::None => {
            return match std::fs::remove_file(chosen_file(dir)) {
                Ok(()) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                Err(e) => {
                    log::warn!("couldn't clear the chosen renderer's mark: {e}");
                    false
                }
            };
        }
        Mark::Trying(r) => (r, "trying"),
        Mark::Failed(r) => (r, "failed"),
    };
    let text = format!("format={FORMAT}\napp={app_version}\nrenderer={}\nstate={state}\n", renderer.name());
    let saved = std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|()| craft_anything_platform::fs::write_atomic(&chosen_file(dir), text.as_bytes()).map_err(|e| e.to_string()));
    if let Err(e) = &saved {
        log::warn!("couldn't keep the chosen renderer's mark: {e}");
    }
    saved.is_ok()
}

fn file(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The renderer remembered for this app version, if any. A file from another version, another
/// format or one that can't be read means none.
pub fn remembered(dir: &Path, app_version: &str) -> Option<Renderer> {
    let text = std::fs::read_to_string(file(dir)).ok()?;
    let mut format = None;
    let mut version = None;
    let mut renderer = None;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("format", v)) => format = v.trim().parse::<u32>().ok(),
            Some(("app", v)) => version = Some(v.trim()),
            Some(("renderer", v)) => renderer = Renderer::from_name(v.trim()),
            _ => {}
        }
    }
    (format == Some(FORMAT) && version == Some(app_version)).then_some(renderer).flatten()
}

/// Remembers the renderer this start uses, before the window is asked for; whether that worked.
/// Best effort: a folder that can't be written to only means no fallback (and no relaunch).
pub fn remember(dir: &Path, app_version: &str, renderer: Renderer) -> bool {
    let text = format!("format={FORMAT}\napp={app_version}\nrenderer={}\n", renderer.name());
    let saved = std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|()| craft_anything_platform::fs::write_atomic(&file(dir), text.as_bytes()).map_err(|e| e.to_string()));
    if let Err(e) = &saved {
        log::warn!("couldn't remember the renderer: {e}");
    }
    saved.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #794: DX12 and WARP both refused egui's pipeline, Vulkan drew. Each failed start moves on one
    /// step, a start that opened its window stays where it is, and after OpenGL it starts over.
    #[test]
    fn each_failed_start_tries_the_next_renderer_and_a_working_one_is_kept() {
        assert_eq!(choose(None, false), Renderer::Dx12, "a first start draws the usual way");
        assert_eq!(choose(None, true), Renderer::Warp, "the old fallback is still the first retry");
        assert_eq!(choose(Some(Renderer::Warp), true), Renderer::Vulkan);
        assert_eq!(choose(Some(Renderer::Vulkan), true), Renderer::Gl);
        assert_eq!(choose(Some(Renderer::Gl), true), Renderer::Dx12, "after the last, start over");
        assert_eq!(choose(Some(Renderer::Vulkan), false), Renderer::Vulkan, "one that worked is kept");
    }

    #[test]
    fn only_a_graphics_error_starts_again_and_never_past_the_last() {
        let text = "internal error before the window was shown: wgpu error: Validation Error\n\nCaused by:\n  In Device::create_render_pipeline, label = 'egui_pipeline'";
        assert_eq!(relaunch_with(Renderer::Dx12, text), Some(Renderer::Warp));
        assert_eq!(relaunch_with(Renderer::Warp, text), Some(Renderer::Vulkan));
        assert_eq!(relaunch_with(Renderer::Gl, text), None, "nothing left: the dialog says why");
        assert_eq!(relaunch_with(Renderer::Dx12, "internal error before the window was shown: settings"), None);
    }

    #[test]
    fn the_choice_is_kept_for_this_version_only() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("config");
        assert_eq!(remembered(&dir, "0.4.0"), None, "nothing yet");
        remember(&dir, "0.4.0", Renderer::Vulkan);
        assert_eq!(remembered(&dir, "0.4.0"), Some(Renderer::Vulkan));
        assert_eq!(remembered(&dir, "0.4.1"), None, "an update starts from DX12 again");
        remember(&dir, "0.4.0", Renderer::Gl);
        assert_eq!(remembered(&dir, "0.4.0"), Some(Renderer::Gl), "the latest is kept");
    }

    #[test]
    fn a_file_we_cannot_read_means_none_and_no_crash() {
        let d = tempfile::tempdir().unwrap();
        for text in ["", "renderer=vulkan", "format=2\napp=0.4.0\nrenderer=vulkan", "format=1\napp=0.4.0\nrenderer=metal", "\u{0}\u{ff}garbage"] {
            std::fs::write(file(d.path()), text).unwrap();
            assert_eq!(remembered(d.path(), "0.4.0"), None, "{text:?}");
        }
        // A folder that is a file: nothing written, nothing remembered.
        let not_a_folder = d.path().join("not-a-folder");
        std::fs::write(&not_a_folder, "").unwrap();
        remember(&not_a_folder, "0.4.0", Renderer::Gl);
        assert_eq!(remembered(&not_a_folder, "0.4.0"), None);
    }

    /// R5.2: the environment still wins, a renderer chosen in Settings beats the remembered chain
    /// and leaves it where it was, and Automatic is the chain exactly as before.
    #[test]
    fn the_environment_beats_the_choice_and_the_choice_beats_the_chain() {
        let remembered = [None, Some(Renderer::Dx12), Some(Renderer::Warp), Some(Renderer::Vulkan), Some(Renderer::Gl)];
        for chosen in [None, Some(Renderer::Gl), Some(Renderer::Vulkan)] {
            assert_eq!(decide(true, chosen, Mark::None, Some(Renderer::Vulkan), true), Pick::Environment);
        }
        for r in remembered {
            for failed in [false, true] {
                assert_eq!(
                    decide(false, None, Mark::None, r, failed),
                    Pick::Chain { renderer: choose(r, failed), set_aside: None },
                    "Automatic: {r:?} {failed}"
                );
                let mark = Mark::Trying(Renderer::Warp); // A choice since changed back to Automatic.
                assert_eq!(decide(false, None, mark, r, failed).renderer(), Some(choose(r, failed)));
                let chosen = decide(false, Some(Renderer::Gl), Mark::None, r, failed);
                assert!(matches!(chosen, Pick::Chosen { renderer: Renderer::Gl, .. }), "the choice beats {r:?}: {chosen:?}");
            }
        }
        // A start with the choice that opened its window keeps the choice.
        assert!(matches!(decide(false, Some(Renderer::Gl), Mark::Trying(Renderer::Gl), None, false), Pick::Chosen { renderer: Renderer::Gl, .. }));
        // A failed start that used another choice says nothing against this one.
        assert!(matches!(decide(false, Some(Renderer::Gl), Mark::Trying(Renderer::Vulkan), None, true), Pick::Chosen { renderer: Renderer::Gl, .. }));
    }

    /// Never locked out: a start with the chosen renderer that never opened its window hands the
    /// next starts to the chain, which then moves on by its own failures, until another is chosen.
    #[test]
    fn a_chosen_renderer_that_failed_is_set_aside_for_the_chain() {
        let just_failed = decide(false, Some(Renderer::Gl), Mark::Trying(Renderer::Gl), Some(Renderer::Dx12), true);
        let Pick::Chain { renderer, set_aside: Some(set_aside) } = just_failed else { panic!("{just_failed:?}") };
        assert_eq!((set_aside.chosen, set_aside.why), (Renderer::Gl, Why::JustFailed));
        assert_eq!(renderer, Renderer::Dx12, "DX12 didn't fail, OpenGL did: the chain stays where it was");
        // The chain was on the same renderer that failed: it moves on from it.
        assert_eq!(decide(false, Some(Renderer::Dx12), Mark::Trying(Renderer::Dx12), None, true).renderer(), Some(Renderer::Warp));
        // While the mark stands, the chain decides as with Automatic, failures and all.
        for (r, failed) in [(None, false), (Some(Renderer::Warp), true), (Some(Renderer::Vulkan), false)] {
            let later = decide(false, Some(Renderer::Gl), Mark::Failed(Renderer::Gl), r, failed);
            assert_eq!(later, Pick::Chain { renderer: choose(r, failed), set_aside: Some(SetAside { chosen: Renderer::Gl, why: Why::Failed }) });
        }
        // Another choice is tried again.
        assert!(matches!(decide(false, Some(Renderer::Vulkan), Mark::Failed(Renderer::Gl), None, false), Pick::Chosen { renderer: Renderer::Vulkan, .. }));
    }

    /// The dialog and the relaunch after a chosen renderer failed both go where the next start
    /// will: the chain, not the choice and not the choice's neighbour.
    #[test]
    fn after_a_chosen_renderer_fails_the_next_start_is_the_chains() {
        let wgpu = "internal error before the window was shown: wgpu error: Validation Error";
        for remembered in [None, Some(Renderer::Warp), Some(Renderer::Gl)] {
            for chosen in [Renderer::Dx12, Renderer::Vulkan, Renderer::Gl] {
                let pick = decide(false, Some(chosen), Mark::None, remembered, false);
                let next = decide(false, Some(chosen), Mark::Trying(chosen), remembered, true).renderer();
                assert_eq!(pick.after_failure(), next, "{chosen:?} after {remembered:?}");
                assert_eq!(pick.relaunch_with(wgpu), next);
                assert_ne!(next, Some(chosen), "never the one that just failed");
                assert_eq!(pick.relaunch_with("internal error before the window was shown: settings"), None);
            }
        }
        let chain = decide(false, None, Mark::None, Some(Renderer::Warp), false);
        assert_eq!(chain.relaunch_with(wgpu), relaunch_with(Renderer::Warp, wgpu), "the chain's own relaunch is unchanged");
        assert_eq!(Pick::Environment.relaunch_with(wgpu), None);
    }

    /// A choice whose `trying` mark couldn't be saved is not used: the next start couldn't tell
    /// that this one failed with it, so it would pick it again, and a relaunch would loop. The chain
    /// decides as with Automatic, and relaunches from it move along the chain and end.
    #[test]
    fn a_choice_whose_mark_wasnt_saved_is_not_used_and_relaunches_end() {
        let wgpu = "internal error before the window was shown: wgpu error: Validation Error";
        for chosen in [Renderer::Dx12, Renderer::Warp, Renderer::Gl] {
            for (remembered, failed) in [(None, false), (Some(Renderer::Vulkan), true)] {
                let wanted = decide(false, Some(chosen), Mark::None, remembered, failed);
                assert_eq!(with_mark_saved(wanted, true, remembered, failed), wanted, "a saved mark changes nothing");
                let used = with_mark_saved(wanted, false, remembered, failed);
                let Pick::Chain { renderer, set_aside: Some(s) } = used else { panic!("{used:?}") };
                assert_eq!(Some(renderer), decide(false, None, Mark::None, remembered, failed).renderer(), "as Automatic would");
                assert_eq!((s.chosen, s.why), (chosen, Why::MarkNotSaved));
            }
            // Each relaunched start can't save the mark either: every one is the chain's, it moves
            // on, and it stops after OpenGL.
            let (mut remembered, mut failed, mut starts) = (None, false, 0);
            loop {
                starts += 1;
                assert!(starts <= CHAIN.len(), "relaunches never end with {chosen:?}");
                let used = with_mark_saved(decide(false, Some(chosen), Mark::None, remembered, failed), false, remembered, failed);
                assert!(matches!(used, Pick::Chain { .. }), "the choice is never used: {used:?}");
                let Some(next) = used.relaunch_with(wgpu) else { break };
                assert_eq!(Some(next), used.after_failure());
                (remembered, failed) = (used.renderer(), true);
            }
        }
        // Other picks are kept as they are.
        assert_eq!(with_mark_saved(Pick::Environment, false, None, true), Pick::Environment);
        let chain = decide(false, None, Mark::None, Some(Renderer::Warp), false);
        assert_eq!(with_mark_saved(chain, false, Some(Renderer::Warp), false), chain);
    }

    #[test]
    fn the_chosen_mark_is_kept_for_this_version_and_cleared() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("config");
        assert_eq!(mark(&dir, "0.7.0"), Mark::None);
        // A folder where the mark would go is no mark saved.
        std::fs::create_dir_all(chosen_file(&dir)).unwrap();
        assert!(!set_mark(&dir, "0.7.0", Mark::Trying(Renderer::Gl)));
        assert_eq!(mark(&dir, "0.7.0"), Mark::None);
        std::fs::remove_dir(chosen_file(&dir)).unwrap();
        assert!(set_mark(&dir, "0.7.0", Mark::Trying(Renderer::Gl)));
        assert_eq!(mark(&dir, "0.7.0"), Mark::Trying(Renderer::Gl));
        assert_eq!(remembered(&dir, "0.7.0"), None, "the chain's file isn't touched");
        set_mark(&dir, "0.7.0", Mark::Failed(Renderer::Gl));
        assert_eq!(mark(&dir, "0.7.0"), Mark::Failed(Renderer::Gl));
        assert_eq!(mark(&dir, "0.7.1"), Mark::None, "an update tries the choice again");
        set_mark(&dir, "0.7.0", Mark::None);
        assert_eq!(mark(&dir, "0.7.0"), Mark::None);
        set_mark(&dir, "0.7.0", Mark::None);
        for text in ["", "format=1\napp=0.7.0\nrenderer=gl\nstate=maybe", "format=1\napp=0.7.0\nrenderer=metal\nstate=failed", "\u{0}\u{ff}"] {
            std::fs::write(chosen_file(&dir), text).unwrap();
            assert_eq!(mark(&dir, "0.7.0"), Mark::None, "{text:?}");
        }
    }

    /// Settings shows the engine's titles and stores its words; the app's are the same ones.
    #[test]
    fn every_choice_but_automatic_is_a_renderer_with_the_same_word_and_title() {
        let renderers: Vec<Renderer> = RendererChoice::ALL.into_iter().filter_map(Renderer::chosen).collect();
        assert_eq!(renderers, CHAIN, "each renderer once, Automatic none");
        for r in CHAIN {
            assert_eq!(Renderer::chosen(r.choice()), Some(r));
            assert_eq!(Renderer::from_name(r.choice().name()), Some(r), "the remembered file reads Settings' words");
        }
    }

    #[test]
    fn names_round_trip() {
        for r in CHAIN {
            assert_eq!(Renderer::from_name(r.name()), Some(r));
        }
        assert_eq!(Renderer::Gl.next(), None);
    }
}
