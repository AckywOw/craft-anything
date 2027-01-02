//! Design system: two themes (Studio dark, Studio Light), colour tokens, radii and type.
//!
//! A calm desktop look: neutral graphite (or near-white) surfaces, a slightly darker sidebar,
//! lightly rounded cards and controls, sentence-case Figtree throughout, and ink-filled main buttons.
//! Indigo is the app colour for highlights, progress, links and selection.
//! Widgets read [`Tokens::get`] instead of hard-coding colours, so a theme switch applies everywhere.
//! Surfaces come in four levels ([`Surface`]), each a visible step from the next; status colours
//! (success, warning, danger, info) and the confidence colours each have a value per theme that
//! reads as text on every surface, and status colours a soft wash for their background.

use craft_anything_engine::evidence::Confidence;
use craft_behavior::MotionMode;
use craft_theme::{Mode, Rgba, TypeStyle};
use craft_ui::fonts::{EmbeddedFace, Family, FontRef, I18nScripts, SEMIBOLD, Stack, UiFonts};
use craft_ui::runtime::env::{ThemeScope, with_env};
use craft_ui::style::{TokenAdjust, TokenCx};
use egui::epaint::text::VariationCoords;
use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, FontTweak, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeKind {
    #[default]
    Studio,
    StudioLight,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 2] = [ThemeKind::Studio, ThemeKind::StudioLight];

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Studio => "Studio (dark)",
            ThemeKind::StudioLight => "Studio Light",
        }
    }

    /// The value stored in `settings.theme`.
    pub fn id(self) -> &'static str {
        match self {
            ThemeKind::Studio => "studio",
            ThemeKind::StudioLight => "studio-light",
        }
    }

    pub fn from_id(s: &str) -> ThemeKind {
        match s.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "studio-light" | "light" => ThemeKind::StudioLight,
            _ => ThemeKind::Studio,
        }
    }
}

/// `settings.theme` for following the system's light or dark appearance, the default.
pub const SYSTEM: &str = "system";

/// Whether the stored choice follows the system (an empty one, from an older file, does too).
pub fn follows_system(choice: &str) -> bool {
    let c = choice.trim();
    c.is_empty() || c.eq_ignore_ascii_case(SYSTEM)
}

/// The theme to draw with: a stored Studio or Studio Light as it is, System by the system's
/// appearance (`ctx.system_theme()`), and dark when the system doesn't say.
pub fn resolve(choice: &str, system: Option<egui::Theme>) -> ThemeKind {
    match (follows_system(choice), system) {
        (true, Some(egui::Theme::Light)) => ThemeKind::StudioLight,
        (true, _) => ThemeKind::Studio,
        (false, _) => ThemeKind::from_id(choice),
    }
}

/// The four surface levels, lowest first: each is at least [`SURFACE_STEP`] in contrast from the
/// next, in every theme, so a pane, a page, a card on it and a chip on that read as separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// Title bar, rails and side panes (`Tokens::chrome`), a step below the page.
    Pane,
    /// The main reading surface behind cards (`Tokens::canvas`).
    Page,
    /// A card on the page (`Tokens::card`).
    Card,
    /// A step from a card: chips, pills and hovered cards (`Tokens::raised`).
    Raised,
}

impl Surface {
    /// Every level, lowest first: neighbours in this list are the ones drawn on each other.
    pub const ALL: [Surface; 4] = [Surface::Pane, Surface::Page, Surface::Card, Surface::Raised];
}

/// The least contrast between two neighbouring surface levels.
pub const SURFACE_STEP: f32 = 1.15;

/// How strongly a confidence colour tints the badge it labels.
pub const CONFIDENCE_TINT: f32 = 0.13;

/// Colour and shape tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub kind: ThemeKind,
    /// Title bar, rails, panels ([`Surface::Pane`]).
    pub chrome: Color32,
    /// The main reading surface behind cards ([`Surface::Page`]).
    pub canvas: Color32,
    /// [`Surface::Card`].
    pub card: Color32,
    pub card_border: Color32,
    /// A step from `card`: hovered cards, chips ([`Surface::Raised`]).
    pub raised: Color32,
    /// What can be typed in or pressed: a shade lighter than the card it sits on, so it reads
    /// as something to use.
    pub field: Color32,
    pub field_border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub icon: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Indigo that reads as text on the theme's surfaces.
    pub accent_ink: Color32,
    /// Indigo wash for soft highlights.
    pub accent_soft: Color32,
    /// The mark of what was asked to be found again (a saved selection's messages), which stands
    /// out from its wash and from the page, and that wash: a warm yellow, so neither is taken for
    /// what is ticked or matches a search.
    pub located: Color32,
    pub located_soft: Color32,
    /// Text drawn on an `accent` fill.
    pub on_accent: Color32,
    pub separator: Color32,
    /// A rule that parts things the eye must tell apart (the requests in "Needs you"): 3:1 against
    /// a card and a raised surface, where [Tokens::separator] is only a hint.
    pub divider: Color32,
    /// A scroll bar's rail, shown with the pointer on the bar: the text colour, see-through, so it
    /// reads as a groove on every surface it sits on. egui draws the rail in `extreme_bg_color`,
    /// which [`apply`] sets to this; [`scroll_style`] hides it at rest.
    pub scroll_rail: Color32,
    /// The colour every shadow is drawn in.
    pub shadow: Color32,
    /// Under something that sits just above its surface: the prompt box.
    pub shadow_sm: egui::Shadow,
    /// Under menus, popups and the cards that float over others.
    pub shadow_md: egui::Shadow,
    /// Under windows and dialogs.
    pub shadow_lg: egui::Shadow,
    /// Status colours: text and icons in them read on every surface.
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub info: Color32,
    /// Soft washes of the status colours, for the background of a status label or a notice; the
    /// status colour reads as text on them.
    pub danger_soft: Color32,
    pub warning_soft: Color32,
    pub success_soft: Color32,
    pub info_soft: Color32,
    /// Confidence ("how sure are we"): seen it, worked it out, best guess, unknown.
    pub seen_it: Color32,
    pub worked_out: Color32,
    pub best_guess: Color32,
    pub unknown: Color32,
    pub code_bg: Color32,
    pub radius_sm: f32,
    pub radius: f32,
    pub radius_lg: f32,
}

/// The app colour: getartcraft.com's deep accent (#1659c4). White on it passes WCAG AA; on its
/// bright accent (#2d81ff, used for hover) it doesn't.
pub const BRAND: Color32 = Color32::from_rgb(0x16, 0x59, 0xc4);

pub fn confidence_label(c: Option<Confidence>) -> &'static str {
    c.map(Confidence::plain_label).unwrap_or("Unknown")
}

/// A soft wash of `c` at `alpha`: the background a status label in `c` sits on.
fn soft(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha)
}

/// How strong a status colour's soft wash is: dark surfaces take a stronger one before it shows.
const SOFT_DARK: f32 = 0.16;
const SOFT_LIGHT: f32 = 0.10;

/// The three shadows, by elevation, in a theme's shadow colour.
fn shadows(color: Color32) -> [egui::Shadow; 3] {
    [
        egui::Shadow { offset: [0, 2], blur: 12, spread: 0, color },
        egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color },
        egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color },
    ]
}

/// The colours a theme chooses; [`Tokens::from_palette`] derives the rest (shadows, soft washes)
/// and adds what every theme shares (the brand accent, the corner radii).
struct Palette {
    chrome: Color32,
    canvas: Color32,
    card: Color32,
    card_border: Color32,
    raised: Color32,
    field: Color32,
    field_border: Color32,
    hover: Color32,
    pressed: Color32,
    text: Color32,
    text_dim: Color32,
    text_faint: Color32,
    icon: Color32,
    accent_ink: Color32,
    accent_soft: Color32,
    located: Color32,
    located_soft: Color32,
    separator: Color32,
    divider: Color32,
    shadow: Color32,
    /// Danger, warning, success, info.
    status: [Color32; 4],
    /// How strong the status colours' soft washes are.
    soft: f32,
    /// Seen it, worked it out, best guess, unknown.
    confidence: [Color32; 4],
    code_bg: Color32,
}

