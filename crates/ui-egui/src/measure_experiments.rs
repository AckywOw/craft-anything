//! R2.15 experiments: what does it cost to know the exact height of every message of a long
//! conversation without building its widgets? They print numbers and are ignored in normal runs:
//! `cargo test -p craft-anything-ui-egui --lib measure_experiments::e1 -- --ignored --nocapture --test-threads=1`

use crate::theme::{self, ThemeKind, Tokens};
use crate::{chat, glossary};
use egui::epaint::text::{Fonts, FontsView, Glyph, TextOptions, ViewportKey};
use egui::epaint::{Galley, Vertex};
use egui::text::LayoutJob;
use egui::{Context, FontFamily, FontId, FontProvider, Rect, vec2};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const WIDTHS: [f32; 2] = [560.0, 820.0];
const SCALES: [f32; 2] = [1.0, 2.0];
const CHUNK: usize = 64;
/// What wgpu gives by default; the app's window passes its device's own limit.
const TEXTURE_SIDE: usize = 8192;

// ---- the conversation ----------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, from: usize, to: usize) -> usize {
        from + (self.next() % (to - from + 1) as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn pick(&mut self, words: &[&'static str]) -> &'static str {
        words[self.next() as usize % words.len()]
    }
}

const LATIN: &[&str] = &[
    "the",
    "builder",
    "reads",
    "function",
    "and",
    "writes",
    "a",
    "test",
    "for",
    "customers",
    "list",
    "window",
    "opens",
    "faster",
    "when",
    "filters",
    "stay",
    "where",
    "they",
    "are",
    "in",
    "memory",
    "so",
    "nothing",
    "is",
    "loaded",
    "twice",
    "until",
    "person",
    "asks",
    "again",
    "library",
    "address",
    "to",
    "of",
    "call",
    "graph",
    "evidence",
    "shows",
    "that",
    "report",
    "saved",
    "before",
    "import",
    "finished",
    "it",
    "naïve",
    "café",
    "conversation",
    "waterfall",
];
const DEVANAGARI: &[&str] = &["नमस्ते", "दुनिया", "यह", "परीक्षण", "संदेश", "है", "किताब", "पढ़ना", "और", "लिखना", "क्या", "हम", "शक्ति", "प्रोग्राम"];
const ARABIC: &[&str] = &["مرحبا", "بالعالم", "هذه", "رسالة", "تجريبية", "في", "البرنامج", "من", "أجل", "القياس", "كتاب", "نافذة"];
const CJK: &[&str] = &["你好", "世界", "这是", "测试", "消息", "，", "こんにちは", "メッセージ", "設定", "を開く", "。", "한국어", "사용자", "程序", "窗口"];
const EMOJI: &[&str] = &["🎉", "👍", "🚀", "done", "ready", "✅", "👩‍💻", "🙂", "→", "built", "⚠️", "Привет", "Ελληνικά"];
const CODE: &[&str] = &["let", "value", "=", "read(path)?;", "if", "ready", "{", "}", "return", "fn", "main()", "items.len()", "//", "0x1f", "match"];

fn phrase(rng: &mut Rng, words: &[&'static str], chars: usize, marks: bool) -> String {
    let mut out = String::new();
    let mut n = 0;
    while n < chars {
        let word = rng.pick(words);
        if n > 0 {
            out.push(' ');
        }
        match rng.next() % 40 {
            0 if marks => out.push_str(&format!("**{word} {}**", rng.pick(words))),
            1 if marks => out.push_str(&format!("`{}`", rng.pick(CODE))),
            2 => out.push_str(&format!("{word}{}", rng.range(1, 9999))),
            3 => out.push_str(&format!("{word}.")),
            _ => out.push_str(word),
        }
        n += word.chars().count() + 1;
    }
    out
}

/// 1 to 8 paragraphs of 40 to 600 characters, a tenth of the messages in another script, one in
/// eight with a fenced block of code.
fn conversation(messages: usize) -> Vec<String> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    (0..messages)
        .map(|_| {
            let words = if rng.chance(10) { [DEVANAGARI, ARABIC, CJK, EMOJI][rng.range(0, 3)] } else { LATIN };
            let marks = rng.chance(60);
            let mut text = String::new();
            for i in 0..rng.range(1, 8) {
                if i > 0 {
                    text.push_str("\n\n");
                }
                if rng.chance(15) {
                    text.push_str("- ");
                }
                let chars = rng.range(40, 600);
                text.push_str(&phrase(&mut rng, words, chars, marks));
            }
            if rng.chance(12) {
                text.push_str("\n\n```rust\n");
                for _ in 0..rng.range(2, 14) {
                    let chars = rng.range(5, 90);
                    text.push_str(&phrase(&mut rng, CODE, chars, false));
                    text.push('\n');
                }
                text.push_str("```");
            }
            text
        })
        .collect()
}

// ---- from text to jobs: `chat::rich_text` and `chat::paragraph` without their `Ui` ----------------

struct Block {
    job: LayoutJob,
    /// Blank lines before it, each `space::XS`.
    gap: f32,
    pad: f32,
}

struct Look {
    t: Tokens,
    body: FontId,
    first_row: f32,
    spacing: f32,
    glossary: bool,
}

impl Look {
    fn of(ctx: &Context, glossary: bool) -> Self {
        let style = ctx.global_style();
        Self {
            t: Tokens::get(ctx),
            body: style.text_styles[&egui::TextStyle::Body].clone(),
            first_row: style.spacing.interact_size.y,
            spacing: style.spacing.item_spacing.y,
            glossary,
        }
    }

    fn blocks(&self, text: &str, width: f32) -> Vec<Block> {
        let mut out = Vec::new();
        let (mut in_code, mut code, mut gap) = (false, String::new(), 0.0);
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                if in_code {
                    let pad = theme::pad::PANEL.leftf();
                    let job = LayoutJob::simple(code.trim_end().to_owned(), theme::mono(theme::CAPTION), self.t.text, width - 2.0 * pad);
                    out.push(Block { job, gap: std::mem::take(&mut gap), pad });
                    code.clear();
                }
                in_code = !in_code;
            } else if in_code {
                code.push_str(line);
                code.push('\n');
            } else if line.trim_start().is_empty() {
                gap += theme::space::XS;
            } else {
                let line = line.trim_start();
                let (bullet, rest) = line.strip_prefix("- ").map_or((false, line), |rest| (true, rest));
                out.push(Block { job: self.paragraph(rest, bullet, width), gap: std::mem::take(&mut gap), pad: 0.0 });
            }
        }
        out
    }

    /// The job of `chat::paragraph`, piece by piece.
    fn paragraph(&self, text: &str, bullet: bool, width: f32) -> LayoutJob {
        let t = &self.t;
        let mut job = LayoutJob::default();
        job.wrap.max_width = width.max(1.0);
        job.first_row_min_height = self.first_row;
        if bullet {
            job.append("  •  ", 0.0, egui::TextFormat { font_id: self.body.clone(), color: t.accent, ..Default::default() });
        }
        for (bi, part) in text.split("**").enumerate() {
            for (ci, piece) in part.split('`').enumerate() {
                if piece.is_empty() {
                    continue;
                }
                if ci % 2 == 1 {
                    let font_id = theme::mono(self.body.size - 1.0);
                    job.append(piece, 0.0, egui::TextFormat { font_id, color: t.accent_ink, background: t.code_bg, ..Default::default() });
                    continue;
                }
                let font_id = if bi % 2 == 1 { theme::semibold(self.body.size) } else { self.body.clone() };
                let format = egui::TextFormat { font_id, color: t.text, ..Default::default() };
                if self.glossary {
                    for (run, _) in glossary::segments(piece) {
                        job.append(&run, 0.0, format.clone());
                    }
                } else {
                    job.append(piece, 0.0, format);
                }
            }
        }
        job
    }
}

