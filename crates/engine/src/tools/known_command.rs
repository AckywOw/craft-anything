//! Reading a POSIX shell command whole, to say that nothing in it deletes outside the project. The
//! delete guard ([`super::interaction_tools`]) judges a command by what it might be and refuses
//! `S=$(…)` beside an absolute path, as the text doesn't say what `S` will run. This is the other
//! side: a strict reader that knows only a few programs and a small part of the shell's grammar,
//! and gives up (so the guard's refusal stands) at anything else. It never makes the guard refuse.
//!
//! It keeps track of two things the shell does, and only where the shell is certain to do them: a
//! `cd` before everything else, to a folder that is there, and a function defined on its own
//! ([`Reader::list`]). The shell may be bash or zsh, so what either reads its own way is refused.

use super::interaction_tools::{READS_ONLY, names_a_delete, names_a_runner, names_a_shell, really_inside, resolve_as_opened, windows_normalizes};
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
    let mut reader = Reader { text: command.chars().collect(), at: 0, depth: 0, root, cwd, functions: Vec::new(), piped: false };
    reader.list(None).is_some()
}

/// One word as the shell reads it.
#[derive(Default)]
struct Word {
    /// Its text with quotes out, and `$` where something is expanded.
    text: String,
    /// It holds an expansion or a substitution, so it may turn into anything, options included.
    expands: bool,
    /// It starts with an unquoted `name=`; with the name or the `=` quoted it is a program's name.
    assigns: bool,
}

