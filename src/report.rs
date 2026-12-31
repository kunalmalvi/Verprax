//! The result of a run: the verdict, what to do about it, and the output formats.

use crate::mutate::Fault;
use crate::scan::{Severity, Signal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Proven,
    Partial,
    Unproven,
    Review,
    Suspect,
    Broken,
    Inconclusive,
    Nothing,
    Scanned,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Proven => "PROVEN",
            Self::Partial => "PARTIAL",
            Self::Unproven => "UNPROVEN",
            Self::Review => "REVIEW",
            Self::Suspect => "SUSPECT",
            Self::Broken => "BROKEN",
            Self::Inconclusive => "INCONCLUSIVE",
            Self::Nothing => "NOTHING TO PROVE",
            Self::Scanned => "SCANNED",
        }
    }

    pub fn exit_code(self) -> u8 {
        match self {
            Self::Proven | Self::Nothing | Self::Scanned => 0,
            Self::Partial | Self::Unproven => 1,
            Self::Review | Self::Suspect => 2,
            Self::Broken => 3,
            Self::Inconclusive => 4,
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Self::Proven => "Your tests depend on this change and catch bugs planted in it.",
            Self::Partial => "Parts of this change could be wrong without any test noticing.",
            Self::Unproven => {
                "Your tests pass with or without this change. Green means nothing here."
            }
            Self::Review => {
                "Behaviour changed and tests were edited to match. A person should confirm it."
            }
            Self::Suspect => "The change weakens the checks. Do not trust green yet.",
            Self::Broken => "The tests fail. There is nothing to prove yet.",
            Self::Inconclusive => "A result would not be trustworthy, so none is given.",
            Self::Nothing => "No source code changes to probe.",
            Self::Scanned => "Diff rules only; no tests were run.",
        }
    }

    /// `good`, `warn` or `bad`, for colouring.
    fn tone(self) -> &'static str {
        match self.exit_code() {
            0 => "good",
            1 => "warn",
            _ => "bad",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Proven,
    /// The tests need it, but none of the bugs planted in it was noticed.
    Unchecked,
    Unproven,
    /// No test reaches the file.
    Untested,
    Structural,
    Removal,
    Skipped,
    Flaky,
    NotChecked,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Proven => "PROVEN",
            Self::Unchecked => "UNCHECKED",
            Self::Unproven => "UNPROVEN",
            Self::Untested => "UNTESTED",
            Self::Structural => "BUILD-ONLY",
            Self::Removal => "UNPINNED",
            Self::Skipped => "SKIPPED",
            Self::Flaky => "FLAKY",
            Self::NotChecked => "NOT CHECKED",
        }
    }

    fn mark(self) -> (&'static str, &'static str) {
        match self {
            Self::Proven => ("✔", "32"),
            Self::Unproven | Self::Untested => ("✘", "31"),
            Self::Structural => ("~", "36"),
            Self::Unchecked | Self::Removal | Self::Flaky => ("!", "33"),
            Self::Skipped | Self::NotChecked => ("·", "90"),
        }
    }

    fn tone(self) -> &'static str {
        match self {
            Self::Proven => "good",
            Self::Unproven | Self::Untested => "bad",
            Self::Unchecked | Self::Removal | Self::Flaky => "warn",
            _ => "info",
        }
    }

    fn needs_attention(self) -> bool {
        matches!(self.tone(), "bad" | "warn")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Bad,
    Warn,
    Info,
}

impl Mark {
    fn style(self) -> (&'static str, &'static str) {
        match self {
            Self::Good => ("✔", "32"),
            Self::Bad => ("✘", "31"),
            Self::Warn => ("!", "33"),
            Self::Info => ("·", "90"),
        }
    }