// ---- contexts and frames -------------------------------------------------------------------------

/// Waits for the index of system fonts, which the app builds in the background as it starts.
fn system_fonts_ready() -> Arc<dyn FontProvider> {
    let provider = craft_ui::fonts::system_font_provider("en").expect("system fonts on desktop");
    let started = Instant::now();
    assert!(provider.font_for(&egui::FallbackRequest { cluster: "日", family: &FontFamily::Proportional }).is_some(), "a CJK system font");
    println!("system font index ready after {:.0} ms", ms(started.elapsed()));
    provider
}

/// A context as the app sets it up, with its fonts loaded.
fn app_context(scale: f32) -> Context {
    let ctx = Context::default();
    theme::install_fonts(&ctx);
    theme::apply(&ctx, ThemeKind::Studio);
    for _ in 0..3 {
        frame(&ctx, scale, |_| ());
    }
    ctx
}

struct Frame<R> {
    out: R,
    total: Duration,
    /// Inside the closure.
    inner: Duration,
    /// Atlas pixels sent to the GPU.
    uploaded: usize,
}

fn frame<R>(ctx: &Context, scale: f32, f: impl FnOnce(&mut egui::Ui) -> R) -> Frame<R> {
    let mut input = egui::RawInput {
        max_texture_side: Some(TEXTURE_SIDE),
        screen_rect: Some(Rect::from_min_size(Default::default(), vec2(1200.0, 800.0))),
        ..Default::default()
    };
    input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
    let (mut f, mut out, mut inner) = (Some(f), None, Duration::ZERO);
    let started = Instant::now();
    let mut output = ctx.run_ui(input, |ui| {
        if let Some(f) = f.take() {
            let started = Instant::now();
            out = Some(f(ui));
            inner = started.elapsed();
        }
    });
    let total = started.elapsed();
    let uploaded = output.textures_delta.set.values().flatten().map(|d| d.image.width() * d.image.height()).sum();
    output.textures_delta.clear();
    Frame { out: out.expect("the frame ran"), total, inner, uploaded }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn atlas(ctx: &Context) -> String {
    ctx.fonts(|f| {
        format!(
            "atlas {:?} fill {:.3} generation {}, {} galleys cached",
            f.font_image_size(),
            f.font_atlas_fill_ratio(),
            f.atlas_generation(),
            f.num_galleys_in_cache()
        )
    })
}

fn discovered(ctx: &Context) -> Vec<String> {
    ctx.fonts(|f| {
        f.discovered_fonts().iter().map(|i| format!("{} for {:?}", i.name, i.families.iter().map(|f| f.family.to_string()).collect::<Vec<_>>())).collect()
    })
}

fn profile() -> &'static str {
    if cfg!(debug_assertions) { "test profile" } else { "release" }
}