impl Tokens {
    pub fn for_kind(kind: ThemeKind) -> Self {
        let palette = match kind {
            // getartcraft.com's dark: warm near-black, a darker one for the sidebar, cards and
            // controls its warm ink (#f2f1ee) laid over the background.
            ThemeKind::Studio => Palette {
                chrome: Color32::from_rgb(0x02, 0x02, 0x06),
                canvas: Color32::from_rgb(0x16, 0x17, 0x1a),
                card: Color32::from_rgb(0x23, 0x24, 0x27),
                card_border: Color32::from_rgb(0x34, 0x34, 0x36),
                raised: Color32::from_rgb(0x2e, 0x2f, 0x31),
                field: Color32::from_rgb(0x2a, 0x2b, 0x2e),
                field_border: Color32::from_rgb(0x78, 0x78, 0x78),
                hover: Color32::from_rgb(0x36, 0x37, 0x3a),
                pressed: Color32::from_rgb(0x3f, 0x40, 0x43),
                text: Color32::from_rgb(0xf2, 0xf1, 0xee),
                text_dim: Color32::from_rgb(0xb3, 0xb3, 0xb2),
                text_faint: Color32::from_rgb(0x96, 0x96, 0x96),
                icon: Color32::from_rgb(0xa8, 0xa8, 0xa6),
                accent_ink: Color32::from_rgb(0x74, 0xaa, 0xff),
                accent_soft: Color32::from_rgba_unmultiplied(0x2d, 0x81, 0xff, 44),
                located: Color32::from_rgb(0xf2, 0xcc, 0x4d),
                located_soft: Color32::from_rgba_unmultiplied(0xff, 0xd2, 0x3c, 32),
                separator: Color32::from_rgb(0x2c, 0x2d, 0x2f),
                divider: Color32::from_rgb(0x7a, 0x7a, 0x7a),
                shadow: Color32::from_black_alpha(120),
                status: [
                    Color32::from_rgb(0xff, 0x71, 0x69),
                    Color32::from_rgb(0xe0, 0xa2, 0x3a),
                    Color32::from_rgb(0x5b, 0xbf, 0x8f),
                    Color32::from_rgb(0x74, 0xaa, 0xff),
                ],
                soft: SOFT_DARK,
                confidence: [
                    Color32::from_rgb(0x3f, 0xb2, 0x7f),
                    Color32::from_rgb(0x6d, 0x9a, 0xf1),
                    Color32::from_rgb(0xe0, 0xa2, 0x3a),
                    Color32::from_rgb(0x9b, 0x9b, 0xa3),
                ],
                code_bg: Color32::from_rgb(0x06, 0x06, 0x07),
            },
            // getartcraft.com's light: warm paper, a sunken shade of it for the sidebar, a lighter
            // one for cards, ink #101014.
            ThemeKind::StudioLight => Palette {
                chrome: Color32::from_rgb(0xdd, 0xdc, 0xd8),
                canvas: Color32::from_rgb(0xed, 0xec, 0xe9),
                card: Color32::from_rgb(0xfd, 0xfc, 0xfa),
                card_border: Color32::from_rgb(0xce, 0xcd, 0xcb),
                raised: Color32::from_rgb(0xe9, 0xe8, 0xe4),
                field: Color32::WHITE,
                field_border: Color32::from_rgb(0x7b, 0x7a, 0x7a),
                hover: Color32::from_rgb(0xe4, 0xe4, 0xe1),
                pressed: Color32::from_rgb(0xdb, 0xda, 0xd8),
                text: Color32::from_rgb(0x10, 0x10, 0x14),
                text_dim: Color32::from_rgb(0x3d, 0x3d, 0x40),
                text_faint: Color32::from_rgb(0x5d, 0x5c, 0x5e),
                icon: Color32::from_rgb(0x4f, 0x4f, 0x52),
                accent_ink: BRAND,
                accent_soft: Color32::from_rgba_unmultiplied(0x2d, 0x81, 0xff, 28),
                located: Color32::from_rgb(0x94, 0x6e, 0x00),
                located_soft: Color32::from_rgba_unmultiplied(0xff, 0xc8, 0x00, 80),
                separator: Color32::from_rgb(0xdb, 0xda, 0xd8),
                divider: Color32::from_rgb(0x80, 0x7f, 0x7f),
                shadow: Color32::from_black_alpha(20),
                status: [
                    Color32::from_rgb(0xa7, 0x24, 0x1c),
                    Color32::from_rgb(0x78, 0x50, 0x00),
                    Color32::from_rgb(0x10, 0x65, 0x2f),
                    Color32::from_rgb(0x14, 0x52, 0xb5),
                ],
                soft: SOFT_LIGHT,
                confidence: [
                    Color32::from_rgb(0x22, 0x60, 0x45),
                    Color32::from_rgb(0x36, 0x54, 0x8e),
                    Color32::from_rgb(0x6f, 0x50, 0x1d),
                    Color32::from_rgb(0x55, 0x55, 0x5a),
                ],
                code_bg: Color32::from_rgb(0xe9, 0xe8, 0xe4),
            },
        };
        Self::from_palette(kind, palette)
    }

    fn from_palette(kind: ThemeKind, p: Palette) -> Self {
        let [shadow_sm, shadow_md, shadow_lg] = shadows(p.shadow);
        let [danger, warning, success, info] = p.status;
        let [seen_it, worked_out, best_guess, unknown] = p.confidence;
        Tokens {
            kind,
            chrome: p.chrome,
            canvas: p.canvas,
            card: p.card,
            card_border: p.card_border,
            raised: p.raised,
            field: p.field,
            field_border: p.field_border,
            hover: p.hover,
            pressed: p.pressed,
            text: p.text,
            text_dim: p.text_dim,
            text_faint: p.text_faint,
            icon: p.icon,
            accent: BRAND,
            accent_hover: Color32::from_rgb(0x2d, 0x81, 0xff),
            accent_ink: p.accent_ink,
            accent_soft: p.accent_soft,
            located: p.located,
            located_soft: p.located_soft,
            on_accent: Color32::WHITE,
            separator: p.separator,
            divider: p.divider,
            scroll_rail: p.text.gamma_multiply(SCROLL_RAIL),
            shadow: p.shadow,
            shadow_sm,
            shadow_md,
            shadow_lg,
            danger,
            warning,
            success,
            info,
            danger_soft: soft(danger, p.soft),
            warning_soft: soft(warning, p.soft),
            success_soft: soft(success, p.soft),
            info_soft: soft(info, p.soft),
            seen_it,
            worked_out,
            best_guess,
            unknown,
            code_bg: p.code_bg,
            radius_sm: RADIUS_SM,
            radius: RADIUS,
            radius_lg: RADIUS_LG,
        }
    }

    /// The colour of a surface level.
    pub fn surface(&self, s: Surface) -> Color32 {
        match s {
            Surface::Pane => self.chrome,
            Surface::Page => self.canvas,
            Surface::Card => self.card,
            Surface::Raised => self.raised,
        }
    }

    /// The colour for a confidence level (`None` = unknown).
    pub fn confidence(&self, c: Option<Confidence>) -> Color32 {
        match c {
            Some(Confidence::Observed) => self.seen_it,
            Some(Confidence::Derived) => self.worked_out,
            Some(Confidence::Inferred) => self.best_guess,
            None => self.unknown,
        }
    }

    /// The tokens of the active theme.
    pub fn get(ctx: &egui::Context) -> Tokens {
        ctx.data(|d| d.get_temp::<Tokens>(tokens_id())).unwrap_or_else(|| Tokens::for_kind(ThemeKind::Studio))
    }

    pub fn dark(&self) -> bool {
        self.kind == ThemeKind::Studio
    }

    pub fn r_sm(&self) -> CornerRadius {
        CornerRadius::same(self.radius_sm as u8)
    }
    pub fn r(&self) -> CornerRadius {
        CornerRadius::same(self.radius as u8)
    }
    pub fn r_lg(&self) -> CornerRadius {
        CornerRadius::same(self.radius_lg as u8)
    }
}

/// Corners: tags and segments, controls and fields, cards and dialogs. Rounded, but only just.
const RADIUS_SM: f32 = 4.0;
const RADIUS: f32 = 6.0;
const RADIUS_LG: f32 = 8.0;

fn tokens_id() -> egui::Id {
    egui::Id::unique("craft-anything-theme")
}

// ---- craft-ui's components in the app's look -----------------------------------------------------

/// Runs `body` with this theme's look and the app's motion for the craft-ui components in it. A
/// window opened inside (`egui::Window`, a popup) needs its own.
pub fn craft_look<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mode = if Tokens::get(ui.ctx()).dark() { Mode::Dark } else { Mode::Light };
    let still = crate::motion::reduced(ui.ctx());
    let set = |env: &mut craft_ui::runtime::env::Overrides| {
        env.theme = Some(ThemeScope::new().mode(mode).adjust(&APP_LOOK));
        env.motion = still.then_some(MotionMode::Reduced);
    };
    with_env(ui, set, body)
}

/// The app's look, over whatever theme craft-ui resolved.
static APP_LOOK: TokenAdjust = TokenAdjust::new("craft-anything.look", app_look);

