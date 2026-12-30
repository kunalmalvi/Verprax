//! The proof map: one self-contained page with no external requests.
//!
//! Everything from the repository is escaped into markup here. The script is a
//! fixed string and never receives data by interpolation.

use crate::report::{Report, Status, Unit, clean};

fn escape(s: &str) -> String {
    clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A block to look at: a bad or doubtful status, or a planted bug that survived.
fn attention(r: &Report, u: &Unit) -> bool {
    matches!(u.status.css(), "bad" | "warn")
        || r.weak
            .iter()
            .any(|w| w.path == u.path && (u.start..u.start + u.added.len()).contains(&w.line))
}

fn header(r: &Report) -> String {
    let score = r.score();
    let tried = r.mutants;
    let caught = tried.saturating_sub(r.weak.len());
    let mut chips = vec![format!(
        "{} changed file(s) vs {}",
        r.files,
        escape(&r.base)
    )];
    if r.runs > 0 {
        chips.push(format!("{} test runs in {:.1}s", r.runs, r.seconds));
    }
    if tried > 0 {
        chips.push(format!("{caught} of {tried} planted bugs caught"));
    }
    let command = if r.command.is_empty() {
        String::new()
    } else {
        format!("<code>$ {}</code>", escape(&r.command_text()))
    };
    format!(
        "<header class=\"{tone}\"><div class=\"ring\" style=\"--p:{p}\"><div><b>{score}</b><small>proof</small></div></div>\
         <div><p class=\"brand\">verprax proof map</p><h1>{verdict}</h1><p class=\"advice\">{advice}</p>\
         <p class=\"chips\">{chips}</p>{command}</div></header>",
        tone = r.verdict.css(),
        p = score.unwrap_or(0),
        score = score.map_or("–".to_string(), |s| format!("{s}%")),
        verdict = r.verdict.name(),
        advice = r.verdict.advice(),
        chips = chips
            .iter()
            .map(|c| format!("<span>{c}</span>"))
            .collect::<String>(),
    )
}

fn tasks(r: &Report) -> String {
    let steps = r.next_steps();
    if steps.is_empty() {
        return String::new();
    }
    let all = format!(
        "{}\nDo not skip, weaken or delete tests to get past these.",
        steps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {s}", i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let items: String = steps
        .iter()
        .map(|s| {
            format!(
                "<li><span>{0}</span><button type=\"button\" data-copy=\"{0}\">Copy</button></li>",
                escape(s)
            )
        })
        .collect();
    format!(
        "<section class=\"tasks\"><div class=\"bar\"><h2>Do this next</h2>\
         <button type=\"button\" class=\"primary\" data-copy=\"{}\">Copy all for your agent</button></div><ol>{items}</ol></section>",
        // `escape` drops control characters, so line breaks are added back.
        all.lines().map(escape).collect::<Vec<_>>().join("&#10;")
    )
}

fn evidence(r: &Report) -> String {
    let mut out = String::new();
    if !r.experiments.is_empty() {
        out.push_str("<section><h2>Experiments</h2><div class=\"cards\">");
        for e in &r.experiments {
            out.push_str(&format!(
                "<div class=\"card {}\"><b>{}</b><span>{}</span></div>",
                e.mark.css(),
                escape(&e.name),
                escape(&e.detail)
            ));
        }
        out.push_str("</div></section>");
    }
    for note in r.notes.iter().chain(&r.hint) {
        out.push_str(&format!("<p class=\"note\">{}</p>", escape(note)));
    }
    if !r.signals.is_empty() {
        out.push_str("<section><h2>Signals</h2><div class=\"cards\">");
        for s in &r.signals {
            let tone = match s.severity.name() {
                "high" => "bad",
                "medium" => "warn",
                _ => "info",
            };
            let line = if s.line > 0 {
                format!(":{}", s.line)
            } else {
                String::new()
            };
            out.push_str(&format!(
                "<div class=\"card {tone}\"><b>{}{line}</b><span>{}</span></div>",
                escape(&s.path),
                escape(&s.message)
            ));
        }
        out.push_str("</div></section>");
    }
    if let Some(output) = &r.failure_output {
        out.push_str(&format!(
            "<details class=\"log\"><summary>Test output</summary><pre>{}</pre></details>",
            output
                .trim_end()
                .lines()
                .map(escape)
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    out
}

fn block(r: &Report, u: &Unit, open: bool) -> String {
    let mut lines = String::new();
    for l in &u.removed {
        lines.push_str(&format!("<i class=\"del\">     - {}</i>", escape(l)));
    }
    // Trailing blank lines only add noise.
    let kept = u
        .added
        .iter()
        .rposition(|l| !l.trim().is_empty())
        .map_or(0, |i| i + 1);
    for (i, l) in u.added.iter().take(kept).enumerate() {
        let number = u.start + i;
        let survived: Vec<String> = r
            .weak
            .iter()
            .filter(|w| w.path == u.path && w.line == number)
            .map(|w| {
                if w.to.is_empty() {
                    format!("deleting {} went unnoticed", w.from)
                } else {
                    format!("{} -> {} went unnoticed", w.from, w.to)
                }
            })
            .collect();
        let (class, note) = if survived.is_empty() {
            ("add", String::new())
        } else {
            (
                "add weak",
                format!("<u>{}</u>", escape(&survived.join(" · "))),
            )
        };
        lines.push_str(&format!(
            "<i class=\"{class}\">{number:>4}   {}{note}</i>",
            escape(l)
        ));
    }
    format!(
        "<details class=\"unit {tone}\" data-file=\"{file}\" data-problem=\"{problem}\"{open}>\
         <summary><span>{status}</span> {file} {label} <em>{note}</em></summary><pre>{lines}</pre></details>",
        tone = u.status.css(),
        file = escape(&u.path),
        problem = u8::from(attention(r, u)),
        open = if open { " open" } else { "" },
        status = u.status.name(),
        label = u.label,
        note = escape(&u.note),
    )
}

fn map(r: &Report) -> String {
    let units: Vec<&Unit> = r
        .units
        .iter()
        .filter(|u| u.status != Status::Skipped)
        .collect();
    if units.is_empty() || r.runs == 0 {
        return String::new();
    }
    let problems = units.iter().filter(|u| attention(r, u)).count();
    let mut files: Vec<(&str, &str, usize)> = Vec::new();
    for u in &units {
        let rank = |tone: &str| {
            ["info", "good", "warn", "bad"]
                .iter()
                .position(|t| *t == tone)
        };
        let problem = usize::from(attention(r, u));
        match files.iter_mut().find(|f| f.0 == u.path) {
            Some(f) => {
                if rank(u.status.css()) > rank(f.1) {
                    f.1 = u.status.css();
                }
                f.2 += problem;
            }
            None => files.push((&u.path, u.status.css(), problem)),
        }
    }
    let nav: String = files
        .iter()
        .map(|(path, tone, count)| {
            let badge = if *count > 0 {
                format!("<small>{count}</small>")
            } else {
                String::new()
            };
            format!(
                "<button type=\"button\" class=\"file {tone}\" data-pick=\"{0}\" title=\"{0}\"><span>{0}</span>{badge}</button>",
                escape(path)
            )
        })
        .collect();
    let small = units.len() <= 8;
    let blocks: String = units
        .iter()
        .map(|u| block(r, u, small || attention(r, u)))
        .collect();
    format!(
        "<section class=\"map\"><div class=\"bar\"><h2>Proof map</h2><div class=\"filters\">\
         <button type=\"button\" data-filter=\"all\" class=\"on\">All {}</button>\
         <button type=\"button\" data-filter=\"problems\">Problems {problems}</button>\
         <input type=\"search\" placeholder=\"Search code or files\" aria-label=\"Search code or files\"></div></div>\
         <div class=\"layout\"><nav>{nav}</nav><div class=\"units\">{blocks}</div></div>\
         <p class=\"keys\">Press <kbd>J</kbd> and <kbd>K</kbd> to jump between problems. Click a file to focus on it.</p></section>",
        units.len()
    )
}

pub fn render(r: &Report) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'\">\
         <title>Verprax: {}</title><style>{STYLE}</style></head><body><main>{}{}{}{}</main><script>{SCRIPT}</script></body></html>\n",
        r.verdict.name(),
        header(r),
        tasks(r),
        evidence(r),
        map(r),
    )
}

const STYLE: &str = "\
:root{--bg:#0f0c07;--panel:#19140c;--line:#33291a;--text:#f5f5f4;--dim:#a8a29e;--code:#130f09;--good:#4ade80;--bad:#f87171;--warn:#fbbf24;--info:#78716c;--accent:#fbbf24}\
@media (prefers-color-scheme:light){:root{--bg:#faf8f4;--panel:#fff;--line:#e7e0d2;--text:#1c1917;--dim:#6b645c;--code:#fcfaf6;--good:#15803d;--bad:#dc2626;--warn:#b45309;--info:#a8a29e;--accent:#b45309}}\
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px/1.55 system-ui,-apple-system,'Segoe UI',sans-serif}\
main{max-width:1120px;margin:0 auto;padding:28px 20px 60px}\
.good{--tone:var(--good)}.warn{--tone:var(--warn)}.bad{--tone:var(--bad)}.info{--tone:var(--info)}\
header{display:flex;gap:28px;align-items:center;background:var(--panel);border:1px solid var(--line);border-top:5px solid var(--tone);border-radius:18px;padding:24px 28px}\
.ring{flex:none;width:148px;height:148px;border-radius:50%;background:conic-gradient(var(--tone) calc(var(--p)*1%),var(--line) 0);display:grid;place-items:center}\
.ring div{width:120px;height:120px;border-radius:50%;background:var(--panel);display:grid;place-content:center;text-align:center}\
.ring b{font-size:34px;line-height:1.1}.ring small{color:var(--dim)}\
.brand{margin:0;color:var(--accent);font-weight:700;letter-spacing:2px;text-transform:uppercase;font-size:12px}\
h1{margin:2px 0;font-size:36px;color:var(--tone);letter-spacing:1px}.advice{margin:0 0 10px;font-size:17px}\
.chips{display:flex;flex-wrap:wrap;gap:8px;margin:0 0 10px}.chips span{border:1px solid var(--line);border-radius:99px;padding:2px 12px;font-size:13px;color:var(--dim)}\
code{font:13px ui-monospace,Menlo,Consolas,monospace;color:var(--dim);overflow-wrap:anywhere}\
h2{font-size:13px;letter-spacing:2px;text-transform:uppercase;color:var(--dim);margin:30px 0 12px}\
.bar{display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap}.bar h2{margin-bottom:12px}.bar{margin-top:18px}\
button,input{font:inherit;font-size:13px;color:var(--text);background:var(--panel);border:1px solid var(--line);border-radius:8px;padding:5px 12px}\
button{cursor:pointer}button:hover,button:focus-visible,button.on{border-color:var(--accent)}button.primary{background:var(--accent);color:var(--bg);font-weight:700;border-color:var(--accent)}\
.tasks ol{margin:0;padding:0;list-style:none;counter-reset:n;background:var(--panel);border:1px solid var(--line);border-radius:14px}\
.tasks li{counter-increment:n;display:flex;gap:14px;align-items:center;padding:10px 16px;border-top:1px solid var(--line)}.tasks li:first-child{border-top:0}\
.tasks li::before{content:counter(n);flex:none;width:24px;height:24px;border-radius:50%;background:var(--line);display:grid;place-items:center;font-size:12px;font-weight:700}\
.tasks li span{flex:1;overflow-wrap:anywhere}\
.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(250px,1fr));gap:10px}\
.card{background:var(--panel);border:1px solid var(--line);border-left:4px solid var(--tone);border-radius:10px;padding:10px 14px;overflow-wrap:anywhere}.card b{display:block}.card span{color:var(--dim);font-size:14px}\
.note{border:1px dashed var(--line);border-radius:10px;padding:10px 14px;color:var(--dim)}\
.layout{display:grid;grid-template-columns:230px minmax(0,1fr);gap:14px;align-items:start}\
nav{position:sticky;top:10px;display:flex;flex-direction:column;gap:4px;max-height:92vh;overflow:auto}\
.file{display:flex;align-items:center;gap:8px;text-align:left;border-left:4px solid var(--tone)}.file span{flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;direction:rtl;text-align:left}.file small{color:var(--tone);font-weight:700}\
.unit{background:var(--panel);border:1px solid var(--line);border-left:4px solid var(--tone);border-radius:10px;margin-bottom:12px;overflow:hidden}\
.unit.at{outline:2px solid var(--accent)}\
summary{cursor:pointer;padding:9px 14px;font-size:14px;overflow-wrap:anywhere}summary span{font-weight:700;color:var(--tone);margin-right:8px}summary em{font-style:normal;color:var(--dim);margin-left:8px}\
pre{margin:0;padding:8px 0;overflow-x:auto;font:13px/1.65 ui-monospace,Menlo,Consolas,monospace;background:var(--code)}\
pre i{display:block;font-style:normal;padding:0 14px;white-space:pre;min-width:max-content}\
.unit.good i.add{background:color-mix(in srgb,var(--good) 8%,transparent)}.unit.bad i.add{background:color-mix(in srgb,var(--bad) 14%,transparent)}\
i.del{color:var(--dim);background:color-mix(in srgb,var(--bad) 7%,transparent)}\
.unit i.add.weak{background:color-mix(in srgb,var(--warn) 22%,transparent)}\
u{text-decoration:none;color:var(--warn);margin-left:20px;font-size:12px;font-weight:700}\
.log{margin-top:18px}.log pre{padding:10px 14px;border-radius:10px;white-space:pre-wrap}\
.keys{color:var(--dim);font-size:13px}kbd{border:1px solid var(--line);border-radius:4px;padding:0 6px}\
[hidden]{display:none!important}\
@media (max-width:760px){header{flex-direction:column;text-align:center}.chips{justify-content:center}.layout{grid-template-columns:1fr}nav{position:static;max-height:220px}}";

const SCRIPT: &str = "\
(function(){\
var units=[].slice.call(document.querySelectorAll('.unit'));\
var filter='all',file='',query='';\
function apply(){units.forEach(function(u){\
var ok=(filter==='all'||u.dataset.problem==='1')&&(!file||u.dataset.file===file)&&(!query||u.textContent.toLowerCase().indexOf(query)>-1);\
u.hidden=!ok;if(ok&&query)u.open=true;});}\
function copy(text,button){var done=function(){var was=button.textContent;button.textContent='Copied';setTimeout(function(){button.textContent=was;},1200);};\
var fallback=function(){var t=document.createElement('textarea');t.value=text;document.body.appendChild(t);t.select();document.execCommand('copy');t.remove();done();};\
if(navigator.clipboard){navigator.clipboard.writeText(text).then(done,fallback);}else{fallback();}}\
document.addEventListener('click',function(e){var b=e.target.closest('button');if(!b)return;\
if(b.dataset.copy!==undefined){copy(b.dataset.copy,b);return;}\
if(b.dataset.filter){filter=b.dataset.filter;document.querySelectorAll('[data-filter]').forEach(function(x){x.classList.toggle('on',x===b);});apply();return;}\
if(b.dataset.pick!==undefined){file=file===b.dataset.pick?'':b.dataset.pick;document.querySelectorAll('.file').forEach(function(x){x.classList.toggle('on',x.dataset.pick===file);});apply();}});\
document.addEventListener('input',function(e){if(e.target.type==='search'){query=e.target.value.toLowerCase();apply();}});\
var at=-1;document.addEventListener('keydown',function(e){\
if(e.target.tagName==='INPUT'||(e.key!=='j'&&e.key!=='k'))return;\
var list=units.filter(function(u){return !u.hidden&&u.dataset.problem==='1';});if(!list.length)return;\
at=(at+(e.key==='j'?1:-1)+list.length)%list.length;units.forEach(function(u){u.classList.remove('at');});\
list[at].classList.add('at');list[at].open=true;list[at].scrollIntoView({behavior:'smooth',block:'center'});});\
})();";