// ---- E1 ------------------------------------------------------------------------------------------

/// Frames needed when each measures messages until 4 ms are gone, and the longest of them.
fn slices(each: &[Duration]) -> (usize, Duration) {
    let limit = Duration::from_millis(4);
    let (mut count, mut now, mut longest) = (1, Duration::ZERO, Duration::ZERO);
    for d in each {
        if now >= limit {
            count += 1;
            now = Duration::ZERO;
        }
        now += *d;
        longest = longest.max(now);
    }
    (count, longest)
}

fn time_pass(ctx: &Context, scale: f32, messages: &[String], width: f32, label: &str) {
    let look = Look::of(ctx, true);
    let (mut build, mut lay, mut both) = (Vec::new(), Vec::new(), Vec::new());
    let (mut paragraphs, mut height, mut overhead) = (0, 0.0_f64, Duration::ZERO);
    for chunk in messages.chunks(CHUNK) {
        let done = frame(ctx, scale, |ui| {
            for text in chunk {
                let started = Instant::now();
                let blocks = look.blocks(text, width);
                let built = started.elapsed();
                let started = Instant::now();
                ui.fonts_mut(|f| {
                    for b in blocks {
                        paragraphs += 1;
                        height += f64::from(f.layout_job(b.job).size().y);
                    }
                });
                let laid = started.elapsed();
                build.push(built);
                lay.push(laid);
                both.push(built + laid);
            }
        });
        overhead += done.total - done.inner;
    }
    let sum = |v: &[Duration]| ms(v.iter().sum());
    let n = messages.len() as f64;
    let (frames, longest) = slices(&both);
    let mut sorted = lay.clone();
    sorted.sort();
    println!(
        "{label:>5} n={:<6} w={width} x{scale}: layout {:.0} ms, mean {:.1} us, p50 {:.1}, p99 {:.1}, max {:.0} us | jobs {:.0} ms, {:.1} us each | {:.0} messages per 4 ms, {frames} slices, longest {:.2} ms | rest of the frames {:.0} ms | {paragraphs} paragraphs, {height:.0} pt",
        messages.len(),
        sum(&lay),
        sum(&lay) * 1000.0 / n,
        sorted[sorted.len() / 2].as_secs_f64() * 1e6,
        sorted[sorted.len() * 99 / 100].as_secs_f64() * 1e6,
        sorted[sorted.len() - 1].as_secs_f64() * 1e6,
        sum(&build),
        sum(&build) * 1000.0 / n,
        n / frames as f64,
        ms(longest),
        ms(overhead),
    );
}