fn app_look(to: &mut craft_theme::Tokens, cx: &TokenCx) {
    let app = Tokens::for_kind(if cx.mode() == Mode::Dark { ThemeKind::Studio } else { ThemeKind::StudioLight });
    let rgba = |c: Color32| Rgba(c.to_srgba_unmultiplied());

    let surface = &mut to.color.surface;
    (surface.background, surface.canvas, surface.panel) = (rgba(app.canvas), rgba(app.canvas), rgba(app.canvas));
    (surface.raised, surface.sunken, surface.control) = (rgba(app.card), rgba(app.code_bg), rgba(app.field));
    let text = &mut to.color.text;
    (text.normal, text.muted, text.faint) = (rgba(app.text), rgba(app.text_dim), rgba(app.text_faint));
    text.on_selected = rgba(app.text);
    let line = &mut to.color.line;
    (line.divider, line.border, line.mark, line.focus) = (rgba(app.separator), rgba(app.card_border), rgba(app.divider), rgba(app.accent_hover));
    let accent = &mut to.color.accent;
    (accent.text, accent.on_soft, accent.soft) = (rgba(app.accent_ink), rgba(app.accent_ink), rgba(app.accent_soft));
    accent.border = rgba(app.accent);
    let status = &mut to.color.status;
    for (of, ink, soft) in [
        (&mut status.good, app.success, app.success_soft),
        (&mut status.warn, app.warning, app.warning_soft),
        (&mut status.bad, app.danger, app.danger_soft),
        (&mut status.info, app.info, app.info_soft),
    ] {
        (of.text, of.on_neutral, of.border, of.soft) = (rgba(ink), rgba(ink), rgba(ink), rgba(soft));
    }
    // Nothing in this look says "information": its ink is for marks that are no words, such as a
    // list's bullets, in the accent itself.
    status.info.text = rgba(app.accent);
    let state = &mut to.color.state;
    (state.hover, state.pressed, state.selected) = (rgba(app.hover), rgba(app.pressed), rgba(app.accent_soft));

    (to.shape.radius.sm, to.shape.radius.control, to.shape.radius.surface) = (app.radius_sm, app.radius, app.radius_lg);
    let sized = |style: TypeStyle, size: f32| TypeStyle { line_height: style.line_height * size / style.size, size, ..style };
    to.typography.body = sized(to.typography.body, BODY);
    to.typography.body_strong = sized(to.typography.body_strong, BODY);
    to.typography.mono = sized(to.typography.mono, LABEL);
}

// ---- fonts -------------------------------------------------------------------------------------

/// Figtree, a variable font: one file set to each weight used here.
pub static FIGTREE: &[u8] = include_bytes!("../../../assets/fonts/Figtree-Variable.ttf");
pub static JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");

/// A font from the optional craft-fonts build input (empty unless built with `CRAFT_FONTS_DIR`).
pub struct CraftFont {
    pub family: &'static str,
    pub style: &'static str,
    /// ISO 15924 scripts the font is for, e.g. `"Jpan"`.
    pub scripts: &'static [&'static str],
    pub bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/craft_fonts.rs"));

/// The `CRAFT_FONTS` this build embedded, as craft-ui faces.
fn craft_faces() -> Vec<EmbeddedFace> {
    CRAFT_FONTS.iter().map(|f| EmbeddedFace::new(f.family, f.style, f.scripts, f.bytes)).collect()
}

/// Build the UI font configuration: Figtree (three weights: text, labels, and semibold for
/// headings), JetBrains Mono (code), any embedded `CRAFT_FONTS`, and OS system font fallback on
/// native targets.
fn ui_fonts_for(ui_language: &str, craft_faces: &[EmbeddedFace]) -> UiFonts<'static> {
    let tweak = |weight: f32| FontTweak { coords: VariationCoords::new([(*b"wght", weight)]), ..Default::default() };
    UiFonts::new(&I18nScripts)
        .app_face("Figtree", FontData::from_static(FIGTREE).tweak(tweak(400.0)), &[FontRef::proportional()])
        .app_face("Figtree-Medium", FontData::from_static(FIGTREE).tweak(tweak(500.0)), &[FontRef::named(MEDIUM)])
        .app_face("Figtree-SemiBold", FontData::from_static(FIGTREE).tweak(tweak(600.0)), &[FontRef::named(SEMIBOLD)])
        .app_face("JetBrainsMono", FontData::from_static(JETBRAINS_MONO), &[FontRef::monospace()])
        // Keep egui's Latin/Cyrillic/Greek and symbol faces ahead of CJK craft-fonts (see #1808).
        .egui_face("Ubuntu-Light", &[FontRef::proportional(), FontRef::monospace(), FontRef::named(MEDIUM), FontRef::named(SEMIBOLD)])
        .egui_face("Hack", &[FontRef::monospace()])
        .family(Family::proportional())
        .family(Family::monospace())
        .family(Family::named(MEDIUM).weight(500))
        .family(Family::named(SEMIBOLD).weight(600))
        .craft_faces(craft_faces)
        .ui_language(ui_language)
}

/// Install Figtree (three weights: text, labels, and semibold for headings), JetBrains Mono
/// (code), any craft-fonts, and OS system font fallback.
pub fn install_fonts(ctx: &egui::Context) {
    font_stack_for(&crate::i18n::language(), &craft_faces()).install(ctx);
}

/// Whether the stack's face `name` is the craft face `base`. craft-ui names a variable face that it
/// sets to a weight other than 400 `"<base> @<weight>"`, e.g. `"BIZ UDPGothic Bold @600"`.
fn is_face(name: &str, base: &str) -> bool {
    name.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with(" @"))
}

/// Build the font stack, then move faces within each family's chain, right after its app face:
/// `Ubuntu-Light` (and `Hack` in Monospace) ahead of the craft-fonts faces, so Cyrillic, Greek and
/// symbols draw in Latin-proportioned faces rather than full-width CJK ones (#1808); and in
/// `medium`, the bold craft faces of `semibold` ahead of the regular ones, so medium CJK labels
/// keep their weight (#1808). A language-lead craft face (Thai, Georgian, Arabic) stays first.
fn font_stack_for(ui_language: &str, craft_faces: &[EmbeddedFace]) -> Stack {
    let mut stack = ui_fonts_for(ui_language, craft_faces).stack();
    let data = stack.flat_definitions().font_data;
    let bold_craft: Vec<String> = stack
        .chain(&FontRef::named(SEMIBOLD))
        .iter()
        .filter(|name| craft_faces.iter().any(|f| f.style.eq_ignore_ascii_case("bold") && is_face(name, &f.name())))
        .cloned()
        .collect();
    let egui_faces = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<String>>();

    for (family, primary, moved) in [
        (FontRef::proportional(), "Figtree", egui_faces(&["Ubuntu-Light"])),
        (FontRef::named(MEDIUM), "Figtree-Medium", [egui_faces(&["Ubuntu-Light"]), bold_craft.clone()].concat()),
        (FontRef::named(SEMIBOLD), "Figtree-SemiBold", egui_faces(&["Ubuntu-Light"])),
        (FontRef::monospace(), "JetBrainsMono", egui_faces(&["Hack", "Ubuntu-Light"])),
    ] {
        let mut inserted = 0;
        for name in &moved {
            let Some(face) = data.get(name) else { continue };
            // `Stack::insert` takes `name` out of the chain before inserting it at the index.
            let Some(primary_pos) = stack.chain(&family).iter().filter(|n| *n != name).position(|n| n == primary) else { break };
            stack.insert(&family, primary_pos + 1 + inserted, name, (**face).clone());
            inserted += 1;
        }
    }
    stack
}

const MEDIUM: &str = "medium";

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
/// The type scale: every text size in the interface is one of these.
/// Headings (`heading`, Figtree semibold), largest first: a screen's title, a step or a dialog's
/// title, a card's or a list item's title.
pub const TITLE: f32 = 26.0;
pub const SECTION: f32 = 18.0;
pub const CARD: f32 = 16.0;
/// Text: the line under a title (and Simple mode's main field), reading text, secondary text
/// and list rows, the labels of small controls and section captions, fine print (paths, counts,
/// notes), and tags painted in tight spots.
pub const LEAD: f32 = 17.0;
pub const BODY: f32 = 15.0;
pub const SMALL: f32 = 14.0;
pub const LABEL: f32 = 13.0;
pub const CAPTION: f32 = 12.0;
pub const TINY: f32 = 11.0;
/// Code, paths and numbers in JetBrains Mono (the workbench's dense lists may use `TINY`).
pub const CODE: f32 = 12.5;