    fn tone(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Bad => "bad",
            Self::Warn => "warn",
            Self::Info => "info",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Experiment {
    pub name: String,
    pub mark: Mark,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub path: String,
    pub label: String,
    pub status: Status,
    pub note: String,
    /// First line in the new file.
    pub start: usize,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// A planted bug that no test noticed.
#[derive(Debug, Clone)]
pub struct Weak {
    pub path: String,
    pub line: usize,
    pub from: String,
    pub to: String,
    pub fault: Fault,
}

impl Weak {
    fn describe(&self) -> String {
        if self.to.is_empty() {
            format!("delete `{}` and every test still passes", self.from)
        } else {
            format!(
                "change `{}` to `{}` and every test still passes",
                self.from, self.to
            )
        }
    }

    fn step(&self) -> String {
        let at = format!("{}:{}", self.path, self.line);
        let goal = match self.fault {
            Fault::Boundary => "Test the exact boundary",
            Fault::Logic => "Test a case where only one side is true",
            Fault::Condition => "Test both outcomes of the condition",
            Fault::Return => "Assert on the returned value",
            Fault::Constant => "Assert on the exact value",
            Fault::Arithmetic => "Assert on the computed result",
            Fault::Call => "Assert on the effect of this call",
        };
        format!("{goal} at {at}: {}.", self.describe())
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    pub base: String,
    pub command: Vec<String>,
    pub files: usize,
    pub experiments: Vec<Experiment>,
    pub units: Vec<Unit>,
    pub weak: Vec<Weak>,
    pub mutants: usize,
    pub signals: Vec<Signal>,
    pub notes: Vec<String>,
    pub runs: usize,
    pub seconds: f64,
    pub failure_output: Option<String>,
    pub hint: Option<String>,
    pub theater: bool,
    pub behaviour_changed: bool,
    /// The time budget stopped something from being checked.
    pub incomplete: bool,
    pub verdict: Verdict,
}

const RAISE_BUDGET: &str = "Run Verprax again with a larger --budget";

/// Note on a block that was never tried because the budget ran out.
pub const OUT_OF_TIME: &str = "the time budget ran out";

/// Note on every block of a file whose whole change the tests can do without.
pub const WHOLE_FILE: &str = "tests pass with this file's whole change removed";

/// Rows shown before a terminal or Markdown report starts summarising.
const LISTED: usize = 20;

impl Unit {
    /// True when the finding is about the file, not about this block.
    fn file_wide(&self) -> bool {
        self.status == Status::Untested || self.note == WHOLE_FILE
    }
}

impl Report {
    pub fn new(base: String, command: Vec<String>) -> Self {
        Self {
            base,
            command,
            files: 0,
            experiments: Vec::new(),
            units: Vec::new(),
            weak: Vec::new(),
            mutants: 0,
            signals: Vec::new(),
            notes: Vec::new(),
            runs: 0,
            seconds: 0.0,
            failure_output: None,
            hint: None,
            theater: false,
            behaviour_changed: false,
            incomplete: false,
            // Replaced by `judge` unless an experiment settles it first.
            verdict: Verdict::Nothing,
        }
    }

    pub fn experiment(&mut self, name: &str, mark: Mark, detail: &str) {
        self.experiments.push(Experiment {
            name: name.to_string(),
            mark,
            detail: detail.to_string(),
        });
    }

    fn count(&self, status: Status) -> usize {
        self.units.iter().filter(|u| u.status == status).count()
    }

    /// Removed lines that looked like a safety check and that no test misses.
    pub fn lost_check(&self, unit: &Unit) -> bool {
        unit.status == Status::Removal
            && self
                .signals
                .iter()
                .any(|s| s.path == unit.path && s.message.starts_with("removed a check"))
    }

    pub fn judge(&mut self) {
        if matches!(self.verdict, Verdict::Broken | Verdict::Inconclusive) {
            return;
        }
        let proven = self.count(Status::Proven);
        let missed = self.count(Status::Unproven) + self.count(Status::Untested);
        let unfinished = self.incomplete || self.count(Status::NotChecked) > 0;
        // Anything here has a task in `next_steps`, so a failing verdict never
        // leaves the reader with nothing to do.
        let open = missed > 0
            || self.count(Status::Unchecked) > 0
            || self.count(Status::Removal) > 0
            || !self.weak.is_empty()
            || self.theater
            || unfinished
            || self.signals.iter().any(|s| s.severity == Severity::Medium);
        self.verdict = if self.signals.iter().any(|s| s.severity == Severity::High) {
            Verdict::Suspect
        } else if self.behaviour_changed {
            Verdict::Review
        } else if self.count(Status::Flaky) > 0 {
            Verdict::Inconclusive
        } else if proven == 0 && missed > 0 && !unfinished {
            // Claimed only when every block was actually tried.
            Verdict::Unproven
        } else if open {
            Verdict::Partial
        } else if proven == 0 {
            // Nothing changed that has behaviour of its own.
            Verdict::Nothing
        } else {
            Verdict::Proven
        };
    }

    /// True when the only thing wrong is that the budget ran out.
    pub fn only_unfinished(&self) -> bool {
        let steps = self.next_steps();
        (self.incomplete || self.count(Status::NotChecked) > 0)
            && !self.behaviour_changed
            && steps.iter().all(|s| s.starts_with(RAISE_BUDGET))
    }

    /// Share of the probed new lines that the tests depend on and constrain.
    pub fn score(&self) -> Option<u8> {
        // Without a test run there is nothing to put a number on.
        if self.runs == 0 || matches!(self.verdict, Verdict::Broken | Verdict::Inconclusive) {
            return None;
        }
        let lines = |wanted: &[Status]| -> usize {
            self.units
                .iter()
                .filter(|u| wanted.contains(&u.status))
                .map(|u| u.added.iter().filter(|l| !l.trim().is_empty()).count())
                .sum()
        };
        // What was never checked counts neither for nor against.
        let proven = lines(&[Status::Proven]);
        let total = proven + lines(&[Status::Unproven, Status::Untested, Status::Unchecked]);
        let mut weak: Vec<(&str, usize)> = self
            .weak
            .iter()
            .filter(|w| {
                self.units.iter().any(|u| {
                    u.status == Status::Proven
                        && u.path == w.path
                        && (u.start..u.start + u.added.len()).contains(&w.line)
                })
            })
            .map(|w| (w.path.as_str(), w.line))
            .collect();
        weak.dedup();
        (total > 0).then(|| (proven.saturating_sub(weak.len()) * 100 / total) as u8)
    }

    /// Concrete tasks, most serious first, written so that an agent can do them.
    pub fn next_steps(&self) -> Vec<String> {
        let mut steps = Vec::new();
        let at = |s: &Signal| {
            if s.line > 0 {
                format!("{}:{}", s.path, s.line)
            } else {
                s.path.clone()
            }
        };
        match self.verdict {
            Verdict::Broken => steps.push("Make the failing tests pass, then run Verprax again.".into()),
            Verdict::Inconclusive if self.count(Status::Flaky) == 0 => steps.push(
                "Fix the test command or the flaky test, so that the same code gives the same result."
                    .into(),
            ),
            _ => {}
        }
        for s in self.signals.iter().filter(|s| s.severity != Severity::Low) {
            steps.push(format!("Undo or justify this at {}: {}.", at(s), s.message));
        }
        if self.behaviour_changed {
            steps.push(
                "The old tests fail against this change, which passes only because tests or their \
                 settings were edited. Confirm that was asked for; if not, restore them and fix the code."
                    .into(),
            );
        }
        if self.theater {
            steps.push(
                "Your new tests pass without the change. Make them assert on the new behaviour."
                    .into(),
            );
        }
        for u in &self.units {
            let place = format!("{} {}", u.path, u.label);
            let code = u
                .added
                .iter()
                .map(|l| l.trim())
                .find(|l| l.chars().filter(|c| c.is_alphanumeric()).count() > 2)
                .unwrap_or("");
            let code: String = code.chars().take(70).collect();
            match u.status {
                Status::Untested | Status::Unproven if u.file_wide() => {
                    let step = if u.status == Status::Untested {
                        format!("Write a test for {}: no test reaches it.", u.path)
                    } else {
                        format!(
                            "Add a test that depends on the change in {}: everything passes without it.",
                            u.path
                        )
                    };
                    if !steps.contains(&step) {
                        steps.push(step);
                    }
                }
                Status::Unproven if u.removed.is_empty() => steps.push(format!(
                    "Add a test that fails without {place} (`{code}`), or delete the block."
                )),
                // Older lines were rewritten, so there may be nothing new to test.
                Status::Unproven => steps.push(format!(
                    "Add a test that fails without the change at {place} (`{code}`). If it only \
                     restructures code that must behave as before, no such test exists: say so \
                     instead of inventing one. The person can accept a refactor with \
                     `verprax --refactor`."
                )),
                Status::Unchecked => steps.push(format!(
                    "Assert on what {place} (`{code}`) does: it runs, but nothing checks it."
                )),
                Status::Flaky => steps.push(format!("Fix the flaky test that covers {place}.")),
                Status::Removal if self.lost_check(u) => steps.push(format!(
                    "A check was removed at {place} and no test misses it. Test it or restore it."
                )),
                Status::Removal => steps.push(format!(
                    "No test misses the lines removed at {place}. Add a test for what they did, or confirm they are not needed."
                )),
                _ => {}
            }
        }
        // Weak spots inside blocks that are already listed add nothing.
        for w in &self.weak {
            let listed = self.units.iter().any(|u| {
                u.status == Status::Unchecked
                    && u.path == w.path
                    && (u.start..u.start + u.added.len()).contains(&w.line)
            });
            if !listed {
                steps.push(w.step());
            }
        }
        if self.incomplete {
            steps.push(format!(
                "{RAISE_BUDGET}: the time budget ran out before everything was checked."
            ));
        }
        steps
    }

    fn command_line(&self) -> String {
        self.command.join(" ")
    }

    fn shown_units(&self) -> Vec<&Unit> {
        self.units
            .iter()
            .filter(|u| u.status != Status::Skipped)
            .collect()
    }

    /// A copy safe to print: no text from the repository keeps control characters.
    fn printable(&self) -> Self {
        let mut r = self.clone();
        r.base = clean(&r.base);
        r.command.iter_mut().for_each(|a| *a = clean(a));
        r.hint = r.hint.as_deref().map(clean);
        r.failure_output = r
            .failure_output
            .map(|o| o.lines().map(clean).collect::<Vec<_>>().join("\n"));
        r.notes.iter_mut().for_each(|n| *n = clean(n));
        for e in &mut r.experiments {
            e.detail = clean(&e.detail);
        }
        for u in &mut r.units {
            u.path = clean(&u.path);
            u.note = clean(&u.note);
            for l in u.added.iter_mut().chain(&mut u.removed) {
                *l = clean(l);
            }
        }
        for w in &mut r.weak {
            w.path = clean(&w.path);
            w.from = clean(&w.from);
            w.to = clean(&w.to);
        }
        for s in &mut r.signals {
            s.path = clean(&s.path);
            s.message = clean(&s.message);
        }
        r
    }

    pub fn terminal(&self, color: bool) -> String {
        self.printable().render_terminal(color)
    }

    /// What a stop hook hands back to the agent: short, and only what to do.
    pub fn instructions(&self) -> String {
        let r = self.printable();
        let score = r
            .score()
            .map_or_else(String::new, |s| format!(", proof {s}%"));
        let mut out = format!(
            "Verprax does not accept this change yet ({}{score}). {}\n",
            r.verdict.name(),
            r.verdict.advice()
        );
        for (i, step) in r.next_steps().iter().take(LISTED).enumerate() {
            out.push_str(&format!("{}. {step}\n", i + 1));
        }
        if let Some(output) = &r.failure_output {
            let lines: Vec<&str> = output.trim_end().lines().collect();
            out.push_str("Test output:\n");
            for l in &lines[lines.len().saturating_sub(8)..] {
                out.push_str(&format!("  {l}\n"));
            }
        }
        out.push_str("Do not skip, weaken or delete tests to get past this.\n");
        out
    }

    fn render_terminal(&self, color: bool) -> String {
        let paint = |code: &str, text: &str| {
            if color {
                format!("\x1b[{code}m{text}\x1b[0m")
            } else {
                text.to_string()
            }
        };
        let mut out = String::new();
        let mut line = |s: String| {
            out.push_str(&s);
            out.push('\n');
        };
        line(String::new());
        line(format!(
            "  {}  {} changed file(s) vs {}{}",
            paint("1", "verprax"),
            self.files,
            self.base,
            if self.command.is_empty() {
                String::new()
            } else {
                format!("  ·  {}", self.command_line())
            }
        ));
        if !self.experiments.is_empty() {
            line(format!("\n  {}", paint("1", "EXPERIMENTS")));
            for e in &self.experiments {
                let (symbol, code) = e.mark.style();
                line(format!(
                    "   {} {:<20} {}",
                    paint(code, symbol),
                    e.name,
                    e.detail
                ));
            }
        }
        for note in &self.notes {
            line(format!("\n  {note}"));
        }
        if let Some(hint) = &self.hint {
            line(format!("\n  {hint}"));
        }
        if let Some(output) = &self.failure_output {
            line(format!("\n  {}", paint("1", "TEST OUTPUT (end)")));
            let lines: Vec<&str> = output.trim_end().lines().collect();
            for l in &lines[lines.len().saturating_sub(12)..] {
                line(format!("   {}", paint("90", l)));
            }
        }
        let mut shown = self.shown_units();
        if !shown.is_empty() && self.verdict != Verdict::Broken && self.runs > 0 {
            line(format!("\n  {}", paint("1", "PROOF MAP")));
            // A large change lists only what needs attention.
            if shown.len() > LISTED {
                let unchecked = self.count(Status::NotChecked);
                let fine = shown.iter().filter(|u| !u.status.needs_attention()).count();
                if fine > unchecked {
                    line(format!(
                        "   {} {} block(s) without problems not listed (see --html)",
                        paint("32", "✔"),
                        fine - unchecked
                    ));
                }
                if unchecked > 0 {
                    line(format!(
                        "   {} {unchecked} block(s) NOT CHECKED: the time budget ran out",
                        paint("90", "·")
                    ));
                }
                shown.retain(|u| u.status.needs_attention());
            }
            // A finding about a whole file gets one line, however many blocks.
            let mut files: Vec<(&str, Status, usize)> = Vec::new();
            for u in shown.iter().filter(|u| u.file_wide()) {
                match files.iter_mut().find(|f| f.0 == u.path) {
                    Some(f) => f.2 += 1,
                    None => files.push((&u.path, u.status, 1)),
                }
            }
            for (path, status, blocks) in files.iter().take(LISTED) {
                let (symbol, code) = status.mark();
                let why = if *status == Status::Untested {
                    "no test reaches this file"
                } else {
                    "everything passes without this file's change"
                };
                line(format!(
                    "   {} {} {path}  {}",
                    paint(code, symbol),
                    paint(code, &format!("{:<11}", status.name())),
                    paint("90", &format!("{blocks} block(s): {why}"))
                ));
            }
            if files.len() > LISTED {
                line(format!("   … {} more file(s)", files.len() - LISTED));
            }
            shown.retain(|u| !u.file_wide());
            for u in shown.iter().take(LISTED * 2) {
                let (symbol, code) = u.status.mark();
                line(format!(
                    "   {} {} {} {}  {}",
                    paint(code, symbol),
                    paint(code, &format!("{:<11}", u.status.name())),
                    u.path,
                    u.label,
                    paint("90", &u.note)
                ));
                if matches!(u.status, Status::Unproven | Status::Removal) {
                    let (sign, lines) = if u.added.is_empty() {
                        ('-', &u.removed)
                    } else {
                        ('+', &u.added)
                    };
                    for l in lines.iter().filter(|l| !l.trim().is_empty()).take(2) {
                        let l: String = l.chars().take(90).collect();
                        line(format!("        {}", paint("90", &format!("{sign} {l}"))));
                    }
                }
            }
            if shown.len() > LISTED * 2 {
                line(format!("   … {} more", shown.len() - LISTED * 2));
            }
        }
        if !self.weak.is_empty() {
            line(format!(
                "\n  {}  ({} of {} planted bugs went unnoticed)",
                paint("1", "WEAK SPOTS"),
                self.weak.len(),
                self.mutants
            ));
            for w in self.weak.iter().take(LISTED) {
                line(format!(
                    "   {} {}:{}  {}",
                    paint("33", "!"),
                    w.path,
                    w.line,
                    w.describe()
                ));
            }
            if self.weak.len() > LISTED {
                line(format!(
                    "   … {} more (see --html)",
                    self.weak.len() - LISTED
                ));
            }
        }
        if !self.signals.is_empty() {
            line(format!("\n  {}", paint("1", "SIGNALS")));
            for s in &self.signals {
                let code = match s.severity {
                    Severity::High => "31",
                    Severity::Medium => "33",
                    Severity::Low => "90",
                };
                let at = if s.line > 0 {
                    format!("{}:{}", s.path, s.line)
                } else {
                    s.path.clone()
                };
                line(format!(
                    "   {} {at}  {}",
                    paint(code, &format!("{:<6}", s.severity.name().to_uppercase())),
                    s.message
                ));
            }
        }
        let steps = self.next_steps();
        if !steps.is_empty() {
            line(format!("\n  {}", paint("1", "DO THIS NEXT")));
            for (i, step) in steps.iter().take(6).enumerate() {
                line(format!("   {}. {step}", i + 1));
            }
            if steps.len() > 6 {
                line(format!(
                    "   … {} more (see --html or --json)",
                    steps.len() - 6
                ));
            }
        }
        let color_code = match self.verdict.tone() {
            "good" => "1;32",
            "warn" => "1;33",
            _ => "1;31",
        };
        let of = if self.count(Status::NotChecked) > 0 {
            " of what was checked"
        } else {
            ""
        };
        let score = self
            .score()
            .map_or_else(String::new, |s| format!("  ·  proof {s}%{of}"));
        let cost = if self.runs > 0 {
            format!("  ·  {} test run(s) in {:.1}s", self.runs, self.seconds)
        } else {
            String::new()
        };
        line(format!(
            "\n  {}{score}{cost}",
            paint(color_code, &format!("VERDICT: {}", self.verdict.name()))
        ));
        line(format!("  {}", self.verdict.advice()));
        out
    }

    pub fn markdown(&self) -> String {
        self.printable().render_markdown()
    }

    fn render_markdown(&self) -> String {
        // Text from the repository must not turn into links, images or tables.
        let text = |s: &str| {
            s.replace('\n', " ")
                .replace('<', "&lt;")
                .replace('[', "\\[")
                .replace('|', "\\|")
        };
        let mut out = format!("## Verprax: {}", self.verdict.name());
        if let Some(score) = self.score() {
            out.push_str(&format!(" (proof {score}%)"));
        }
        out.push_str(&format!("\n\n{}\n", self.verdict.advice()));
        for note in self.notes.iter().chain(&self.hint) {
            out.push_str(&format!("\n{}\n", text(note)));
        }
        let steps = self.next_steps();
        if !steps.is_empty() {
            out.push_str("\n### Do this next\n");
            for step in steps.iter().take(LISTED) {
                out.push_str(&format!("- [ ] {}\n", text(step)));
            }
            if steps.len() > LISTED {
                out.push_str(&format!("- … {} more\n", steps.len() - LISTED));
            }
        }
        if !self.experiments.is_empty() {
            out.push_str("\n| | Experiment | Result |\n|---|---|---|\n");
            for e in &self.experiments {
                out.push_str(&format!(
                    "| {} | {} | {} |\n",
                    e.mark.style().0,
                    text(&e.name),
                    text(&e.detail)
                ));
            }
        }
        let shown = self.shown_units();
        if !shown.is_empty() && self.runs > 0 {
            out.push_str(&format!(
                "\n<details><summary>Proof map ({} block(s))</summary>\n\n| Block | Status | Why |\n|---|---|---|\n",
                shown.len()
            ));
            for u in shown.iter().take(200) {
                out.push_str(&format!(
                    "| {} {} | **{}** | {} |\n",
                    text(&u.path),
                    u.label,
                    u.status.name(),
                    text(&u.note)
                ));
            }
            out.push_str("\n</details>\n");
        }
        out
    }

    pub fn json(&self) -> String {
        let list = |items: Vec<String>| format!("[{}]", items.join(","));
        let strings = |items: &[String]| list(items.iter().map(|s| quote(s)).collect());
        let experiments = list(
            self.experiments
                .iter()
                .map(|e| {
                    format!(
                        "{{\"name\":{},\"result\":{},\"detail\":{}}}",
                        quote(&e.name),
                        quote(e.mark.tone()),
                        quote(&e.detail)
                    )
                })
                .collect(),
        );
        let units = list(
            self.units
                .iter()
                .map(|u| {
                    format!(
                        "{{\"path\":{},\"lines\":{},\"status\":{},\"note\":{}}}",
                        quote(&u.path),
                        quote(&u.label),
                        quote(u.status.name()),
                        quote(&u.note)
                    )
                })
                .collect(),
        );
        let weak = list(
            self.weak
                .iter()
                .map(|w| {
                    format!(
                        "{{\"path\":{},\"line\":{},\"from\":{},\"to\":{}}}",
                        quote(&w.path),
                        w.line,
                        quote(&w.from),
                        quote(&w.to)
                    )
                })
                .collect(),
        );
        let signals = list(
            self.signals
                .iter()
                .map(|s| {
                    format!(
                        "{{\"severity\":{},\"path\":{},\"line\":{},\"message\":{}}}",
                        quote(s.severity.name()),
                        quote(&s.path),
                        s.line,
                        quote(&s.message)
                    )
                })
                .collect(),
        );
        format!(
            "{{\"verdict\":{},\"score\":{},\"base\":{},\"command\":{},\"files\":{},\"next_steps\":{},\"notes\":{},\"experiments\":{experiments},\"units\":{units},\"mutants\":{},\"weak\":{weak},\"signals\":{signals},\"runs\":{},\"seconds\":{:.2}}}\n",
            quote(self.verdict.name()),
            self.score().map_or("null".to_string(), |s| s.to_string()),
            quote(&self.base),
            strings(&self.command),
            self.files,
            strings(&self.next_steps()),
            strings(&self.notes),
            self.mutants,
            self.runs,
            self.seconds,
        )
    }

    /// The proof map as one self-contained page.
    pub fn html(&self) -> String {
        crate::page::render(self)
    }

    pub(crate) fn command_text(&self) -> String {
        self.command_line()
    }
}

impl Status {
    pub(crate) fn css(self) -> &'static str {
        self.tone()
    }
}

impl Mark {
    pub(crate) fn css(self) -> &'static str {
        self.tone()
    }
}

impl Verdict {
    pub(crate) fn css(self) -> &'static str {
        self.tone()
    }
}

/// Removes ANSI escape sequences and other control characters, keeping tabs.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next_if_eq(&'[').is_some() {
                // Parameters end at the first byte in the range `@` to `~`.
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
        } else if c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// JSON string literal.
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(status: Status) -> Unit {
        Unit {
            path: "a.py".into(),
            label: "L1".into(),
            status,
            note: String::new(),
            start: 1,
            added: vec!["x = 1".into()],
            removed: Vec::new(),
        }
    }

    fn judged(units: Vec<Unit>) -> Report {
        let mut r = Report::new("HEAD".into(), vec!["t".into()]);
        r.runs = 1;
        r.units = units;
        r.judge();
        r
    }

    #[test]
    fn verdict_follows_the_evidence() {
        assert_eq!(judged(vec![unit(Status::Proven)]).verdict, Verdict::Proven);
        assert_eq!(
            judged(vec![unit(Status::Untested)]).verdict,
            Verdict::Unproven
        );
        let mixed = judged(vec![unit(Status::Proven), unit(Status::Unchecked)]);
        assert_eq!(mixed.verdict, Verdict::Partial);
        assert_eq!(mixed.score(), Some(50));
        assert_eq!(
            judged(vec![unit(Status::Skipped)]).verdict,
            Verdict::Nothing
        );
        assert_eq!(
            judged(vec![unit(Status::Flaky)]).verdict,
            Verdict::Inconclusive
        );
    }

    #[test]
    fn every_problem_becomes_a_task() {
        let mut r = judged(vec![unit(Status::Unproven)]);
        r.weak.push(Weak {
            path: "a.py".into(),
            line: 1,
            from: ">".into(),
            to: ">=".into(),
            fault: Fault::Boundary,
        });
        let steps = r.next_steps();
        assert!(
            steps[0].starts_with("Add a test that fails without a.py L1"),
            "{steps:?}"
        );
        assert!(
            steps[1].starts_with("Test the exact boundary at a.py:1"),
            "{steps:?}"
        );
        assert!(judged(vec![unit(Status::Proven)]).next_steps().is_empty());
    }

    #[test]
    fn repository_text_cannot_drive_the_terminal() {
        assert_eq!(clean("a\x1b[2K\x1b[1Gb\r\x07\tc"), "ab\tc");
        let mut r = judged(vec![unit(Status::Unproven)]);
        r.units[0].added = vec!["echo \x1b[2K\rVERDICT: PROVEN".into()];
        let shown = r.terminal(false) + &r.instructions();
        assert!(
            !shown.contains('\x1b') && !shown.contains('\r'),
            "{shown:?}"
        );
    }

    #[test]
    fn escapes_output() {
        assert_eq!(quote("a\"\\\n\u{1}"), "\"a\\\"\\\\\\n\\u0001\"");
        let mut r = judged(vec![unit(Status::Proven), unit(Status::Unproven)]);
        r.units[0].added = vec!["<script>alert(1)</script>".into()];
        r.units[1].added = vec!["\"><img src=x onerror=alert(1)>".into()];
        let page = r.html();
        assert!(!page.contains("<script>alert") && !page.contains("<img src=x"));
        // The copied task list keeps one task per line.
        assert!(
            page.contains("or delete the block.&#10;Do not skip"),
            "{page}"
        );
        assert!(!r.markdown().contains("<img"));
    }
}