#[test]
#[ignore = "prints timings"]
fn e1_cost_of_measuring() {
    println!("E1, {}", profile());
    system_fonts_ready();
    let all = conversation(50_000);
    println!(
        "{} characters in 4,500 messages, {} in 50,000",
        all[..4500].iter().map(|m| m.chars().count()).sum::<usize>(),
        all.iter().map(|m| m.chars().count()).sum::<usize>()
    );
    for scale in SCALES {
        let ctx = app_context(scale);
        time_pass(&ctx, scale, &all[..4500], WIDTHS[0], "cold");
        time_pass(&ctx, scale, &all[..4500], WIDTHS[1], "warm");
        time_pass(&ctx, scale, &all[..4500], WIDTHS[0], "warm");
        println!("      {}", atlas(&ctx));
        time_pass(&ctx, scale, &all, WIDTHS[0], "warm");
        time_pass(&ctx, scale, &all, WIDTHS[1], "warm");
        println!("      {}", atlas(&ctx));
        println!("      {:?}", discovered(&ctx));
    }
    let ctx = app_context(1.0);
    for glossary in [true, false] {
        let look = Look::of(&ctx, glossary);
        let started = Instant::now();
        let blocks: usize = all[..4500].iter().map(|m| look.blocks(m, 560.0).len()).sum();
        println!("jobs only, glossary {glossary}: {:.1} ms for 4,500 messages, {blocks} blocks", ms(started.elapsed()));
    }
}

/// Which writing costs what, by the character, and the same work shared by several workers.
#[test]
#[ignore = "prints timings"]
fn e1_by_script_and_by_threads() {
    println!("E1 by script, {}", profile());
    system_fonts_ready();
    let ctx = app_context(1.0);
    let look = Look::of(&ctx, true);
    for (name, words) in [("Latin", LATIN), ("Devanagari", DEVANAGARI), ("Arabic", ARABIC), ("CJK", CJK), ("emoji and symbols", EMOJI), ("code words", CODE)] {
        for chars in [40, 600] {
            let mut rng = Rng(7);
            let texts: Vec<String> = (0..300).map(|_| phrase(&mut rng, words, chars, false)).collect();
            let count: usize = texts.iter().map(|t| t.chars().count()).sum();
            let mut took = Duration::ZERO;
            for width in [700.0, WIDTHS[0]] {
                let jobs: Vec<LayoutJob> = texts.iter().map(|t| look.paragraph(t, false, width)).collect();
                took = frame(&ctx, 1.0, |ui| ui.fonts_mut(|f| jobs.into_iter().for_each(|job| drop(f.layout_job(job))))).inner;
            }
            println!("  {name}, paragraphs of {chars}: {:.0} us each, {:.2} us a character", ms(took) * 1000.0 / 300.0, ms(took) * 1000.0 / count as f64);
        }
    }
    let messages = conversation(4500);
    for threads in [1, 2, 4, 8] {
        let started = Instant::now();
        std::thread::scope(|s| {
            for part in messages.chunks(messages.len().div_ceil(threads)) {
                s.spawn(move || measure(&app_context(1.0), 1.0, part, 560.0, false));
            }
        });
        println!("  4,500 messages, {threads} workers, jobs and layout: {:.0} ms", ms(started.elapsed()));
    }
}

/// The heights summed here against what the real widgets take.
#[test]
#[ignore = "prints a comparison"]
fn e1_same_height_as_the_widgets() {
    system_fonts_ready();
    let messages = conversation(4500);
    for scale in SCALES {
        let ctx = app_context(scale);
        let look = Look::of(&ctx, true);
        for width in WIDTHS {
            let (mut wrong, mut widgets, mut measured) = (0, Duration::ZERO, Duration::ZERO);
            for (i, text) in messages.iter().enumerate() {
                // In frames of their own, so neither finds the other's galleys.
                let real = frame(&ctx, scale, |ui| {
                    let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(width, f32::INFINITY));
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    chat::rich_text(&mut ui, text, true);
                    ui.min_rect().height()
                });
                frame(&ctx, scale, |_| ());
                let ours = frame(&ctx, scale, |ui| {
                    let mut y = 0.0;
                    for (i, b) in look.blocks(text, width).into_iter().enumerate() {
                        let h = ui.fonts_mut(|f| f.layout_job(b.job)).size().y;
                        y += b.gap + if i > 0 { look.spacing } else { 0.0 } + h + 2.0 * b.pad;
                    }
                    y
                });
                frame(&ctx, scale, |_| ());
                widgets += real.inner;
                measured += ours.inner;
                if real.out != ours.out {
                    wrong += 1;
                    if wrong <= 3 {
                        println!("message {i}: widgets {}, measured {}: {:?}", real.out, ours.out, text.chars().take(60).collect::<String>());
                    }
                }
            }
            println!("w={width} x{scale}: {wrong} of {} differ; widgets {:.0} ms, measured {:.0} ms", messages.len(), ms(widgets), ms(measured));
        }
    }
}