/// The spacing steps: every gap between things is one of these.
pub mod space {
    /// A nudge between two lines that belong together.
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// Logical widths at which Settings can keep its rail, control rows and label columns.
pub mod breakpoint {
    pub const SETTINGS_RAIL: f32 = 720.0;
    pub const SETTINGS_CONTROLS: f32 = 400.0;
    pub const SETTINGS_LABELS: f32 = 560.0;
}

/// Extra horizontal room reserved beside the scrolling Settings content.
pub const SETTINGS_CONTENT_INSET: f32 = 14.0;

/// Width of Settings' tab rail, whatever the language.
pub const SETTINGS_RAIL_W: f32 = 150.0;

/// Width of a Settings row's title and explanation when they sit beside the control. A longer
/// translated title wraps inside it, so the controls start at the same place in every language.
pub const SETTINGS_LABEL_W: f32 = 280.0;

/// Icon sizes.
pub mod icon {
    pub const XS: f32 = 12.0;
    pub const SM: f32 = 14.0;
    pub const MD: f32 = 16.0;
    pub const LG: f32 = 20.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// The padding inside frames, built from the spacing steps.
pub mod pad {
    use egui::Margin;
    /// Around the rows of a menu or a dropdown's list.
    pub const MENU: Margin = Margin::same(4);
    /// Code blocks and dense workbench boxes.
    pub const TIGHT: Margin = Margin::same(8);
    pub const PANEL: Margin = Margin::same(12);
    pub const CARD: Margin = Margin::same(16);
    /// Dialogs, side panes and a screen's main card.
    pub const ROOMY: Margin = Margin::same(24);
    /// [`ROOMY`] around a region that scrolls, open on the right: the scroll area reaches the
    /// pane's edge, so its bar sits [`super::SCROLL_EDGE`] from it, and the content inside keeps
    /// [`ROOMY`]'s right inset itself (see `panes::scrolling`), so the room left over goes between
    /// the bar and the content.
    pub const ROOMY_SCROLLING: Margin = Margin { right: 0, ..ROOMY };
    /// A card that holds one row.
    pub const ROW: Margin = Margin::symmetric(16, 12);
    /// A banner across the window.
    pub const BAR: Margin = Margin::symmetric(16, 8);
    /// A tag around a word or two.
    pub const CHIP: Margin = Margin::symmetric(8, 4);
    /// A strip that only keeps its content off the edges.
    pub const GUTTER: Margin = Margin::symmetric(8, 0);
    /// A text field as tall as a large control, and one as tall as a medium control.
    pub const FIELD: Margin = Margin::symmetric(12, 10);
    pub const FIELD_COMPACT: Margin = Margin::symmetric(8, 6);
}

/// The sizes a control (button, icon button, switch, field) comes in. Height, label size, side
/// padding and icon size go together, so two controls of one size always line up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    /// Inline and dense: toolbars, rows of a list, the workbench.
    Small,
    /// The default.
    #[default]
    Medium,
    /// A screen's main switch or field.
    Large,
    /// The one action a screen is for (Simple mode's Start).
    Hero,
}

impl ControlSize {
    pub const ALL: [ControlSize; 4] = [ControlSize::Small, ControlSize::Medium, ControlSize::Large, ControlSize::Hero];

    pub const fn height(self) -> f32 {
        match self {
            ControlSize::Small => 24.0,
            ControlSize::Medium => 32.0,
            ControlSize::Large => 40.0,
            ControlSize::Hero => 48.0,
        }
    }

    /// The label's size (set in the medium weight).
    pub const fn text(self) -> f32 {
        match self {
            ControlSize::Small => LABEL,
            // The size of the text around it, and of what is typed into a field beside it.
            ControlSize::Medium | ControlSize::Large => BODY,
            ControlSize::Hero => CARD,
        }
    }

    /// The room left and right of the label.
    pub const fn pad_x(self) -> f32 {
        match self {
            ControlSize::Small => space::MD,
            ControlSize::Medium => space::LG,
            ControlSize::Large | ControlSize::Hero => space::XL,
        }
    }

    pub const fn icon(self) -> f32 {
        match self {
            ControlSize::Small => icon::SM,
            ControlSize::Medium | ControlSize::Large => icon::MD,
            ControlSize::Hero => icon::LG,
        }
    }
}

/// The line height for a paragraph set at `size`: a little more air than the font's own, which
/// packs wrapped lines tightly.
pub fn leading(size: f32) -> f32 {
    (size * 1.45).round()
}

/// A heading: Figtree semibold, at one of the heading sizes above.
pub fn heading(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text).font(semibold(size))
}

/// `heading` laid out for painting, wrapped at `wrap`.
pub fn heading_galley(painter: &egui::Painter, text: impl Into<String>, size: f32, color: Color32, wrap: f32) -> Arc<egui::Galley> {
    painter.layout(text.into(), semibold(size), color, wrap)
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// `a` blended toward `b` by `t` (0..=1), channel by channel (alpha included).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// A short label (captions, buttons, the title bar): Figtree medium at one of the text sizes.
pub fn label_text(text: &str, size: f32) -> egui::RichText {
    egui::RichText::new(text).font(medium(size))
}

/// Scroll bars that can always be seen and grabbed: a pill-shaped thumb, 6 pt wide at rest, that
/// widens to 8 pt on a rail the length of the scrolling region when the pointer is on the bar or
/// the thumb is dragged. Content leaves [`SCROLL_ROOM`] for it: [`SCROLL_EDGE`] from the region's
/// edge, the widest bar, and [`SCROLL_GAP`] beside the content (2 pt more at rest), so the bar
/// never touches what scrolls and nothing moves when it widens.
///
/// Both are the text colour, see-through: the thumb at rest is 3:1 against every surface it sits
/// on (WCAG 1.4.11), and stronger with the pointer over the scrolling region. The rail,
/// [`Tokens::scroll_rail`] (egui draws it in `extreme_bg_color`), shows only with the pointer on
/// the bar, together with the wider, stronger thumb, which stays 3:1 against it: one hover signal
/// that is told by width as well as colour. egui gives the thumb under the pointer no colour of its
/// own here (its widget states all share the text colour), so it looks the same anywhere on the
/// bar. The width follows egui's animation time, which Reduce motion sets to zero, so then it
/// changes at once.
pub fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        bar_width: SCROLL_BAR_WIDE,
        floating_width: 6.0,
        // egui keeps a floating bar `bar_outer_margin` in from the region's edge, and leaves the
        // content all but `floating_allocated_width` of the region.
        bar_outer_margin: SCROLL_EDGE,
        floating_allocated_width: SCROLL_ROOM,
        handle_min_length: space::XXL,
        foreground_color: true,
        // Fractions of `Tokens::scroll_rail`: none until the pointer is on the bar.
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 1.0,
        // Fractions of the text colour.
        dormant_handle_opacity: 0.5,
        active_handle_opacity: 0.6,
        interact_handle_opacity: 0.8,
        ..egui::style::ScrollStyle::solid()
    }
}

/// [`scroll_style`] for a region whose content keeps an inset of its own beside the bar, at least
/// [`SCROLL_GAP`] (the Settings page): it leaves room for the bar only, not the gap again.
pub fn scroll_style_beside_inset() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle { floating_allocated_width: SCROLL_BAR_WIDE, ..scroll_style() }
}

/// How strong a scroll bar's rail is, over the text colour.
const SCROLL_RAIL: f32 = 0.14;

/// A scroll bar's width with the pointer on it.
const SCROLL_BAR_WIDE: f32 = 8.0;
/// The least room between a scroll bar, at its widest, and the content beside it.
pub const SCROLL_GAP: f32 = space::XS + space::XXS;
/// How far a scroll bar sits in from the edge of the region that scrolls, so it isn't flush
/// against a pane's or a dialog's edge.
pub const SCROLL_EDGE: f32 = space::XXS;
/// The room a scrolling region's content leaves beside it for the scroll bar.
pub const SCROLL_ROOM: f32 = SCROLL_EDGE + SCROLL_BAR_WIDE + SCROLL_GAP;

/// How far one notch of the mouse wheel scrolls, in points. egui's own step is 40, which takes
/// two or three turns for what a browser scrolls in one; it still eases to the new place.
pub const WHEEL_STEP: f32 = 100.0;

/// The default Project prompt viewport cap in a short pane, in points.
pub const PROMPT_VIEWPORT_FLOOR: f32 = 208.0;