/// What ends a command.
#[derive(Clone, Copy, PartialEq)]
enum Separator {
    /// `;`, a line break, the end of the text or a `)`: what follows runs whatever this did.
    End,
    And,
    Or,
    Pipe,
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
    /// What is read now takes its input from a pipe.
    piped: bool,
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
        let piped = self.piped;
        let mut before = Separator::End;
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\n')) {
                self.at += 1;
            }
            if self.peek() == end {
                self.at += 1;
                self.piped = piped;
                return Some(());
            }
            self.piped = piped || before == Separator::Pipe;
            let words = self.command()?;
            let after = self.separator()?;
            match words.first() {
                Some(w) if w.text == "cd" => {
                    if !only_cds || after != Separator::And {
                        return None;
                    }
                    self.change_directory(&words)?;
                }
                Some(_) => {
                    only_cds = false;
                    self.known(&words)?;
                }
                // A function was defined. In a substitution, a pipeline or another function, or
                // behind `&&` or `||`, the shell may not keep it. After the leading `cd`s it does
                // unless one of them fails, which `change_directory` leaves only to a folder that
                // goes away meanwhile; what a call may be then is for [`Reader::function`].
                None => {
                    let runs = before == Separator::End || (before == Separator::And && only_cds);
                    if self.depth > 0 || !runs || after != Separator::End {
                        return None;
                    }
                    only_cds = false;
                }
            }
            before = after;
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

    /// What ends a command. A `)` is left for the list it closes.
    fn separator(&mut self) -> Option<Separator> {
        let (separator, length) = match (self.peek(), self.peek_second()) {
            (None | Some(')'), _) => (Separator::End, 0),
            (Some('&'), Some('&')) => (Separator::And, 2),
            (Some('|'), Some('|')) => (Separator::Or, 2),
            (Some('|'), Some('&')) | (Some(';'), Some(';')) => return None,
            (Some('|'), _) => (Separator::Pipe, 1),
            (Some(';' | '\n'), _) => (Separator::End, 1),
            _ => return None,
        };
        self.at += length;
        Some(separator)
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
                    words.push(Word { text: "$".into(), expands: true, assigns: false });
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
    ///
    /// Should the shell not have the function after all (its `cd` failed, or a function of the name
    /// can't be replaced), a call runs whatever program has the name. So a call is known only with
    /// no arguments and nothing piped to it ([`Reader::known`]): a program told nothing has nothing
    /// to delete, unless it takes what to do from elsewhere or is no program at all, and those
    /// names are refused here.
    fn function(&mut self, name: String) -> Option<()> {
        let lower = name.to_ascii_lowercase();
        let taken = KNOWN.contains(&lower.as_str()) || READS_ONLY.contains(&lower.as_str()) || NO_FUNCTION.contains(&lower.as_str());
        if !is_name(&name) || taken || names_a_delete(&name) || names_a_shell(&name) || names_a_runner(&name) {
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
        let mut quoted = false;
        while let Some(c) = self.peek() {
            quoted |= matches!(c, '\'' | '"');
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
                    word.assigns |= c == '=' && !quoted && is_name(&word.text);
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
                self.nested(')')?;
            }
            '$' | '?' | '@' | '0'..='9' => self.at += 1,
            c if c.is_ascii_alphabetic() || c == '_' => {
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    self.at += 1;
                }
            }
            _ => return None,
        }
        // Zsh works out `"$x[y]"` as arithmetic, where a variable's text can run a command.
        (self.peek() != Some('[')).then_some(())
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
        let [_, Word { text, expands: false, .. }] = words else { return None };
        if text.contains("..") || !(text.starts_with('/') || text.starts_with("./") || Path::new(text).is_absolute()) {
            return None;
        }
        self.cwd = Some(self.in_project(text).filter(|p| p.is_dir())?);
        Some(())
    }

    /// Whether a command is one that deletes nothing outside the project.
    fn known(&self, words: &[Word]) -> Option<()> {
        let (first, args) = words.split_first()?;
        if first.assigns {
            // Alone, so it is no other program's setting, and to a name of one letter: a longer one
            // may be one the shell or a program reads (`PATH`, `GIT_PAGER`, zsh's `path` and
            // `histchars`), and there is no whole list of those.
            let one_letter = first.text.starts_with(|c: char| c.is_ascii_alphabetic()) && first.text.get(1..2) == Some("=");
            return (args.is_empty() && one_letter).then_some(());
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
            // It may write the project's `Cargo.lock`; with no `Cargo.toml` here cargo takes one
            // from the folders above.
            "cargo" => {
                literal && matches!(args.as_slice(), ["tree", rest @ ..] if known_tree_options(rest)) && self.in_the_project(|f| f.join("Cargo.toml").is_file())
            }
            "git" => self.known_git(&args, literal),
            "echo" => true,
            _ if READS_ONLY.contains(&program) => true,
            // See [`Reader::function`].
            _ => self.functions.iter().any(|f| f == program) && args.is_empty() && !self.piped,
        };
        known.then_some(())
    }

    fn known_git(&self, args: &[&str], literal: bool) -> bool {
        // Only the options that shape what is printed: others write a file (`--output`) or run a
        // program (`--ext-diff`).
        let shapes = |a: &str| {
            GIT_READ_OPTIONS.contains(&a)
                || ["--format=", "--pretty="].iter().any(|o| a.starts_with(o))
                || a.strip_prefix('-').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        };
        let reads = |args: &[&str]| literal && args.iter().all(|a| !a.starts_with('-') || shapes(a));
        match args {
            ["diff" | "log" | "show" | "status" | "rev-parse", rest @ ..] | ["stash", "list" | "show", rest @ ..] => reads(rest),
            // What these remove from the working tree is in the repository they run in, whatever
            // they are given: none has an option that writes elsewhere. So an expansion may be
            // given too, and git must find a repository of the project, not one around it.
            ["stash", "push" | "apply" | "pop" | "drop", ..] => self.in_the_project(|folder| {
                let git = folder.join(".git");
                git.is_file() || git.join("HEAD").is_file()
            }),
            _ => false,
        }
    }

    /// Whether the shell's folder or one above it, still in the project, is one `holds` takes.
    fn in_the_project(&self, holds: impl Fn(&Path) -> bool) -> bool {
        self.cwd.as_deref().is_some_and(|cwd| cwd.ancestors().take_while(|folder| really_inside(self.root, folder)).any(holds))
    }
}

/// The programs [`Reader::known`] reads beside [`READS_ONLY`]: a function may not take their names.
const KNOWN: &[&str] = &["sort", "sed", "cargo", "git", "echo"];