// ---- E2 ------------------------------------------------------------------------------------------

#[derive(Clone, PartialEq, Debug)]
struct Shape {
    size: [u32; 2],
    row_ends: Vec<usize>,
}

fn shape(g: &Galley) -> Shape {
    let mut end = 0;
    let row_ends = g
        .rows
        .iter()
        .map(|r| {
            end += r.char_count_including_newline().0;
            end
        })
        .collect();
    Shape { size: [g.size().x.to_bits(), g.size().y.to_bits()], row_ends }
}

type Shapes = Vec<Vec<Shape>>;

fn shapes_of(view: &mut FontsView<'_>, look: &Look, text: &str, width: f32) -> Vec<Shape> {
    look.blocks(text, width).into_iter().map(|b| shape(&view.layout_job(b.job))).collect()
}

/// Every message's shapes, laid out in frames of [`CHUNK`]; from the last message when `backwards`.
fn measure(ctx: &Context, scale: f32, messages: &[String], width: f32, backwards: bool) -> Shapes {
    let look = Look::of(ctx, true);
    let mut out = vec![Vec::new(); messages.len()];
    let mut order: Vec<usize> = (0..messages.len()).collect();
    if backwards {
        order.reverse();
    }
    for chunk in order.chunks(CHUNK) {
        frame(ctx, scale, |ui| {
            for &i in chunk {
                out[i] = ui.fonts_mut(|f| shapes_of(f, &look, &messages[i], width));
            }
        });
    }
    out
}

fn measure_raw(fonts: &mut Fonts, look: &Look, options: TextOptions, scale: f32, messages: &[String], width: f32) -> Shapes {
    let key = ViewportKey::default();
    messages
        .chunks(CHUNK)
        .flat_map(|chunk| {
            fonts.begin_pass(options, key);
            let mut view = fonts.with_pixels_per_point_for_viewport(scale, key);
            chunk.iter().map(|text| shapes_of(&mut view, look, text, width)).collect::<Vec<_>>()
        })
        .collect()
}

fn compare(what: &str, look: &Look, messages: &[String], width: f32, ui: &Shapes, worker: &Shapes) {
    let (mut total, mut wrong, mut heights, mut rows, mut shown) = (0, 0, 0, 0, 0);
    for (i, (a, b)) in ui.iter().zip(worker).enumerate() {
        assert_eq!(a.len(), b.len(), "the same blocks");
        for (p, (a, b)) in a.iter().zip(b).enumerate() {
            total += 1;
            if a == b {
                continue;
            }
            wrong += 1;
            heights += usize::from(a.size[1] != b.size[1]);
            rows += usize::from(a.row_ends != b.row_ends);
            if shown < 3 {
                shown += 1;
                let size = |s: &Shape| (f32::from_bits(s.size[0]), f32::from_bits(s.size[1]), s.row_ends.len());
                let text = look.blocks(&messages[i], width)[p].job.text.chars().take(50).collect::<String>();
                println!("    message {i} paragraph {p}: UI {:?}, worker {:?}: {text:?}", size(a), size(b));
            }
        }
    }
    println!("  {what}: {wrong} of {total} paragraphs differ ({heights} in height, {rows} in where rows end)");
}

/// Every script in every family, so both instances find their system fonts in the same order.
fn prime(ctx: &Context, scale: f32) {
    frame(ctx, scale, |ui| {
        for family in [FontFamily::Proportional, FontFamily::Monospace, theme::medium(1.0).family, theme::semibold(1.0).family] {
            for words in [LATIN, DEVANAGARI, ARABIC, CJK, EMOJI, CODE] {
                let job = LayoutJob::simple(words.join(" "), FontId::new(15.0, family.clone()), egui::Color32::WHITE, 500.0);
                ui.fonts_mut(|f| f.layout_job(job));
            }
        }
    });
}