/// Apply a theme: its colours, and the one set of text sizes and spacing both modes use.
pub fn apply(ctx: &egui::Context, kind: ThemeKind) {
    let t = Tokens::for_kind(kind);
    ctx.data_mut(|d| d.insert_temp(tokens_id(), t));
    ctx.set_theme(if t.dark() { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if t.dark() { Visuals::dark() } else { Visuals::light() };
    // Each glyph on a whole pixel. egui's default draws a glyph at one of four offsets inside a
    // pixel for more even spacing, which softens small text on a display at 100 %.
    v.text_options.subpixel_binning = false;
    v.panel_fill = t.chrome;
    v.window_fill = t.card;
    v.window_stroke = Stroke::new(1.0, t.card_border);
    // egui draws a scroll bar's rail in this; it also fills egui's own progress bar and canvas
    // frame, which the app doesn't use (`widgets::ProgressBar` takes `field` itself), and text
    // fields, which `text_edit_bg_color` below covers.
    v.extreme_bg_color = t.scroll_rail;
    v.faint_bg_color = t.raised;
    v.code_bg_color = t.code_bg;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent_ink;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.danger;
    v.window_corner_radius = t.r_lg();
    v.menu_corner_radius = t.r();
    v.window_shadow = t.shadow_lg;
    v.popup_shadow = t.shadow_md;
    v.text_edit_bg_color = Some(t.field);
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.handle_shape = egui::style::HandleShape::Circle;
    v.striped = false;
    v.indent_has_left_vline = false;
    // egui's own buttons, combo boxes and fields share the corner of ours.
    let r = t.r();
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.card;
    w.noninteractive.weak_bg_fill = t.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_dim);
    w.noninteractive.corner_radius = t.r_sm();
    // egui's own controls here are fields, number boxes, dropdowns and checkboxes (and the selected
    // one of a row of `Button::selectable`; the others have no edge at rest): field-coloured boxes whose
    // edge is what shows where they are, so it keeps 3:1 in every state (WCAG 1.4.11). The fill
    // changes under the pointer, and the edge takes the app colour, in the shade that is read on
    // a surface, while it's pressed, open or has the keyboard focus.
    for (wv, bg, weak, stroke) in [
        (&mut w.inactive, t.field, t.field, t.field_border),
        (&mut w.hovered, t.hover, t.hover, t.field_border),
        (&mut w.active, t.pressed, t.pressed, t.accent_ink),
        // An open dropdown is edged in the app colour, like a field being typed in.
        (&mut w.open, t.hover, t.hover, t.accent_ink),
    ] {
        wv.bg_fill = bg;
        wv.weak_bg_fill = weak;
        wv.bg_stroke = Stroke::new(1.0, stroke);
        wv.fg_stroke = Stroke::new(1.0, t.text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    // craft-ui's runtime gives egui the text curve of the mode it was last told, a frame behind a
    // change of theme (`crate::runtime`): both of egui's styles hold this theme's.
    let curve = v.text_options.color_transfer_function;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| s.visuals.text_options.color_transfer_function = curve);
    // One set of sizes for both modes, Simple's, so switching modes changes what is shown, not
    // how big it is: zoom (Cmd/Ctrl + / −) makes everything bigger. Simple is for anyone,
    // including people who find small text hard to read. egui's own controls (combo boxes,
    // menu rows) are as tall as a medium control, with its label.
    let control = ControlSize::Medium;
    ctx.global_style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(LABEL)),
            (TextStyle::Body, FontId::proportional(BODY)),
            (TextStyle::Button, FontId::proportional(control.text())),
            (TextStyle::Heading, semibold(SECTION)),
            (TextStyle::Monospace, FontId::monospace(LABEL)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(space::SM, space::SM);
        // Padding that brings a line of the label up to the control's height; a row of plain text
        // stays as tall as a small control.
        let pad_y = ((control.height() - control.text() * 1.2) / 2.0).round();
        s.spacing.button_padding = egui::vec2(space::MD, pad_y);
        s.spacing.interact_size = egui::Vec2::splat(ControlSize::Small.height());
        s.spacing.menu_margin = pad::MENU;
        // A dropdown's list shows nine rows and a half before it scrolls: the half row says there's more.
        s.spacing.combo_height = 9.5 * (ControlSize::Medium.height() + space::XXS);
        s.spacing.window_margin = pad::ROOMY;
        s.spacing.icon_width = icon::SM;
        s.spacing.scroll = scroll_style();
        s.spacing.tooltip_width = 320.0;
        s.interaction.tooltip_delay = 0.3;
    });
}