/// More names a function may not take, whatever [`names_a_delete`], [`names_a_shell`] and
/// [`names_a_runner`] say: words bash or zsh reads itself (a keyword before it looks for a
/// function), and programs that do something when told nothing (they run a file of the folder
/// they are in, or what they read).
const NO_FUNCTION: &[&str] = &[
    // Keywords, and zsh's words before a command.
    "case",
    "coproc",
    "do",
    "done",
    "elif",
    "else",
    "end",
    "esac",
    "fi",
    "for",
    "foreach",
    "function",
    "if",
    "in",
    "nocorrect",
    "noglob",
    "repeat",
    "select",
    "then",
    "time",
    "until",
    "while",
    // Builtins.
    "alias",
    "autoload",
    "bg",
    "bind",
    "break",
    "builtin",
    "bye",
    "caller",
    "chdir",
    "command",
    "compgen",
    "complete",
    "compopt",
    "continue",
    "declare",
    "dirs",
    "disable",
    "disown",
    "emulate",
    "enable",
    "eval",
    "exec",
    "exit",
    "export",
    "false",
    "fc",
    "fg",
    "float",
    "functions",
    "getopts",
    "hash",
    "help",
    "history",
    "integer",
    "jobs",
    "kill",
    "let",
    "limit",
    "local",
    "logout",
    "mapfile",
    "popd",
    "print",
    "printf",
    "pushd",
    "pwd",
    "read",
    "readarray",
    "readonly",
    "rehash",
    "return",
    "sched",
    "set",
    "setopt",
    "shift",
    "shopt",
    "source",
    "suspend",
    "test",
    "times",
    "trap",
    "true",
    "type",
    "typeset",
    "ulimit",
    "umask",
    "unalias",
    "unfunction",
    "unhash",
    "unlimit",
    "unset",
    "unsetopt",
    "vared",
    "wait",
    "whence",
    "where",
    "which",
    "zcompile",
    "zle",
    "zmodload",
    "zparseopts",
    "zstyle",
    // Programs that run another.
    "chroot",
    "doas",
    "env",
    "find",
    "flock",
    "ionice",
    "nice",
    "nohup",
    "setsid",
    "ssh",
    "start",
    "stdbuf",
    "strace",
    "su",
    "sudo",
    "taskset",
    "timeout",
    "watch",
    "winpty",
    "wsl",
    // Programs that run a file they find, or what they read.
    "ant",
    "at",
    "awk",
    "batch",
    "bun",
    "busybox",
    "cmake",
    "cron",
    "crontab",
    "deno",
    "ed",
    "ex",
    "gawk",
    "gmake",
    "gradle",
    "grunt",
    "gulp",
    "irb",
    "java",
    "just",
    "ksh93",
    "lua",
    "m4",
    "make",
    "mawk",
    "mvn",
    "nawk",
    "ninja",
    "nmake",
    "node",
    "nodejs",
    "npm",
    "npx",
    "osascript",
    "perl",
    "php",
    "pnpm",
    "python",
    "python2",
    "python3",
    "py",
    "rake",
    "ruby",
    "scons",
    "task",
    "tclsh",
    "toybox",
    "vi",
    "vim",
    "wish",
    "yarn",
];

/// Options of git's reading commands that only shape what is printed.
const GIT_READ_OPTIONS: &[&str] = &[
    "--",
    "--stat",
    "--shortstat",
    "--numstat",
    "--summary",
    "--name-only",
    "--name-status",
    "--oneline",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--cached",
    "--staged",
    "--quiet",
    "--patch",
    "--no-patch",
    "--porcelain",
    "--short",
    "--branch",
    "--all",
    "--graph",
    "--decorate",
    "--verify",
    "--abbrev-ref",
    "--show-toplevel",
    "-n",
    "-p",
    "-q",
    "-s",
    "-b",
    "-w",
];

/// Whether what follows `cargo tree` is only options that choose what it prints, each with its
/// value beside it or after `=`. Others point cargo at another folder, where it can write a lock
/// file, or change its settings.
fn known_tree_options(args: &[&str]) -> bool {
    const ALONE: &[&str] =
        &["--workspace", "--no-dedupe", "-d", "--duplicates", "--all-features", "--no-default-features", "--locked", "--offline", "--frozen", "-q"];
    const WITH_VALUE: &[&str] = &["-e", "--edges", "--target", "-f", "--format", "--prefix", "-p", "--package", "-i", "--invert", "--depth", "--features"];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let known = ALONE.contains(arg)
            || (WITH_VALUE.contains(arg) && args.next().is_some_and(|value| !value.starts_with('-')))
            || arg.split_once('=').is_some_and(|(option, _)| option.starts_with("--") && WITH_VALUE.contains(&option));
        if !known {
            return false;
        }
    }
    true
}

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
