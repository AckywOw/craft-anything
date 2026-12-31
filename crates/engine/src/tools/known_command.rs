//! Reading a POSIX shell command whole, to say that nothing in it deletes outside the project. The
//! delete guard ([`super::interaction_tools`]) judges a command by what it might be and refuses
//! `S=$(…)` beside an absolute path, as the text doesn't say what `S` will run. This is the other
//! side: a strict reader that knows only a few programs and a small part of the shell's grammar,
//! and gives up (so the guard's refusal stands) at anything else. It never makes the guard refuse.

use super::interaction_tools::{READS_ONLY, really_inside, resolve_as_opened, windows_normalizes};
use crate::workspace::real_path;
use std::path::{Path, PathBuf};

/// How deep substitutions and function bodies may nest.
const MAX_DEPTH: usize = 8;

/// Whether every program `command` runs is one known to delete nothing outside the project at
/// `root`: programs that only read, `echo`, `cargo tree`, plain `sort` and `sed` filters, git
/// commands that read, and `git stash` in a repository of the project. `false` means only "not
/// known". `from` is the folder the shell starts in when the caller knows it; without it a
/// relative path is known only after a `cd` to a full one.
pub(super) fn deletes_nothing_outside(command: &str, root: &Path, from: Option<&Path>) -> bool {
    let cwd = match from.map(real_path) {
        Some(Some(from)) if really_inside(root, &from) => Some(from),
        Some(_) => return false,
        None => None,
    };
    let mut reader = Reader { text: command.chars().collect(), at: 0, depth: 0, root, cwd, functions: Vec::new() };
    reader.list(None).is_some()
}

/// One word as the shell reads it.
#[derive(Default)]
struct Word {
    /// Its text with quotes out, and `$` where something is expanded.
    text: String,
    /// It holds an expansion or a substitution, so it may turn into anything, options included.
    expands: bool,
}