fn is_send<T: Send>() -> &'static str {
    std::any::type_name::<T>()
}

#[test]
#[ignore = "prints a comparison"]
fn e2_a_second_font_instance() {
    println!("E2, {}; Send: {}, {}", profile(), is_send::<Fonts>(), is_send::<Context>());
    let provider = system_fonts_ready();
    let messages = Arc::new(conversation(4500));
    for scale in SCALES {
        let ctx = app_context(scale);
        let look = Look::of(&ctx, true);
        let (options, definitions) = ctx.fonts(|f| (*f.options(), f.definitions().clone()));
        println!("x{scale}: {options:?}");
        let ui: Vec<Shapes> = WIDTHS.iter().map(|w| measure(&ctx, scale, &messages, *w, false)).collect();
        println!("  UI found {:?}", discovered(&ctx));

        // The type itself, from public API: with the system fonts as `craft_ui` gives them, and with none.
        for (what, providers) in [("epaint Fonts + the raw system provider", vec![Arc::clone(&provider)]), ("epaint Fonts, definitions only", vec![])] {
            let (look2, messages2, definitions) = (Look::of(&ctx, true), Arc::clone(&messages), definitions.clone());
            let (shapes, made, took) = std::thread::spawn(move || {
                let started = Instant::now();
                let mut fonts = Fonts::new(options, definitions).with_font_providers(providers);
                let made = started.elapsed();
                let started = Instant::now();
                let shapes: Vec<Shapes> = WIDTHS.iter().map(|w| measure_raw(&mut fonts, &look2, options, scale, &messages2, *w)).collect();
                (shapes, made, started.elapsed())
            })
            .join()
            .expect("the worker");
            println!("  {what}: made in {:.1} ms, two widths in {:.0} ms", ms(made), ms(took));
            for (i, w) in WIDTHS.iter().enumerate() {
                compare(&format!("{what} w={w}"), &look, &messages, *w, &ui[i], &shapes[i]);
            }
        }

        // A second context set up by the app's own code, drawing nothing.
        for (what, backwards) in [("second Context", false), ("second Context, from the end", true)] {
            let messages2 = Arc::clone(&messages);
            let (shapes, made, took, found) = std::thread::spawn(move || {
                let started = Instant::now();
                let ctx = app_context(scale);
                let made = started.elapsed();
                let started = Instant::now();
                let shapes: Vec<Shapes> = WIDTHS.iter().map(|w| measure(&ctx, scale, &messages2, *w, backwards)).collect();
                (shapes, made, started.elapsed(), discovered(&ctx))
            })
            .join()
            .expect("the worker");
            println!("  {what}: made in {:.1} ms, two widths in {:.0} ms, found {found:?}", ms(made), ms(took));
            for (i, w) in WIDTHS.iter().enumerate() {
                compare(&format!("{what} w={w}"), &look, &messages, *w, &ui[i], &shapes[i]);
            }
        }

        // The same, but both have met every script in one order first.
        let ctx = app_context(scale);
        prime(&ctx, scale);
        let messages2 = Arc::clone(&messages);
        let worker = std::thread::spawn(move || {
            let ctx = app_context(scale);
            prime(&ctx, scale);
            WIDTHS.map(|w| measure(&ctx, scale, &messages2, w, true))
        });
        let ui = WIDTHS.map(|w| measure(&ctx, scale, &messages, w, false));
        let shapes = worker.join().expect("the worker");
        for (i, w) in WIDTHS.iter().enumerate() {
            compare(&format!("both primed, worker from the end w={w}"), &look, &messages, *w, &ui[i], &shapes[i]);
        }
    }
}

