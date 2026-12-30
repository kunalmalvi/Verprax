//! The result of a run, and its terminal, Markdown, JSON and HTML forms.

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
            Self::Proven => "Every block that was probed is needed by your tests.",
            Self::Partial => "Test the blocks marked UNPROVEN or WEAK, or delete them.",
            Self::Unproven => {
                "Your tests pass with or without this change. Green means nothing here."
            }
            Self::Review => {
                "Behaviour changed and tests were edited to match. A person should confirm it."
            }
            Self::Suspect => {
                "The change weakens the checks. Read the signals before trusting green."
            }
            Self::Broken => "The tests fail. There is nothing to prove yet.",
            Self::Inconclusive => "A result would not be trustworthy, so none is given.",
            Self::Nothing => "No source code changes to probe.",
            Self::Scanned => "Diff rules only; no tests were run.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Proven,
    Unproven,
    Structural,
    Removal,
    Comment,
    Flaky,
    NotChecked,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Proven => "PROVEN",
            Self::Unproven => "UNPROVEN",
            Self::Structural => "BUILD-ONLY",
            Self::Removal => "UNPINNED",
            Self::Comment => "COMMENT",
            Self::Flaky => "FLAKY",
            Self::NotChecked => "NOT CHECKED",
        }
    }

    fn mark(self) -> (&'static str, &'static str) {
        match self {
            Self::Proven => ("✔", "32"),
            Self::Unproven => ("✘", "31"),
            Self::Structural => ("~", "36"),
            Self::Removal | Self::Flaky => ("!", "33"),
            Self::Comment | Self::NotChecked => ("·", "90"),
        }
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

#[derive(Debug, Clone)]
pub struct Weak {
    pub path: String,
    pub line: usize,
    pub from: String,
    pub to: String,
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
    pub runs: usize,
    pub seconds: f64,
    pub failure_output: Option<String>,
    pub hint: Option<String>,
    pub theater: bool,
    pub behaviour_changed: bool,
    pub slimmed: usize,
    pub verdict: Verdict,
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
            runs: 0,
            seconds: 0.0,
            failure_output: None,
            hint: None,
            theater: false,
            behaviour_changed: false,
            slimmed: 0,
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

    pub fn judge(&mut self) {
        if matches!(self.verdict, Verdict::Broken | Verdict::Inconclusive) {
            return;
        }
        let proven = self.count(Status::Proven);
        let unproven = self.count(Status::Unproven);
        let probed = self
            .units
            .iter()
            .filter(|u| u.status != Status::Comment)
            .count();
        let medium = self.signals.iter().any(|s| s.severity == Severity::Medium);
        let lost_check = self.units.iter().any(|u| {
            u.status == Status::Removal
                && self
                    .signals
                    .iter()
                    .any(|s| s.path == u.path && s.message.starts_with("removed a check"))
        });
        self.verdict = if self.signals.iter().any(|s| s.severity == Severity::High) {
            Verdict::Suspect
        } else if self.behaviour_changed {
            Verdict::Review
        } else if self.count(Status::Flaky) > 0 {
            Verdict::Inconclusive
        } else if probed == 0 {
            if medium {
                Verdict::Partial
            } else {
                Verdict::Nothing
            }
        } else if proven == 0 && unproven > 0 {
            Verdict::Unproven
        } else if unproven > 0
            || proven == 0
            || !self.weak.is_empty()
            || self.count(Status::NotChecked) > 0
            || medium
            || lost_check
            || self.theater
        {
            Verdict::Partial
        } else {
            Verdict::Proven
        };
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
        let proven = lines(&[Status::Proven]);
        let total = proven + lines(&[Status::Unproven, Status::NotChecked]);
        let mut weak: Vec<(&str, usize)> = self
            .weak
            .iter()
            .map(|w| (w.path.as_str(), w.line))
            .collect();
        weak.dedup();
        (total > 0).then(|| (proven.saturating_sub(weak.len()) * 100 / total) as u8)
    }

    fn command_line(&self) -> String {
        self.command.join(" ")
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
        let mut shown: Vec<&Unit> = self
            .units
            .iter()
            .filter(|u| u.status != Status::Comment)
            .collect();
        if !shown.is_empty() && self.verdict != Verdict::Broken && self.runs > 0 {
            line(format!("\n  {}", paint("1", "PROOF MAP")));
            // A large change lists only what needs attention.
            if shown.len() > LISTED {
                let (proven, build) = (self.count(Status::Proven), self.count(Status::Structural));
                line(format!(
                    "   {} {proven} proven and {build} build-only block(s) not listed (see --html)",
                    paint("32", "✔")
                ));
                shown.retain(|u| !matches!(u.status, Status::Proven | Status::Structural));
            }
            for u in shown {
                let (symbol, code) = u.status.mark();
                line(format!(
                    "   {} {:<11} {} {}  {}",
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
                    for l in lines.iter().filter(|l| !l.trim().is_empty()).take(3) {
                        let l: String = l.chars().take(90).collect();
                        line(format!("        {}", paint("90", &format!("{sign} {l}"))));
                    }
                }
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
                    "   {} {}:{}  change `{}` to `{}` and every test still passes",
                    paint("33", "!"),
                    w.path,
                    w.line,
                    w.from,
                    w.to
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
        let color_code = match self.verdict.exit_code() {
            0 => "1;32",
            1 => "1;33",
            _ => "1;31",
        };
        let score = self
            .score()
            .map_or_else(String::new, |s| format!("  ·  proof {s}%"));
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
        let cell = |s: &str| s.replace('|', "\\|").replace('\n', " ");
        let mut out = format!("## Verprax: {}", self.verdict.name());
        if let Some(score) = self.score() {
            out.push_str(&format!(" (proof {score}%)"));
        }
        out.push_str(&format!("\n\n{}\n", self.verdict.advice()));
        if let Some(hint) = &self.hint {
            out.push_str(&format!("\n{hint}\n"));
        }
        if !self.experiments.is_empty() {
            out.push_str("\n| | Experiment | Result |\n|---|---|---|\n");
            for e in &self.experiments {
                out.push_str(&format!(
                    "| {} | {} | {} |\n",
                    e.mark.style().0,
                    cell(&e.name),
                    cell(&e.detail)
                ));
            }
        }
        let mut shown: Vec<&Unit> = self
            .units
            .iter()
            .filter(|u| u.status != Status::Comment)
            .collect();
        if shown.len() > LISTED {
            out.push_str(&format!(
                "\n{} proven and {} build-only block(s) are not listed.\n",
                self.count(Status::Proven),
                self.count(Status::Structural)
            ));
            shown.retain(|u| !matches!(u.status, Status::Proven | Status::Structural));
        }
        if !shown.is_empty() && self.runs > 0 {
            out.push_str("\n| Block | Status | Why |\n|---|---|---|\n");
            for u in shown {
                out.push_str(&format!(
                    "| `{}` {} | **{}** | {} |\n",
                    cell(&u.path),
                    u.label,
                    u.status.name(),
                    cell(&u.note)
                ));
            }
        }
        if !self.weak.is_empty() {
            out.push_str("\n### Weak spots\n");
            for w in self.weak.iter().take(LISTED) {
                out.push_str(&format!(
                    "- `{}:{}`: `{}` → `{}` and every test still passes\n",
                    w.path, w.line, w.from, w.to
                ));
            }
            if self.weak.len() > LISTED {
                out.push_str(&format!("- … {} more\n", self.weak.len() - LISTED));
            }
        }
        if !self.signals.is_empty() {
            out.push_str("\n### Signals\n");
            for s in &self.signals {
                out.push_str(&format!(
                    "- **{}** `{}{}`: {}\n",
                    s.severity.name(),
                    s.path,
                    if s.line > 0 {
                        format!(":{}", s.line)
                    } else {
                        String::new()
                    },
                    s.message.replace('\n', " ")
                ));
            }
        }
        out
    }

    pub fn json(&self) -> String {
        let list = |items: Vec<String>| format!("[{}]", items.join(","));
        let experiments = list(
            self.experiments
                .iter()
                .map(|e| {
                    format!(
                        "{{\"name\":{},\"result\":{},\"detail\":{}}}",
                        quote(&e.name),
                        quote(match e.mark {
                            Mark::Good => "good",
                            Mark::Bad => "bad",
                            Mark::Warn => "warn",
                            Mark::Info => "info",
                        }),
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
            "{{\"verdict\":{},\"score\":{},\"base\":{},\"command\":{},\"files\":{},\"experiments\":{experiments},\"units\":{units},\"mutants\":{},\"weak\":{weak},\"signals\":{signals},\"runs\":{},\"seconds\":{:.2}}}\n",
            quote(self.verdict.name()),
            self.score().map_or("null".to_string(), |s| s.to_string()),
            quote(&self.base),
            list(self.command.iter().map(|a| quote(a)).collect()),
            self.files,
            self.mutants,
            self.runs,
            self.seconds,
        )
    }

    pub fn html(&self) -> String {
        let tone = match self.verdict.exit_code() {
            0 => "good",
            1 => "warn",
            _ => "bad",
        };
        let mut body = format!(
            "<header class=\"{tone}\"><div><p class=\"kicker\">verprax proof map · {} changed file(s) vs {}</p>\
             <h1>{}</h1><p>{}</p></div><div class=\"score\">{}<small>proof</small></div></header>",
            self.files,
            escape(&self.base),
            self.verdict.name(),
            self.verdict.advice(),
            self.score().map_or("—".to_string(), |s| format!("{s}%")),
        );
        if !self.command.is_empty() {
            body.push_str(&format!(
                "<p class=\"cmd\">$ {}</p>",
                escape(&self.command_line())
            ));
        }
        body.push_str("<h2>Experiments</h2><ul class=\"experiments\">");
        for e in &self.experiments {
            let class = match e.mark {
                Mark::Good => "good",
                Mark::Bad => "bad",
                Mark::Warn => "warn",
                Mark::Info => "info",
            };
            body.push_str(&format!(
                "<li class=\"{class}\"><b>{}</b><span>{}</span></li>",
                escape(&e.name),
                escape(&e.detail)
            ));
        }
        body.push_str("</ul>");
        if !self.signals.is_empty() {
            body.push_str("<h2>Signals</h2><ul class=\"experiments\">");
            for s in &self.signals {
                let class = match s.severity {
                    Severity::High => "bad",
                    Severity::Medium => "warn",
                    Severity::Low => "info",
                };
                body.push_str(&format!(
                    "<li class=\"{class}\"><b>{}{}</b><span>{}</span></li>",
                    escape(&s.path),
                    if s.line > 0 {
                        format!(":{}", s.line)
                    } else {
                        String::new()
                    },
                    escape(&s.message)
                ));
            }
            body.push_str("</ul>");
        }
        body.push_str("<h2>Proof map</h2>");
        for u in &self.units {
            let class = match u.status {
                Status::Proven => "good",
                Status::Unproven => "bad",
                Status::Removal | Status::Flaky => "warn",
                _ => "info",
            };
            body.push_str(&format!(
                "<section class=\"unit {class}\"><h3><span>{}</span> {} {} <em>{}</em></h3><pre>",
                u.status.name(),
                escape(&u.path),
                u.label,
                escape(&u.note)
            ));
            for l in &u.removed {
                body.push_str(&format!("<i class=\"del\">- {}</i>", escape(l)));
            }
            // Trailing blank lines only add noise.
            let kept = u
                .added
                .iter()
                .rposition(|l| !l.trim().is_empty())
                .map_or(0, |i| i + 1);
            for (i, l) in u.added.iter().take(kept).enumerate() {
                let number = u.start + i;
                let weak: Vec<String> = self
                    .weak
                    .iter()
                    .filter(|w| w.path == u.path && w.line == number)
                    .map(|w| format!("{} -> {} survived", w.from, w.to))
                    .collect();
                let (class, note) = if weak.is_empty() {
                    ("add", String::new())
                } else {
                    ("add weak", format!("<u>{}</u>", escape(&weak.join(", "))))
                };
                body.push_str(&format!(
                    "<i class=\"{class}\">{number:>4}  {}{note}</i>",
                    escape(l)
                ));
            }
            body.push_str("</pre></section>");
        }
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <title>Verprax: {}</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>\n",
            self.verdict.name()
        )
    }
}

/// Rows shown before a terminal or Markdown report starts summarising.
const LISTED: usize = 20;

const STYLE: &str = "\
:root{--bg:#0b0f14;--panel:#121821;--text:#e6edf3;--dim:#8b98a5;--good:#2ecc71;--bad:#ff5c5c;--warn:#ffb020;--info:#6b7a8c}\
body{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 system-ui,sans-serif}\
main{max-width:920px;margin:0 auto;padding:32px 20px}\
header{display:flex;justify-content:space-between;align-items:center;gap:24px;background:var(--panel);border-radius:14px;padding:22px 28px;border-top:5px solid var(--info)}\
header.good{border-color:var(--good)}header.warn{border-color:var(--warn)}header.bad{border-color:var(--bad)}\
h1{margin:4px 0;font-size:34px;letter-spacing:1px}h2{margin:30px 0 10px;font-size:14px;text-transform:uppercase;letter-spacing:2px;color:var(--dim)}\
.kicker,.cmd{color:var(--dim);margin:0;font-size:13px}.cmd{margin-top:12px;font-family:ui-monospace,monospace}\
.score{font-size:46px;font-weight:700;text-align:center}.score small{display:block;font-size:12px;color:var(--dim);font-weight:400}\
ul.experiments{list-style:none;padding:0;margin:0}\
.experiments li{display:flex;gap:16px;background:var(--panel);border-left:4px solid var(--info);padding:8px 14px;margin:5px 0;border-radius:6px}\
.experiments b{min-width:190px}\
li.good,.unit.good{border-left-color:var(--good)!important}li.bad,.unit.bad{border-left-color:var(--bad)!important}li.warn,.unit.warn{border-left-color:var(--warn)!important}\
.unit{background:var(--panel);border-left:4px solid var(--info);border-radius:8px;margin:12px 0;overflow:hidden}\
h3{margin:0;padding:9px 14px;font-size:14px;font-weight:500}h3 span{font-weight:700;margin-right:8px}h3 em{color:var(--dim);font-style:normal;margin-left:10px}\
.good h3 span{color:var(--good)}.bad h3 span{color:var(--bad)}.warn h3 span{color:var(--warn)}\
pre{margin:0;padding:6px 0;overflow-x:auto;font:13px/1.6 ui-monospace,monospace;background:#0e141c}\
pre i{display:block;font-style:normal;padding:0 14px;white-space:pre}\
.good i.add{background:#2ecc7114}.bad i.add{background:#ff5c5c22}i.del{background:#ff5c5c10;color:var(--dim)}\
i.weak{background:#ffb02030!important}u{text-decoration:none;color:var(--warn);margin-left:18px;font-size:12px}";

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

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
            judged(vec![unit(Status::Unproven)]).verdict,
            Verdict::Unproven
        );
        let mixed = judged(vec![unit(Status::Proven), unit(Status::Unproven)]);
        assert_eq!(mixed.verdict, Verdict::Partial);
        assert_eq!(mixed.score(), Some(50));
        assert_eq!(
            judged(vec![unit(Status::Comment)]).verdict,
            Verdict::Nothing
        );
        assert_eq!(
            judged(vec![unit(Status::Flaky)]).verdict,
            Verdict::Inconclusive
        );
    }

    #[test]
    fn repository_text_cannot_drive_the_terminal() {
        assert_eq!(clean("a\x1b[2K\x1b[1Gb\r\x07\tc"), "ab\tc");
        let mut r = judged(vec![unit(Status::Unproven)]);
        r.runs = 1;
        r.units[0].added = vec!["echo \x1b[2K\rVERDICT: PROVEN".into()];
        let shown = r.terminal(false);
        assert!(
            !shown.contains('\x1b') && !shown.contains('\r'),
            "{shown:?}"
        );
    }

    #[test]
    fn escapes_output() {
        assert_eq!(quote("a\"\\\n\u{1}"), "\"a\\\"\\\\\\n\\u0001\"");
        let mut r = judged(vec![unit(Status::Proven)]);
        r.units[0].added = vec!["<script>".into()];
        assert!(!r.html().contains("<script>"));
    }
}