/// Every method gives `None` at anything it doesn't know.
struct Reader<'a> {
    text: Vec<char>,
    at: usize,
    depth: usize,
    root: &'a Path,
    /// The shell's folder, links followed; `None` when it isn't known.
    cwd: Option<PathBuf>,
    /// Functions the command defined so far; each body was read as it was defined.
    functions: Vec<String>,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn peek_second(&self) -> Option<char> {
        self.text.get(self.at + 1).copied()
    }

    fn take(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.at += 1;
        }
    }

    /// Commands up to `end` (a substitution's `)`, a function's `}`), or to the end of the text.
    fn list(&mut self, end: Option<char>) -> Option<()> {
        // Only a `cd` before everything else moves the shell where this can follow it.
        let mut only_cds = self.depth == 0;
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\n')) {
                self.at += 1;
            }
            if self.peek() == end {
                self.at += 1;
                return Some(());
            }
            let words = self.command()?;
            let joined_by_and = self.separator()?;
            if words.first().is_some_and(|w| w.text == "cd") {
                if !only_cds || !joined_by_and {
                    return None;
                }
                self.change_directory(&words)?;
            } else {
                only_cds = false;
                if !words.is_empty() {
                    self.known(&words)?;
                }
            }
        }
    }

    /// A list inside this one, whose opening was just read.
    fn nested(&mut self, end: char) -> Option<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        self.list(Some(end))?;
        self.depth -= 1;
        Some(())
    }

    /// What ends a command, and whether it is `&&`. A `)` is left for the list it closes.
    fn separator(&mut self) -> Option<bool> {
        match (self.peek(), self.peek_second()) {
            (None | Some(')'), _) => Some(false),
            (Some('&'), Some('&')) => {
                self.at += 2;
                Some(true)
            }
            (Some('|'), Some('|')) => {
                self.at += 2;
                Some(false)
            }
            (Some('|'), Some('&')) | (Some(';'), Some(';')) => None,
            (Some('|' | ';' | '\n'), _) => {
                self.at += 1;
                Some(false)
            }
            _ => None,
        }
    }

    /// One simple command's words, its redirections checked. A function definition gives none.
    fn command(&mut self) -> Option<Vec<Word>> {
        let mut words: Vec<Word> = Vec::new();
        loop {
            self.skip_blanks();
            match (self.peek(), self.peek_second()) {
                (None | Some(';' | '\n' | '&' | '|' | ')'), _) => return (!words.is_empty()).then_some(words),
                (Some('('), Some(')')) => {
                    let [name] = words.as_slice() else { return None };
                    return self.function(name.text.clone()).map(|()| Vec::new());
                }
                (Some('<'), Some('(')) => {
                    self.at += 2;
                    self.nested(')')?;
                    words.push(Word { text: "$".into(), expands: true });
                }
                (Some('1' | '2'), Some('>')) => {
                    self.at += 1;
                    self.redirection()?;
                }
                (Some('>'), _) => self.redirection()?,
                _ => words.push(self.word()?),
            }
        }
    }

    /// `name() { …; }`, from its `()`: a new name, whose body is known too.
    fn function(&mut self, name: String) -> Option<()> {
        if !is_name(&name) || name == "cd" || KNOWN.contains(&name.as_str()) || READS_ONLY.contains(&name.as_str()) {
            return None;
        }
        self.at += 2;
        self.skip_blanks();
        if !self.take('{') || !matches!(self.peek(), Some(' ' | '\n')) {
            return None;
        }
        self.nested('}')?;
        self.functions.push(name);
        Some(())
    }

    /// `> file`, `>> file` or `>&2`, from its `>`: to a file of the project or `/dev/null`.
    fn redirection(&mut self) -> Option<()> {
        self.at += 1;
        if self.take('&') {
            // `>&2x` is a file.
            let stream = self.take('1') || self.take('2');
            return (stream && matches!(self.peek(), None | Some(' ' | '\t' | '\n' | ';' | '&' | '|' | ')'))).then_some(());
        }
        self.take('>');
        self.skip_blanks();
        let target = self.word()?;
        if target.expands {
            return None;
        }
        if target.text == "/dev/null" {
            return Some(());
        }
        // Git and cargo run programs their own files name.
        let settings = |part: &str| part.starts_with(".git") || part == ".cargo";
        let path = self.in_project(&target.text)?;
        (!path.components().any(|part| settings(&part.as_os_str().to_string_lossy().to_ascii_lowercase()))).then_some(())
    }

    fn word(&mut self) -> Option<Word> {
        let start = self.at;
        let mut word = Word::default();
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
                '\'' => {
                    self.at += 1;
                    while !self.take('\'') {
                        word.text.push(self.peek()?);
                        self.at += 1;
                    }
                }
                '"' => {
                    self.at += 1;
                    while !self.take('"') {
                        match self.peek()? {
                            '\\' | '`' => return None,
                            '$' => self.expansion(&mut word)?,
                            c => {
                                word.text.push(c);
                                self.at += 1;
                            }
                        }
                    }
                }
                '$' => self.expansion(&mut word)?,
                '\\' | '`' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '!' | '^' => return None,
                '#' if self.at == start => return None,
                c if c.is_control() => return None,
                c => {
                    word.text.push(c);
                    self.at += 1;
                }
            }
        }
        (self.at > start).then_some(word)
    }

    /// `$name`, `$$`, `$?`, `$1` or `$(…)`, from its `$`.
    fn expansion(&mut self, word: &mut Word) -> Option<()> {
        self.at += 1;
        word.text.push('$');
        word.expands = true;
        match self.peek()? {
            '(' => {
                self.at += 1;
                self.nested(')')
            }
            '$' | '?' | '@' | '0'..='9' => {
                self.at += 1;
                Some(())
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    self.at += 1;
                }
                Some(())
            }
            _ => None,
        }
    }

    /// Where `path` really is, when it is in the project.
    fn in_project(&self, path: &str) -> Option<PathBuf> {
        let mut path = path.to_string();
        if cfg!(windows) {
            // Git Bash writes C:\x as /c/x.
            if let Some((drive, rest)) = path.strip_prefix('/').and_then(|p| p.split_once('/'))
                && drive.len() == 1
            {
                path = format!("{drive}:/{rest}");
            }
            let after_drive = path.get(1..).filter(|p| p.starts_with(":/")).map_or(path.as_str(), |p| &p[1..]);
            if after_drive.contains(':') || windows_normalizes(&path) || path.starts_with('/') {
                return None;
            }
        }
        if path.is_empty() || path.contains('\\') {
            return None;
        }
        let base = if Path::new(&path).is_absolute() { self.root } else { self.cwd.as_deref()? };
        let real = real_path(&resolve_as_opened(base, &path)?)?;
        really_inside(self.root, &real).then_some(real)
    }

    /// `cd` to a folder of the project that is there. Not by a bare name, which `CDPATH` can move,
    /// or through `..`, which the shell takes off the path before it follows a link.
    fn change_directory(&mut self, words: &[Word]) -> Option<()> {
        let [_, Word { text, expands: false }] = words else { return None };
        if text.contains("..") || !(text.starts_with('/') || text.starts_with("./") || Path::new(text).is_absolute()) {
            return None;
        }
        self.cwd = Some(self.in_project(text).filter(|p| p.is_dir())?);
        Some(())
    }

    /// Whether a command is one that deletes nothing outside the project.
    fn known(&self, words: &[Word]) -> Option<()> {
        let (first, args) = words.split_first()?;
        if let Some((name, _)) = first.text.split_once('=') {
            // Alone, so it is no other program's setting. A name in capitals may be one the shell
            // or a program reads (`PATH`, `GIT_PAGER`), and zsh ties `path` to `PATH`.
            let ordinary = name.len() == 1 || (!name.contains("path") && !name.chars().any(|c| c.is_ascii_uppercase()));
            return (args.is_empty() && is_name(name) && ordinary).then_some(());
        }
        if first.expands {
            return None;
        }
        let program = first.text.as_str();
        // An expansion may turn into an option, so only a program with no option that matters
        // may be given one.
        let literal = args.iter().all(|a| !a.expands);
        let args: Vec<&str> = args.iter().map(|a| a.text.as_str()).collect();
        let known = match program {
            "sort" => literal && args.iter().all(|a| a.strip_prefix('-').is_none_or(|o| o.chars().all(|c| "bcdfghiknrstuVz,.0123456789".contains(c)))),
            "sed" => {
                let scripts: Vec<&str> = args.iter().copied().filter(|a| !matches!(*a, "-E" | "-r" | "-n")).collect();
                literal && matches!(scripts.as_slice(), [script] if only_substitutes(script))
            }
            "cargo" => literal && args.first() == Some(&"tree") && !args.iter().any(|a| a.starts_with("--c") || a.starts_with("-Z")),
            "git" => self.known_git(&args, literal),
            "echo" => true,
            _ => self.functions.iter().any(|f| f == program) || READS_ONLY.contains(&program),
        };
        known.then_some(())
    }

    fn known_git(&self, args: &[&str], literal: bool) -> bool {
        // `--output` writes a file, `--ext-diff` and `--textconv` run a program; git takes a
        // shortened option too.
        let reads = |args: &[&str]| literal && !args.iter().any(|a| ["--o", "--ext", "--te"].iter().any(|o| a.starts_with(o)));
        match args {
            ["diff" | "log" | "show" | "status" | "rev-parse", rest @ ..] | ["stash", "list" | "show", rest @ ..] => reads(rest),
            // What these remove from the working tree is in the repository they run in, whatever
            // they are given.
            ["stash", "push" | "apply" | "pop" | "drop", ..] => self.in_a_repository_of_the_project(),
            _ => false,
        }
    }

    /// Whether git run here works in a repository whose folder is in the project, not one around it.
    fn in_a_repository_of_the_project(&self) -> bool {
        self.cwd.as_deref().is_some_and(|cwd| {
            cwd.ancestors().take_while(|folder| really_inside(self.root, folder)).any(|folder| {
                let git = folder.join(".git");
                git.is_file() || git.join("HEAD").is_file()
            })
        })
    }
}

/// The programs [`Reader::known`] reads beside [`READS_ONLY`]: a function may not take their names.
const KNOWN: &[&str] = &["sort", "sed", "cargo", "git", "echo"];

fn is_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether a `sed` script is only `s/…/…/` commands, whose flags neither run (`e`) nor write (`w`).
fn only_substitutes(script: &str) -> bool {
    // In `[…]` some sed versions take `/` as text and others don't.
    if script.contains(['[', '\n']) {
        return false;
    }
    let mut rest = script.trim();
    loop {
        let Some(command) = rest.strip_prefix("s/") else { return false };
        let mut slashes = 0;
        let mut escaped = false;
        let end = command.find(|c| {
            slashes += usize::from(c == '/' && !escaped);
            escaped = c == '\\' && !escaped;
            slashes == 2
        });
        let Some(end) = end else { return false };
        let flags = command[end + 1..].trim_start_matches(|c: char| matches!(c, 'g' | 'i' | 'I' | 'p') || c.is_ascii_digit()).trim_start();
        if flags.is_empty() {
            return true;
        }
        let Some(next) = flags.strip_prefix(';') else { return false };
        rest = next.trim_start();
    }
}