/// A system font found for one character also serves later ones, so does the order in which two
/// instances meet the scripts change what they lay out?
#[test]
#[ignore = "prints a comparison"]
fn e2_the_order_scripts_are_met_in() {
    println!("E2 order, {}", profile());
    system_fonts_ready();
    let samples = [
        "한국어 사용자",
        "漢字 直 骨 令",
        "你好 这是 测试",
        "こんにちは カタカナ",
        "مرحبا بالعالم",
        "नमस्ते दुनिया",
        "שלום עולם",
        "ภาษาไทย",
        "🎉 👩‍💻 ⚠️",
        "→ ✓ ⌘ ∑ ◆",
        "Ə ʻ ₿",
    ];
    let scale = 1.0;
    let lay = |ctx: &Context, text: &str| {
        let look = Look::of(ctx, true);
        frame(ctx, scale, |ui| {
            let g = ui.fonts_mut(|f| f.layout_job(look.paragraph(&format!("{text} ").repeat(12), false, 300.0)));
            (shape(&g), g.size())
        })
        .out
    };
    for primed in [false, true] {
        let mut differ = 0;
        for (i, first) in samples.iter().enumerate() {
            for (j, text) in samples.iter().enumerate() {
                if i == j {
                    continue;
                }
                let (a, b) = (app_context(scale), app_context(scale));
                if primed {
                    prime(&a, scale);
                    prime(&b, scale);
                }
                lay(&a, first);
                let (after, alone) = (lay(&a, text), lay(&b, text));
                if after.0 != alone.0 {
                    differ += 1;
                    println!("  primed {primed}: {text:?} after {first:?} is {:?}, alone {:?}", after.1, alone.1);
                }
            }
        }
        println!("  primed {primed}: {differ} of {} ordered pairs differ", samples.len() * (samples.len() - 1));
    }
}

#[test]
#[ignore = "prints timings"]
fn e2_the_worker_does_not_block() {
    println!("E2 blocking, {}", profile());
    system_fonts_ready();
    let messages = Arc::new(conversation(4500));
    let ctx = app_context(1.0);

    // The UI's fonts are held for all of the worker's pass: with a shared lock it would never answer.
    let (tx, rx) = mpsc::channel();
    let theirs = Arc::clone(&messages);
    ctx.fonts_mut(|_| {
        std::thread::spawn(move || {
            let ctx = app_context(1.0);
            measure(&ctx, 1.0, &theirs[..500], 560.0, false);
            let _ = tx.send(());
        });
        println!("worker finished while the UI held its fonts: {:?}", rx.recv_timeout(Duration::from_secs(60)));
    });

    // And the UI's own frames, alone and beside a worker.
    let look = Look::of(&ctx, true);
    let frames = |ctx: &Context| {
        let mut each: Vec<Duration> = messages[..3200]
            .chunks(32)
            .map(|chunk| {
                let done = frame(ctx, 1.0, |ui| {
                    for text in chunk {
                        for b in look.blocks(text, 700.0) {
                            ui.fonts_mut(|f| f.layout_job(b.job));
                        }
                    }
                });
                done.total
            })
            .collect();
        each.sort();
        format!("median {:.2} ms, p90 {:.2} ms, longest {:.2} ms", ms(each[each.len() / 2]), ms(each[each.len() * 9 / 10]), ms(each[each.len() - 1]))
    };
    frames(&ctx);
    println!("UI frames of 32 messages, alone: {}", frames(&ctx));
    let theirs = Arc::clone(&messages);
    let worker = std::thread::spawn(move || {
        let ctx = app_context(1.0);
        for _ in 0..3 {
            measure(&ctx, 1.0, &theirs, 560.0, false);
        }
    });
    std::thread::sleep(Duration::from_millis(100));
    let beside = frames(&ctx);
    println!("UI frames of 32 messages, worker running ({}): {beside}", !worker.is_finished());
    worker.join().expect("the worker");
}

// ---- E3 ------------------------------------------------------------------------------------------

/// The conversation above has few distinct glyphs; a long Chinese one has thousands.
#[test]
#[ignore = "prints timings"]
fn e3_many_glyphs_never_painted() {
    println!("E3 glyphs, {}", profile());
    system_fonts_ready();
    let han: Vec<char> = ('\u{4e00}'..='\u{9fa5}').collect();
    for scale in SCALES {
        let ctx = app_context(scale);
        let look = Look::of(&ctx, true);
        for round in ["new glyphs", "same glyphs"] {
            let (mut sent, mut most, mut rest, mut lay) = (0, 0, Duration::ZERO, Duration::ZERO);
            for chunk in han.chunks(200) {
                let done = frame(&ctx, scale, |ui| ui.fonts_mut(|f| f.layout_job(look.paragraph(&chunk.iter().collect::<String>(), false, 560.0)).size()));
                sent += done.uploaded;
                most = most.max(done.uploaded);
                rest = rest.max(done.total - done.inner);
                lay += done.inner;
            }
            println!(
                "  x{scale} {round}: {} characters in {:.0} ms, {:.1} Mpx sent in all, {:.1} Mpx in one frame, longest rest of a frame {:.2} ms; {}",
                han.len(),
                ms(lay),
                sent as f64 / 1e6,
                most as f64 / 1e6,
                ms(rest),
                atlas(&ctx)
            );
        }
    }
}