/// WCAG 2.x contrast ratio between two opaque colours.
#[cfg(test)]
pub(crate) fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let ch = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type scale is the only place a size is written down. Screens outside the workbench
    /// use its names (`CAPTION`, `BODY`, …) or a literal of 12 pt or more; the workbench's dense
    /// lists may use `TINY`. This walks the source so a new screen can't quietly go smaller.
    #[test]
    fn no_literal_text_size_under_12_outside_the_workbench() {
        fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    out.push(path);
                }
            }
        }

        // Markers whose next argument is a text size. `.size` on a `RichText` counts; the
        // `.size` of a spinner or a galley does not.
        let texts = ["label_text(", "heading(", "medium(", "semibold(", "mono(", "FontId::proportional(", "FontId::monospace("];

        let mut files = Vec::new();
        rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() > 10, "the source scan found only {} files", files.len());

        let mut checked = 0;
        for path in files {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            // `theme.rs` is the scale itself, and `workbench.rs` is the dense workbench.
            if name == "theme.rs" || name == "workbench.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                let mut markers: Vec<&str> = texts.iter().copied().filter(|m| code.contains(m)).collect();
                if code.contains("RichText") && code.contains(".size(") && !code.contains("Spinner") {
                    markers.push(".size(");
                }
                for marker in markers {
                    let mut from = 0;
                    while let Some(rel) = code[from..].find(marker) {
                        let at = from + rel;
                        let open = at + marker.len() - 1;
                        if let Some(call) = call_text(code, open) {
                            let arg = if marker == "label_text(" || marker == "heading(" { top_level_parts(call).last().copied().unwrap_or("") } else { call };
                            for size in size_literals(arg) {
                                assert!(
                                    size >= 12.0,
                                    "{}:{}: a literal text size of {size} pt is below 12; use the theme scale: {}",
                                    path.display(),
                                    n + 1,
                                    code
                                );
                            }
                            checked += 1;
                        }
                        from = at + marker.len();
                    }
                }
            }
        }
        assert!(checked > 40, "the source scan checked only {checked} text sizes");
    }

    /// Outside this file nothing writes a gap, a frame's padding, a colour or a font size as a
    /// number: screens take them from the scale, so they can't drift apart again. (A size worked
    /// out from another, such as `body.size + 2.0`, is left to the reviewer.)
    #[test]
    fn screens_take_sizes_and_colours_from_the_scale() {
        let followed_by_digit =
            |line: &str, marker: &str| line.match_indices(marker).any(|(at, m)| line[at + m.len()..].starts_with(|c: char| c.is_ascii_digit()));
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        let mut files = 0;
        for entry in std::fs::read_dir(&src).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") || path.file_name().is_some_and(|n| n == "theme.rs") {
                continue;
            }
            files += 1;
            for (n, line) in std::fs::read_to_string(&path).unwrap().lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                let numbered =
                    ["add_space(", "Margin::same(", "Margin::symmetric(", "medium(", "semibold(", "mono(", "FontId::proportional(", "FontId::monospace("];
                let named = ["Color32::from_rgb", "Color32::from_gray", "Color32::WHITE", "Color32::BLACK"];
                if numbered.iter().any(|m| followed_by_digit(line, m)) || named.iter().any(|m| line.contains(m)) {
                    found.push(format!("{}:{}: {}", path.file_name().unwrap().to_string_lossy(), n + 1, line.trim()));
                }
            }
        }
        assert!(files > 10, "the source scan found only {files} files");
        assert!(
            found.is_empty(),
            "use the theme's scale (`space`, `pad`, the text sizes, `Tokens`):
{}",
            found.join(
                "
"
            )
        );
    }

    /// Controls step up evenly, and each size's label and icon come from the scale.
    #[test]
    fn control_sizes_step_up_on_the_grid() {
        let texts = [TINY, CAPTION, LABEL, SMALL, BODY, CARD, LEAD, SECTION, TITLE];
        let icons = [icon::XS, icon::SM, icon::MD, icon::LG, icon::XL, icon::XXL];
        for pair in ControlSize::ALL.windows(2) {
            assert_eq!(pair[1].height() - pair[0].height(), space::SM, "{pair:?}");
            assert!(pair[1].text() >= pair[0].text() && pair[1].pad_x() >= pair[0].pad_x() && pair[1].icon() >= pair[0].icon(), "{pair:?}");
        }
        for size in ControlSize::ALL {
            assert!(texts.contains(&size.text()) && icons.contains(&size.icon()), "{size:?}");
            // The label and the padding around it fit the height.
            assert!(size.text() * 1.3 + space::XS <= size.height(), "{size:?}");
        }
        assert_eq!(ControlSize::default(), ControlSize::Medium);
    }

    /// The text between `open`'s parenthesis and its match, or `None` when it isn't closed on
    /// this line.
    fn call_text(line: &str, open: usize) -> Option<&str> {
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        for (i, c) in line.get(open..)?.char_indices() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            match c {
                '"' => in_string = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return line.get(open + 1..open + i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Split at commas that aren't inside brackets, braces or a string.
    fn top_level_parts(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        for (i, c) in s.char_indices() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            match c {
                '"' => in_string = true,
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        out.push(&s[start..]);
        out
    }

    /// The literals a size argument is written as: one bare number, or every number in an
    /// `if`/`else`. An expression such as `body.size + 2.0` isn't a size of its own and is left
    /// to the reviewer.
    fn size_literals(arg: &str) -> Vec<f64> {
        let arg = arg.trim();
        if arg.starts_with("if ") {
            return floats_outside_strings(arg);
        }
        let bare = arg.strip_suffix("f32").unwrap_or(arg).trim();
        bare.parse::<f64>().ok().into_iter().collect()
    }

    /// Float literals on a line, ignoring digits inside string literals (a version or a count).
    fn floats_outside_strings(line: &str) -> Vec<f64> {
        let mut out = Vec::new();
        let mut in_string = false;
        let mut escaped = false;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            if c == '"' {
                in_string = true;
                continue;
            }
            if c.is_ascii_digit() {
                let mut number = String::from(c);
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    if let Some(d) = chars.next() {
                        number.push(d);
                    }
                }
                if chars.peek() == Some(&'.') {
                    number.push('.');
                    chars.next();
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        if let Some(d) = chars.next() {
                            number.push(d);
                        }
                    }
                    if let Ok(v) = number.parse::<f64>() {
                        out.push(v);
                    }
                }
            }
        }
        out
    }

    /// A subset of Noto Sans Devanagari for `नमस्ते दुनिया कि` (see ATTRIBUTION.md), so the shaping
    /// check runs on every host, with or without craft-fonts or an installed Devanagari font.
    static DEVANAGARI_TEST: &[u8] = include_bytes!("../tests/fixtures/fonts/NotoSansDevanagari-test.ttf");

    /// HarfRust shapes Hindi through the shipped stack: the Devanagari craft face leads a Hindi UI
    /// and its short-i matra is reordered before the consonant.
    #[test]
    fn hindi_shapes_with_harfrust() {
        let faces = [EmbeddedFace::new("Noto Sans Devanagari", "Regular", &["Deva"], DEVANAGARI_TEST)];
        let ctx = egui::Context::default();
        font_stack_for("hi", &faces).install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let sample = "नमस्ते दुनिया";
        let font = FontId::proportional(BODY);
        assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, sample)), "expected Hindi ({sample}) glyphs from the Devanagari face");
        assert_hindi_shaping(&ctx, &font, sample);
    }

    /// A build without craft-fonts still draws and shapes Hindi from the OS's own fonts. Windows and
    /// macOS always ship a Devanagari font; Linux hosts may not, so `hindi_shapes_with_harfrust`
    /// covers shaping there.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn hindi_shapes_with_system_font_fallback() {
        let provider = craft_ui::fonts::system_font_provider("hi").expect("system_font_provider(\"hi\") should be available on native targets");
        let ctx = egui::Context::default();
        ui_fonts_for("hi", &[]).system_provider(provider).install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let sample = "नमस्ते दुनिया";
        let font = FontId::proportional(BODY);
        assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, sample)), "expected Hindi ({sample}) glyphs from OS system font fallback");
        assert_hindi_shaping(&ctx, &font, sample);
    }

    fn assert_hindi_shaping(ctx: &egui::Context, font: &FontId, sample: &str) {
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap(sample.to_owned(), font.clone(), Color32::WHITE));
        assert!(galley.rect.width() > 0.0, "Hindi text should have positive width");
        assert!(
            galley.rows.first().is_some_and(|r| !r.glyphs.is_empty() && r.glyphs.len() <= sample.chars().count()),
            "expected Hindi text to shape into glyphs for {sample:?}"
        );
        // HarfRust reorders the Devanagari short-i matra (`ि`, U+093F) visually before its base
        // consonant (`क`, U+0915), so the leftmost glyph of `"कि"` is not standalone `"क"`.
        let k_only = ctx.fonts_mut(|f| f.layout_no_wrap("क".to_owned(), font.clone(), Color32::WHITE));
        let ki = ctx.fonts_mut(|f| f.layout_no_wrap("कि".to_owned(), font.clone(), Color32::WHITE));
        let ki_glyphs = &ki.rows[0].glyphs;
        assert_eq!(ki_glyphs.len(), 2, "expected 2 glyphs for कि, got {}", ki_glyphs.len());
        assert_ne!(ki_glyphs[0].uv_rect, k_only.rows[0].glyphs[0].uv_rect, "expected HarfRust to place ि before क");
    }

    /// `Ubuntu-Light` stays ahead of CJK craft-fonts in Proportional, medium, and semibold (and
    /// `Hack` + `Ubuntu-Light` stay ahead of craft-fonts in Monospace) so Cyrillic, Greek, and
    /// UI symbols use Latin-proportioned faces rather than full-width CJK faces; `medium` keeps
    /// bold craft faces ahead of regular ones after `Figtree-Medium` (#1808). In Thai and Georgian
    /// the language's own face still leads every family. The fixtures use Figtree's variable bytes,
    /// so craft-ui names the faces it sets to another weight `"<face> @<weight>"`, as it does for
    /// variable craft-fonts faces.
    #[test]
    fn ubuntu_light_precedes_craft_faces_in_proportional_and_weighted_families() {
        let synthetic = [
            EmbeddedFace::new("BIZ UDPGothic", "Regular", &["Jpan"], FIGTREE),
            EmbeddedFace::new("BIZ UDPGothic", "Bold", &["Jpan"], FIGTREE),
            EmbeddedFace::new("Noto Sans Thai", "Regular", &["Thai"], FIGTREE),
            EmbeddedFace::new("Noto Sans Georgian", "Regular", &["Geor"], FIGTREE),
        ];
        let find = |chain: &[String], base: &str, what: &str| {
            chain.iter().position(|n| is_face(n, base)).unwrap_or_else(|| panic!("{base} missing in {what}: {chain:?}"))
        };
        for (lang, lead) in [("en", None), ("ja", None), ("th", Some("Noto Sans Thai Regular")), ("ka", Some("Noto Sans Georgian Regular"))] {
            let stack = font_stack_for(lang, &synthetic);
            for (family, primary) in
                [(FontRef::proportional(), "Figtree"), (FontRef::named(MEDIUM), "Figtree-Medium"), (FontRef::named(SEMIBOLD), "Figtree-SemiBold")]
            {
                let chain = stack.chain(&family);
                let what = format!("{lang} {:?}", family.family());
                let primary_pos = find(chain, primary, &what);
                let ubuntu = find(chain, "Ubuntu-Light", &what);
                let biz_reg = find(chain, "BIZ UDPGothic Regular", &what);
                if let Some(lead) = lead {
                    assert!(is_face(&chain[0], lead), "{lead} should lead {what}: {chain:?}");
                }
                assert!(primary_pos < ubuntu, "{primary} should precede Ubuntu-Light in {what}: {chain:?}");
                assert!(ubuntu < biz_reg, "Ubuntu-Light should precede BIZ UDPGothic in {what}: {chain:?}");
                if family.family() != FontFamily::Proportional {
                    let biz_bold = find(chain, "BIZ UDPGothic Bold", &what);
                    assert!(ubuntu < biz_bold && biz_bold < biz_reg, "bold should sit after Ubuntu-Light and before regular in {what}: {chain:?}");
                }
            }
            let mono = stack.chain(&FontRef::monospace());
            let what = format!("{lang} Monospace");
            let (jb, hack, ubuntu, biz) =
                (find(mono, "JetBrainsMono", &what), find(mono, "Hack", &what), find(mono, "Ubuntu-Light", &what), find(mono, "BIZ UDPGothic Regular", &what));
            assert!(jb < hack && hack < ubuntu && ubuntu < biz, "Monospace order broken in {lang}: {mono:?}");
        }
    }

    /// The same order with the craft-fonts this build embedded (releases and CI build with them):
    /// Thai and Georgian lead their UIs, then the app face, `Ubuntu-Light`, and in `medium` and
    /// `semibold` the bold BIZ UDPGothic ahead of its regular face.
    #[test]
    fn with_craft_fonts_ubuntu_light_and_bold_faces_keep_their_places() {
        let faces = craft_faces();
        if faces.is_empty() {
            return;
        }
        let find = |chain: &[String], base: &str, what: &str| {
            chain.iter().position(|n| is_face(n, base)).unwrap_or_else(|| panic!("{base} missing in {what}: {chain:?}"))
        };
        for (lang, lead) in [("en", None), ("ja", None), ("th", Some("Noto Sans Thai Regular")), ("ka", Some("Noto Sans Georgian Regular"))] {
            let stack = font_stack_for(lang, &faces);
            for (family, primary) in
                [(FontRef::proportional(), "Figtree"), (FontRef::named(MEDIUM), "Figtree-Medium"), (FontRef::named(SEMIBOLD), "Figtree-SemiBold")]
            {
                let chain = stack.chain(&family);
                let what = format!("{lang} {:?}", family.family());
                let primary_pos = find(chain, primary, &what);
                if let Some(lead) = lead {
                    assert!(is_face(&chain[0], lead), "{lead} should lead {what}: {chain:?}");
                }
                assert_eq!(chain.get(primary_pos + 1).map(String::as_str), Some("Ubuntu-Light"), "Ubuntu-Light should follow {primary} in {what}: {chain:?}");
                let biz_reg = find(chain, "BIZ UDPGothic Regular", &what);
                if family.family() != FontFamily::Proportional {
                    let biz_bold = find(chain, "BIZ UDPGothic Bold", &what);
                    assert!(primary_pos + 1 < biz_bold && biz_bold < biz_reg, "bold should sit after Ubuntu-Light and before regular in {what}: {chain:?}");
                }
            }
        }
    }

    /// Releases are built with craft-fonts (#19), and so is CI; a build without them has only
    /// Figtree, and shows other scripts as boxes.
    #[test]
    fn with_craft_fonts_every_script_people_type_shows() {
        if CRAFT_FONTS.is_empty() {
            return;
        }
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let texts = [
            ("Korean", "한국어 사용자"),
            ("Georgian", "ქართული ენა"),
            ("Chinese", "你好，世界"),
            ("Japanese", "こんにちは、カタカナ"),
            ("Thai", "ภาษาไทย"),
            ("Arabic", "مرحبا بالعالم"),
            ("Hebrew", "שלום עולם"),
            ("Hindi", "नमस्ते दुनिया"),
            // All 12 Vietnamese vowels with each of the six tones, and đ, in both cases (146 letters):
            // people type any of them, not just the ones the catalog uses.
            (
                "Vietnamese",
                "Tiếng Việt a à á ả ã ạ ă ằ ắ ẳ ẵ ặ â ầ ấ ẩ ẫ ậ e è é ẻ ẽ ẹ ê ề ế ể ễ ệ i ì í ỉ ĩ ị o ò ó ỏ õ ọ ô ồ ố ổ ỗ ộ ơ ờ ớ ở ỡ ợ u ù ú ủ ũ ụ ư ừ ứ ử ữ ự y ỳ ý ỷ ỹ ỵ đ A À Á Ả Ã Ạ Ă Ằ Ắ Ẳ Ẵ Ặ Â Ầ Ấ Ẩ Ẫ Ậ E È É Ẻ Ẽ Ẹ Ê Ề Ế Ể Ễ Ệ I Ì Í Ỉ Ĩ Ị O Ò Ó Ỏ Õ Ọ Ô Ồ Ố Ổ Ỗ Ộ Ơ Ờ Ớ Ở Ỡ Ợ U Ù Ú Ủ Ũ Ụ Ư Ừ Ứ Ử Ữ Ự Y Ỳ Ý Ỷ Ỹ Ỵ Đ",
            ),
            ("Russian", "Привет"),
            ("Greek", "Γειά σου"),
            ("arrows", "Settings → AI ← ↑ ↓"),
        ];
        for (script, text) in texts {
            for font in [FontId::proportional(14.0), FontId::monospace(14.0), medium(14.0), semibold(14.0)] {
                // egui's bundled Hack (monospace) draws Georgian itself, and it is also the face egui
                // takes as its "no glyph" marker (it has U+25FB), so `has_glyphs` reports boxes for
                // it. The craft-fonts face is checked through the other three families.
                if script == "Georgian" && font.family == FontFamily::Monospace {
                    continue;
                }
                assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, text)), "{script} ({text}) shows as boxes in {font:?}");
            }
        }
        assert_hindi_shaping(&ctx, &FontId::proportional(BODY), "नमस्ते दुनिया");
    }

    /// A scroll bar as egui paints it, in a theme with `extreme_bg_color` set by [`apply`]: the
    /// rail over the surface, then the thumb over the rail. At rest the thumb alone stands out from
    /// every surface; with the pointer on the bar a rail shows, the thumb stands out from it, and
    /// the bar widens; nothing gets weaker as the pointer comes closer.
    #[test]
    fn a_scroll_bar_stands_out_from_every_surface_in_every_theme_and_its_rail_shows_on_hover() {
        let style = scroll_style();
        assert!(style.floating_width >= 6.0 && style.foreground_color, "visible and wide enough to grab at rest");
        assert!(style.bar_width > style.floating_width, "the bar widens under the pointer, not only changes colour");
        assert!(style.bar_width <= style.floating_allocated_width, "the widened bar covers content the layout didn't leave for it");
        // (rail, thumb) opacities: at rest, pointer over the region, pointer on the bar or dragging.
        let states = [
            ("at rest", style.dormant_background_opacity, style.dormant_handle_opacity),
            ("over the region", style.active_background_opacity, style.active_handle_opacity),
            ("on the bar", style.interact_background_opacity, style.interact_handle_opacity),
        ];
        assert!(states[0].1 < states[2].1, "the rail shows on hover and not at rest");
        for pair in states.windows(2) {
            assert!(pair[1].1 >= pair[0].1 && pair[1].2 >= pair[0].2, "{} is weaker than {}", pair[1].0, pair[0].0);
        }
        for k in ThemeKind::ALL {
            let ctx = egui::Context::default();
            apply(&ctx, k);
            let rail_colour = ctx.global_style().visuals.extreme_bg_color;
            let t = Tokens::for_kind(k);
            for (name, surface) in [("chrome", t.chrome), ("canvas", t.canvas), ("card", t.card), ("raised", t.raised), ("field", t.field)] {
                for (state, rail_opacity, thumb_opacity) in states {
                    let rail = over(rail_colour.gamma_multiply(rail_opacity), surface);
                    let thumb = over(t.text.gamma_multiply(thumb_opacity), rail);
                    let c = contrast(thumb, surface);
                    assert!(c >= 3.0, "{k:?} {name} {state}: the thumb is only {c:.2}:1 against the surface");
                    if rail_opacity > 0.0 {
                        let c = contrast(thumb, rail);
                        assert!(c >= 3.0, "{k:?} {name} {state}: the thumb is only {c:.2}:1 against the rail");
                        let c = contrast(rail, surface);
                        assert!(c >= SURFACE_STEP, "{k:?} {name} {state}: the rail is only {c:.3}:1 against the surface");
                    }
                }
            }
        }
    }

    #[test]
    fn theme_ids_round_trip() {
        for k in ThemeKind::ALL {
            assert_eq!(ThemeKind::from_id(k.id()), k);
        }
        assert_eq!(ThemeKind::from_id("nonsense"), ThemeKind::Studio);
    }

    /// System follows the system's appearance (dark when it doesn't say); a chosen theme ignores it.
    #[test]
    fn system_follows_the_systems_appearance() {
        use egui::Theme::{Dark, Light};
        for choice in [SYSTEM, "System", " system ", ""] {
            assert_eq!(resolve(choice, Some(Light)), ThemeKind::StudioLight, "{choice:?}");
            assert_eq!(resolve(choice, Some(Dark)), ThemeKind::Studio, "{choice:?}");
            assert_eq!(resolve(choice, None), ThemeKind::Studio, "{choice:?}");
        }
        for system in [Some(Light), Some(Dark), None] {
            assert_eq!(resolve("studio", system), ThemeKind::Studio);
            assert_eq!(resolve("studio-light", system), ThemeKind::StudioLight);
        }
    }

    /// `c` (premultiplied, maybe see-through) drawn over the opaque `bg`, as the painter blends it.
    fn over(c: Color32, bg: Color32) -> Color32 {
        let a = f32::from(c.a()) / 255.0;
        let m = |f: u8, b: u8| (f32::from(f) + f32::from(b) * (1.0 - a)).round().min(255.0) as u8;
        Color32::from_rgb(m(c.r(), bg.r()), m(c.g(), bg.g()), m(c.b(), bg.b()))
    }

    /// Each surface level is a visible step from its neighbours, in every theme.
    #[test]
    fn neighbouring_surface_levels_differ_by_at_least_the_step_in_every_theme() {
        for k in ThemeKind::ALL {
            let t = Tokens::for_kind(k);
            for pair in Surface::ALL.windows(2) {
                let (a, b) = (t.surface(pair[0]), t.surface(pair[1]));
                assert!(contrast(a, b) >= SURFACE_STEP, "{k:?} {:?} and {:?}: {:.3}", pair[0], pair[1], contrast(a, b));
            }
        }
    }

    #[test]
    fn contrast_meets_wcag_aa_in_both_themes() {
        for k in ThemeKind::ALL {
            let t = Tokens::for_kind(k);
            // `success` is text too (the Clean room and Ready pills), and so are `danger` (warnings
            // in words), `warning` (Needs you), `info`, and the confidence colours (badges, the
            // values in evidence, code in the workbench).
            let mut inks = vec![
                ("text", t.text),
                ("text_dim", t.text_dim),
                ("text_faint", t.text_faint),
                ("accent_ink", t.accent_ink),
                ("success", t.success),
                ("danger", t.danger),
                ("warning", t.warning),
                ("info", t.info),
            ];
            for c in [Some(Confidence::Observed), Some(Confidence::Derived), Some(Confidence::Inferred), None] {
                inks.push((confidence_label(c), t.confidence(c)));
            }
            for (name, fg) in inks {
                for s in Surface::ALL {
                    let bg = t.surface(s);
                    assert!(contrast(fg, bg) >= 4.5, "{k:?} {name} on {s:?}: {:.2}", contrast(fg, bg));
                }
            }
            // A soft wash, or a confidence badge's tint, lies on a pane, the page or a card (a chip
            // on `raised` is its own fill); the colour it is made from reads as text on it.
            let washes = [
                ("success", t.success, t.success_soft),
                ("danger", t.danger, t.danger_soft),
                ("warning", t.warning, t.warning_soft),
                ("info", t.info, t.info_soft),
            ]
            .into_iter()
            .chain([Some(Confidence::Observed), Some(Confidence::Derived), Some(Confidence::Inferred), None].map(|c| {
                let fg = t.confidence(c);
                (confidence_label(c), fg, fg.gamma_multiply(CONFIDENCE_TINT))
            }));
            for (name, fg, wash) in washes {
                assert!(wash.a() < 255, "{k:?} {name}: a wash lets its surface through");
                for s in [Surface::Pane, Surface::Page, Surface::Card] {
                    let bg = over(wash, t.surface(s));
                    assert!(contrast(fg, bg) >= 4.5, "{k:?} {name} on its wash over {s:?}: {:.2}", contrast(fg, bg));
                }
            }
            assert!(contrast(t.on_accent, t.accent) >= 4.5, "{k:?} text on the app colour: {:.2}", contrast(t.on_accent, t.accent));
            // Send's icon on its hover colour (an icon, so 3:1).
            assert!(contrast(t.on_accent, t.accent_hover) >= 3.0, "{k:?} icon on the hover colour: {:.2}", contrast(t.on_accent, t.accent_hover));
            assert!(contrast(t.field_border, t.canvas) >= 3.0, "{k:?} control borders: {:.2}", contrast(t.field_border, t.canvas));
            // A divider that parts things is a graphic the eye needs: 3:1 on the surfaces it is drawn on.
            for s in [Surface::Card, Surface::Raised] {
                assert!(contrast(t.divider, t.surface(s)) >= 3.0, "{k:?} divider on {s:?}: {:.2}", contrast(t.divider, t.surface(s)));
            }
            // A notice's words and their quieter detail read on every notice's wash.
            for (name, wash) in [("success", t.success_soft), ("danger", t.danger_soft), ("warning", t.warning_soft), ("info", t.info_soft)] {
                for s in [Surface::Pane, Surface::Page, Surface::Card] {
                    let bg = over(wash, t.surface(s));
                    for (ink, fg) in [("text", t.text), ("text_dim", t.text_dim)] {
                        assert!(contrast(fg, bg) >= 4.5, "{k:?} {ink} on the {name} wash over {s:?}: {:.2}", contrast(fg, bg));
                    }
                }
            }
            // A message ticked while selecting: what is said on its highlight reads, the person's
            // bubble (the same wash again) stands out from it as it does from the page, and it
            // stands out from the page.
            let ticked = over(t.accent_soft, t.canvas);
            let bubble = over(t.accent_soft, ticked);
            for (ink, fg) in [("text", t.text), ("text_dim", t.text_dim), ("text_faint", t.text_faint), ("accent_ink", t.accent_ink)] {
                assert!(contrast(fg, ticked) >= 4.5, "{k:?} {ink} on a ticked message: {:.2}", contrast(fg, ticked));
            }
            assert!(contrast(t.text, bubble) >= 4.5, "{k:?} text in a ticked bubble: {:.2}", contrast(t.text, bubble));
            let (on_page, on_tint) = (contrast(ticked, t.canvas), contrast(bubble, ticked));
            assert!(on_page >= 1.1 && on_tint >= 1.1, "{k:?}: the highlight on the page {on_page:.3}, a bubble on it {on_tint:.3}");
            // The same on a message holding a find match, the one shown or another, ticked or not.
            // The mark that says it holds one is in `accent_ink`, so it can be seen there too.
            for (shown, tick) in [(false, false), (true, false), (false, true), (true, true)] {
                let bg = over(crate::project::match_fill(&t, shown, tick), if tick { ticked } else { t.canvas });
                for (ink, fg) in [("text", t.text), ("text_dim", t.text_dim), ("text_faint", t.text_faint), ("accent_ink", t.accent_ink)] {
                    assert!(contrast(fg, bg) >= 4.5, "{k:?} {ink} on a match (shown {shown}, ticked {tick}): {:.2}", contrast(fg, bg));
                }
            }
            // A message pointed at while selecting, ticked, located, or any of these together, with a
            // find match in it or not: what is said reads, in the person's bubble too. The bar of a
            // located one can be seen there and on the page, and its wash is told from the others'.
            let states = (0..8).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0));
            for ((hover, ticked, located), found) in states.flat_map(|s| [None, Some(false), Some(true)].map(|found| (s, found))) {
                let case = format!("{k:?}, hovered {hover}, ticked {ticked}, located {located}, a match (shown) {found:?}");
                let part = |on: bool| f32::from(u8::from(on));
                let washes = crate::project::row_washes(&t, part(hover), part(ticked), part(located), found.is_some());
                let row = washes.into_iter().fold(t.canvas, |bg, wash| over(wash, bg));
                let bg = found.map_or(row, |shown| over(crate::project::match_fill(&t, shown, ticked || located), row));
                for (ink, fg) in [("text", t.text), ("text_dim", t.text_dim), ("accent_ink", t.accent_ink)] {
                    assert!(contrast(fg, bg) >= 4.5, "{case}: {ink} {:.2}", contrast(fg, bg));
                }
                assert!(contrast(t.text, over(t.accent_soft, bg)) >= 4.5, "{case}: text in a bubble");
                if located {
                    assert!(contrast(t.located, bg) >= 3.0 && contrast(t.located, t.canvas) >= 3.0, "{case}: its bar {:.2}", contrast(t.located, bg));
                }
            }
            let located = over(t.located_soft, t.canvas);
            assert!(contrast(t.text_faint, located) >= 4.5, "{k:?} text_faint on a located message: {:.2}", contrast(t.text_faint, located));
            assert!(located.r() > located.b() && ticked.b() > ticked.r(), "{k:?}: a located message is warm, {located:?}, a ticked one isn't, {ticked:?}");
            // Main buttons are ink-filled with the canvas colour as their label; a button that
            // deletes is filled in the danger colour, with the same label.
            assert!(contrast(t.canvas, t.text) >= 4.5, "{k:?} main buttons");
            assert!(contrast(t.canvas, t.danger) >= 4.5, "{k:?} buttons that delete: {:.2}", contrast(t.canvas, t.danger));
            assert_eq!(t.accent, BRAND);
        }
    }

    #[test]
    fn confidence_has_four_distinct_colours() {
        for k in ThemeKind::ALL {
            let t = Tokens::for_kind(k);
            let cs = [
                t.confidence(Some(Confidence::Observed)),
                t.confidence(Some(Confidence::Derived)),
                t.confidence(Some(Confidence::Inferred)),
                t.confidence(None),
            ];
            for (i, a) in cs.iter().enumerate() {
                for b in cs.iter().skip(i + 1) {
                    assert_ne!(a, b, "{k:?}");
                }
            }
        }
        assert_eq!(confidence_label(None), "Unknown");
    }
}