/// What a galley holds on the heap: its text, glyphs and mesh.
fn bytes(g: &Galley) -> usize {
    let glyphs: usize = g.rows.iter().map(|r| r.glyphs.len()).sum();
    g.job.text.len() + glyphs * size_of::<Glyph>() + g.num_vertices * size_of::<Vertex>() + g.num_indices * size_of::<u32>()
}

#[test]
#[ignore = "prints timings"]
fn e3_measuring_without_painting() {
    println!("E3, {}", profile());
    system_fonts_ready();
    let messages = conversation(4500);
    for scale in SCALES {
        let ctx = app_context(scale);
        let look = Look::of(&ctx, true);
        let label = |ui: &mut egui::Ui| {
            for i in 0..40 {
                ui.label(format!("row {i}"));
            }
        };
        for _ in 0..5 {
            frame(&ctx, scale, label);
        }
        println!("x{scale}: before: {}", atlas(&ctx));
        for round in ["cold", "warm"] {
            let mut held = 0;
            let done = frame(&ctx, scale, |ui| {
                label(ui);
                for text in &messages {
                    for b in look.blocks(text, 560.0) {
                        held += bytes(&ui.fonts_mut(|f| f.layout_job(b.job)));
                    }
                }
            });
            println!(
                "  {round}: 4,500 in one frame: {:.1} ms measuring, {:.2} ms the rest, {} atlas pixels sent, {} MB of galleys; {}",
                ms(done.inner),
                ms(done.total - done.inner),
                done.uploaded,
                held / 1_000_000,
                atlas(&ctx)
            );
            for i in 1..=5 {
                let done = frame(&ctx, scale, label);
                println!("    frame +{i}: {:.2} ms, {} atlas pixels sent; {}", ms(done.total), done.uploaded, atlas(&ctx));
            }
        }

        // 64 messages a frame, many frames; the time outside the measuring itself.
        let rest = |measuring: bool| {
            let mut each: Vec<Duration> = messages
                .chunks(CHUNK)
                .map(|chunk| {
                    let done = frame(&ctx, scale, |ui| {
                        label(ui);
                        let started = Instant::now();
                        if measuring {
                            for text in chunk {
                                for b in look.blocks(text, 820.0) {
                                    ui.fonts_mut(|f| f.layout_job(b.job));
                                }
                            }
                        }
                        started.elapsed()
                    });
                    done.total - done.out
                })
                .collect();
            each.sort();
            format!("median {:.3} ms, longest {:.3} ms", ms(each[each.len() / 2]), ms(each[each.len() - 1]))
        };
        println!("  frames that measure nothing: {}", rest(false));
        println!("  frames that measure 64, without the measuring: {}", rest(true));
        println!("  {}", atlas(&ctx));

        // The uncached path, which only `Fonts` has.
        let (options, definitions) = ctx.fonts(|f| (*f.options(), f.definitions().clone()));
        let provider = craft_ui::fonts::system_font_provider("en").expect("system fonts on desktop");
        let mut fonts = Fonts::new(options, definitions).with_font_providers(vec![provider]);
        let key = ViewportKey::default();
        for (what, cached) in [("cold uncached", false), ("uncached", false), ("cached", true), ("uncached", false), ("cached", true)] {
            let jobs: Vec<LayoutJob> = messages.iter().flat_map(|m| look.blocks(m, 560.0)).map(|b| b.job).collect();
            let (mut lay, mut begin) = (Duration::ZERO, Duration::ZERO);
            for chunk in jobs.chunks(4 * CHUNK) {
                let chunk = chunk.to_vec();
                let started = Instant::now();
                fonts.begin_pass(options, key);
                begin += started.elapsed();
                let started = Instant::now();
                for job in chunk {
                    if cached {
                        std::hint::black_box(fonts.with_pixels_per_point_for_viewport(scale, key).layout_job(job));
                    } else {
                        std::hint::black_box(fonts.layout_uncached_for_viewport(scale, key, Arc::new(job)));
                    }
                }
                lay += started.elapsed();
            }
            println!("  Fonts, {what}: {:.0} ms layout, {:.1} ms in begin_pass, {} galleys cached", ms(lay), ms(begin), fonts.num_galleys_in_cache());
        }
    }
}
