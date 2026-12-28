//! Charts as SVG inside of an HTML page that needs nothing from the network.
//!
//! Every chart comes with a table of the same numbers, and everything that is shown when the pointer is over a mark can be
//! read there too.

use std::fmt::Write;

/// Text for HTML, also inside of an attribute in double quotes.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in crate::text::clean(s).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A table. The first `left` columns are text, the others numbers.
pub fn table(head: &[&str], rows: &[Vec<String>], left: usize) -> String {
    let mut out = String::from("<div class=\"wide\"><table>");
    let class = |i: usize| if i < left { "" } else { " class=\"n\"" };
    if !head.is_empty() {
        out.push_str("<thead><tr>");
        for (i, h) in head.iter().enumerate() {
            let _ = write!(out, "<th scope=\"col\"{}>{}</th>", class(i), esc(h));
        }
        out.push_str("</tr></thead>");
    }
    out.push_str("<tbody>");
    for r in rows {
        out.push_str("<tr>");
        for (i, c) in r.iter().enumerate() {
            let _ = write!(out, "<td{}>{}</td>", class(i), esc(c));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

/// What a mark says when the pointer is over it: a heading, and lines of a value, what it is, and the series it belongs to.
fn tip(head: &str, lines: &[(String, String, Option<usize>)]) -> String {
    let lines: Vec<serde_json::Value> =
        lines.iter().map(|(value, name, series)| serde_json::json!([value, name, series])).collect();
    esc(&serde_json::json!([head, lines]).to_string())
}

/// Numbers between which an axis has its lines: 0, and up to five round ones from there to at least `max`.
fn ticks(max: f64) -> Vec<f64> {
    if !(max.is_finite() && max > 0.0) {
        return vec![0.0, 1.0];
    }
    let rough = max / 4.0;
    let ten = 10f64.powf(rough.log10().floor());
    let step =
        [1.0, 2.0, 2.5, 5.0, 10.0].map(|s| s * ten).into_iter().find(|s| *s >= rough * 0.999).unwrap_or(ten * 10.0);
    let mut out = vec![0.0];
    while out.len() < 7 && out[out.len() - 1] < max * 0.999 {
        out.push(step * out.len() as f64);
    }
    out
}

/// A number on an axis: `0`, `0.5`, `2,000`, `20K`, `1.5M`.
fn on_axis(v: f64, max: f64) -> String {
    let (by, unit) = match max {
        m if m >= 1e9 => (1e9, "B"),
        m if m >= 1e6 => (1e6, "M"),
        m if m >= 1e4 => (1e3, "K"),
        _ => (1.0, ""),
    };
    if v == 0.0 { "0".into() } else { format!("{}{unit}", crate::format::number(v / by, 3)) }
}

/// How wide a text is about, in the units of the drawing. The fonts of the system differ, so there is always some room.
fn wide(s: &str) -> f64 {
    s.chars().map(|c| if c.is_ascii_uppercase() || !c.is_ascii() { 8.2 } else { 6.5 }).sum()
}

/// The beginning of a text that fits into so much room.
fn fit(s: &str, room: f64) -> String {
    if wide(s) <= room {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if wide(&out) + 16.0 > room {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_string() + "…"
}

const WIDTH: f64 = 760.0;

/// One thing of which there is much or little.
pub struct Bar {
    pub name: String,
    /// More about what it is, on a second line. Can be empty.
    pub what: String,
    pub low: f64,
    pub central: f64,
    pub high: f64,
    /// The number at its end.
    pub label: String,
    /// What else is known of it: value and name.
    pub more: Vec<(String, String)>,
}

impl Bar {
    pub fn whole_name(&self) -> String {
        if self.what.is_empty() { self.name.clone() } else { format!("{}: {}", self.name, self.what) }
    }
}

/// Horizontal bars from 0 to the central value, each with a line from its lowest to its highest. No value is negative.
pub fn bars(title: &str, rows: &[Bar]) -> String {
    const LEFT: f64 = 220.0;
    const RIGHT: f64 = 80.0;
    const THICK: f64 = 18.0;
    let row = if rows.iter().any(|r| !r.what.is_empty()) { 42.0 } else { 30.0 };
    let max = rows.iter().map(|r| r.high.max(r.central)).fold(0.0, f64::max);
    let ticks = ticks(max);
    let top = ticks[ticks.len() - 1];
    let room = WIDTH - LEFT - RIGHT;
    let x = |v: f64| LEFT + room * (v / top).clamp(0.0, 1.0);
    let height = rows.len() as f64 * row + 30.0;
    let bottom = height - 24.0;
    let mut s =
        format!("<svg viewBox=\"0 0 {WIDTH} {height}\" role=\"group\" aria-label=\"{}\" class=\"chart\">", esc(title));
    for t in &ticks {
        let class = if *t == 0.0 { "base" } else { "grid" };
        let _ = write!(s, "<line class=\"{class}\" x1=\"{0:.1}\" x2=\"{0:.1}\" y1=\"0\" y2=\"{bottom:.1}\"/>", x(*t));
        let _ = write!(
            s,
            "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
            x(*t),
            height - 6.0,
            on_axis(*t, top)
        );
    }
    for (i, r) in rows.iter().enumerate() {
        let (above, end) = (i as f64 * row, x(r.central));
        let (y, name) = (above + (row - THICK) / 2.0, esc(&r.whole_name()));
        let mut lines = vec![(r.label.clone(), title.to_string(), Some(0))];
        lines.extend(r.more.iter().map(|(v, n)| (v.clone(), n.clone(), None)));
        let _ = write!(
            s,
            "<g class=\"mark\" tabindex=\"0\" role=\"img\" aria-label=\"{name}: {}\" data-tip=\"{}\"><rect class=\"hit\" x=\"0\" \
             y=\"{above:.1}\" width=\"{WIDTH}\" height=\"{row}\"/>",
            esc(&r.label),
            tip(&r.whole_name(), &lines),
        );
        let mid = above + row / 2.0;
        let two = [("name", &r.name, mid - 3.0), ("name soft", &r.what, mid + 12.0)];
        let one = [("name", &r.name, mid + 4.0)];
        for (class, text, y) in if r.what.is_empty() { &one[..] } else { &two[..] } {
            let text = esc(&fit(text, LEFT - 16.0));
            let x = LEFT - 10.0;
            let _ = write!(s, "<text class=\"{class}\" x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"end\">{text}</text>");
        }
        let round = (end - LEFT).clamp(0.0, 4.0);
        // Square where it begins, round where it ends.
        let _ = write!(
            s,
            "<path class=\"s0 fill\" d=\"M{LEFT} {y:.1}H{:.1}q{round:.1} 0 {round:.1} {round:.1}V{:.1}q0 {round:.1} -{round:.1} \
             {round:.1}H{LEFT}Z\"/>",
            end - round,
            y + THICK - round,
        );
        let mut after = end;
        if r.high > r.low {
            let (a, b) = (x(r.low), x(r.high));
            let _ = write!(
                s,
                "<path class=\"range\" d=\"M{a:.1} {mid:.1}H{b:.1}M{a:.1} {0:.1}v8M{b:.1} {0:.1}v8\"/>",
                mid - 4.0
            );
            after = after.max(b);
        }
        let _ = write!(
            s,
            "<text class=\"value\" x=\"{:.1}\" y=\"{:.1}\">{}</text></g>",
            after + 8.0,
            mid + 4.0,
            esc(&r.label)
        );
    }
    s.push_str("</svg>");
    s
}

/// Something that changes with time. A gap where nothing is known.
pub struct Line {
    pub name: String,
    pub points: Vec<Option<f64>>,
}

/// At most three lines over the same steps in time. `mark` names one step at which something happened, and `show` writes a
/// value with its unit.
pub fn lines(
    title: &str,
    steps: &[String],
    all: &[Line],
    mark: Option<(usize, &str)>,
    show: &dyn Fn(f64) -> String,
) -> String {
    const HEIGHT: f64 = 280.0;
    const LEFT: f64 = 52.0;
    const TOP: f64 = 24.0;
    const BOTTOM: f64 = HEIGHT - 26.0;
    let max = all.iter().flat_map(|l| l.points.iter().flatten()).copied().fold(0.0, f64::max);
    let ticks = ticks(max);
    let top = ticks[ticks.len() - 1];
    let right = WIDTH - 16.0;
    let n = steps.len().max(2);
    let x = |i: usize| LEFT + (right - LEFT) * i as f64 / (n - 1) as f64;
    let y = |v: f64| BOTTOM - (BOTTOM - TOP) * (v / top).clamp(0.0, 1.0);
    let mut s = String::from("<ul class=\"legend\">");
    for (k, l) in all.iter().enumerate() {
        let _ = write!(s, "<li><i class=\"s{k} key\"></i>{}</li>", esc(&l.name));
    }
    let _ = write!(
        s,
        "</ul><svg viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"group\" aria-label=\"{}\" class=\"chart\">",
        esc(title)
    );
    for t in &ticks {
        let class = if *t == 0.0 { "base" } else { "grid" };
        let _ = write!(s, "<line class=\"{class}\" x1=\"{LEFT}\" x2=\"{right}\" y1=\"{0:.1}\" y2=\"{0:.1}\"/>", y(*t));
        let _ = write!(
            s,
            "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            LEFT - 8.0,
            y(*t) + 4.0,
            on_axis(*t, top)
        );
    }
    let every = steps.len().div_ceil(8).max(1);
    for (i, step) in steps.iter().enumerate().step_by(every) {
        let _ = write!(
            s,
            "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
            x(i),
            HEIGHT - 6.0,
            esc(step)
        );
    }
    if let Some((at, what)) = mark {
        // On the side where there is more room.
        let (anchor, by) = if at * 2 > steps.len() { ("end", -6.0) } else { ("start", 6.0) };
        let _ = write!(
            s,
            "<line class=\"event\" x1=\"{0:.1}\" x2=\"{0:.1}\" y1=\"{1:.1}\" y2=\"{BOTTOM}\"/><text class=\"name\" x=\"{2:.1}\" \
             y=\"{3:.1}\" text-anchor=\"{anchor}\">{4}</text>",
            x(at),
            TOP - 10.0,
            x(at) + by,
            TOP - 10.0,
            esc(what)
        );
    }
    for (k, l) in all.iter().enumerate() {
        let known = |i: usize| l.points.get(i).copied().flatten();
        let mut path = String::new();
        for i in 0..steps.len() {
            let Some(v) = known(i) else { continue };
            let pen = if i > 0 && known(i - 1).is_some() { 'L' } else { 'M' };
            let _ = write!(path, "{pen}{:.1} {:.1}", x(i), y(v));
        }
        let _ = write!(s, "<path class=\"s{k} line\" d=\"{path}\"/>");
        for i in 0..steps.len() {
            let Some(v) = known(i) else { continue };
            let alone = (i == 0 || known(i - 1).is_none()) && known(i + 1).is_none();
            let last = (i + 1..steps.len()).all(|j| known(j).is_none());
            if alone || last {
                let _ = write!(s, "<circle class=\"s{k} dot\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\"/>", x(i), y(v));
            }
        }
    }
    let half = (x(1) - x(0)) / 2.0;
    for (i, step) in steps.iter().enumerate() {
        let said: Vec<(String, String, Option<usize>)> = all
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let v = l.points.get(i).copied().flatten().map_or("not known".into(), show);
                (v, l.name.clone(), Some(k))
            })
            .collect();
        let aloud: Vec<String> = said.iter().map(|(v, n, _)| format!("{n} {v}")).collect();
        let _ = write!(
            s,
            "<g class=\"at\" tabindex=\"0\" role=\"img\" aria-label=\"{}: {}\" data-tip=\"{}\"><line class=\"cross\" \
             x1=\"{3:.1}\" x2=\"{3:.1}\" y1=\"{TOP}\" y2=\"{BOTTOM}\"/><rect class=\"hit\" x=\"{4:.1}\" y=\"0\" width=\"{5:.1}\" \
             height=\"{HEIGHT}\"/></g>",
            esc(step),
            esc(&aloud.join(", ")),
            tip(step, &said),
            x(i),
            (x(i) - half).max(0.0),
            half * 2.0,
        );
    }
    s.push_str("</svg>");
    s
}

/// For the page that the charts stand in. The colours are chosen so that people who see fewer of them can tell them apart,
/// on a light and on a dark ground.
pub const STYLE: &str = "
:root{color-scheme:light dark;--page:#f9f9f9;--ground:#fff;--ink:#191919;--soft:#666;--grid:#e7e7e7;--base:#c2c2c2;
--ring:rgba(11,11,11,.1);--s0:#257de0;--s1:#f47230;--s2:#00b894;--good:#0aac23;--warning:#fbb315;--serious:#f18a59}
@media(prefers-color-scheme:dark){:root{--page:#0b0b0b;--ground:#191919;--ink:#efefef;--soft:#9c9c9c;--grid:#303030;
--base:#474747;--ring:rgba(255,255,255,.1);--s0:#338ced;--s1:#e76624;--s2:#00a888}}
.s0{--c:var(--s0)}.s1{--c:var(--s1)}.s2{--c:var(--s2)}
.chart{display:block;width:100%;height:auto;margin:.5rem 0;font-size:12px}
.chart text{fill:var(--ink)}.chart .soft{fill:var(--soft)}.chart .tick{fill:var(--soft);font-variant-numeric:tabular-nums}
.grid{stroke:var(--grid)}.base{stroke:var(--base)}
.fill{fill:var(--c)}.line{fill:none;stroke:var(--c);stroke-width:2;stroke-linejoin:round;stroke-linecap:round}
.dot{fill:var(--c);stroke:var(--ground);stroke-width:2}.range{fill:none;stroke:var(--ink);stroke-width:1.5}
.event{stroke:var(--soft);stroke-width:1.5;stroke-dasharray:6 4}
.hit{fill:transparent}.cross{stroke:var(--soft);opacity:0}
.at:hover .cross,.at:focus .cross{opacity:1}.mark:hover .fill,.mark:focus .fill{filter:brightness(1.12)}
.at:focus,.mark:focus{outline:none}.mark:focus-visible .hit{stroke:var(--s0);stroke-width:2}
.legend{display:flex;flex-wrap:wrap;gap:.25rem 1.25rem;margin:.5rem 0 0;padding:0;list-style:none;color:var(--soft);font-size:.85rem}
.key{display:inline-block;width:16px;height:2px;margin-right:.4rem;vertical-align:middle;background:var(--c)}
#tip{position:fixed;z-index:9;pointer-events:none;max-width:22rem;padding:.5rem .7rem;border-radius:6px;font-size:.82rem;
background:var(--ground);color:var(--ink);box-shadow:0 0 0 1px var(--ring),0 6px 20px rgba(0,0,0,.18)}
#tip b{font-weight:600}#tip p{margin:.15rem 0 0;color:var(--soft)}
";

/// Shows what a mark says at the pointer and at the focus of the keyboard. It writes texts, never HTML.
pub const SCRIPT: &str = "(()=>{const t=document.getElementById('tip');\
const hide=()=>{t.hidden=true};\
const show=(g,x,y)=>{const [head,lines]=JSON.parse(g.dataset.tip);t.replaceChildren();\
const h=document.createElement('div');h.textContent=head;t.append(h);\
for(const [value,name,series] of lines){const p=document.createElement('p');\
if(series!==null){const k=document.createElement('i');k.className='key s'+Number(series);p.append(k)}\
const b=document.createElement('b');b.textContent=value+' ';p.append(b,name);t.append(p)}\
t.hidden=false;const w=t.offsetWidth,e=t.offsetHeight;\
t.style.left=Math.max(8,Math.min(x+14,innerWidth-w-8))+'px';t.style.top=Math.max(8,Math.min(y+14,innerHeight-e-8))+'px'};\
for(const g of document.querySelectorAll('[data-tip]')){\
g.addEventListener('pointermove',e=>show(g,e.clientX,e.clientY));g.addEventListener('pointerleave',hide);\
g.addEventListener('focus',()=>{const r=g.getBoundingClientRect();show(g,r.left+r.width/2,r.top+r.height/2)});\
g.addEventListener('blur',hide)}})()";

/// The `content` of the policy that lets a page run [`SCRIPT`] and nothing else, and load nothing.
pub fn policy() -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(SCRIPT.as_bytes());
    format!(
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{}'; base-uri 'none'; form-action 'none'",
        base64(&hash)
    )
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { SIGNS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_from_outside_becomes_html() {
        let bad = "</td><script>alert(1)</script>\" onclick='x' \u{202e}&";
        let e = esc(bad);
        assert!(!e.contains(['<', '>', '"', '\'']) && !e.contains('\u{202e}'), "{e}");
        let all = [
            table(&[bad], &[vec![bad.into()]], 1),
            bars(
                bad,
                &[Bar {
                    name: bad.into(),
                    what: bad.into(),
                    low: 1.0,
                    central: 2.0,
                    high: 3.0,
                    label: bad.into(),
                    more: vec![(bad.into(), bad.into())],
                }],
            ),
            lines(bad, &[bad.into()], &[Line { name: bad.into(), points: vec![Some(1.0)] }], Some((0, bad)), &|_| {
                bad.into()
            }),
        ];
        for a in all {
            assert!(!a.contains("<script") && !a.contains("onclick='"), "{a}");
            assert_eq!(a.matches('<').count(), a.matches('>').count());
        }
    }

    #[test]
    fn axes_have_round_numbers() {
        assert_eq!(ticks(9.3), [0.0, 2.5, 5.0, 7.5, 10.0]);
        assert_eq!(ticks(200.0), [0.0, 50.0, 100.0, 150.0, 200.0]);
        assert_eq!(ticks(0.0), [0.0, 1.0]);
        assert_eq!(ticks(f64::NAN), [0.0, 1.0]);
        for max in [1e-9, 0.7, 1.0, 3.3, 99.0, 1e12, 7.77e7] {
            let t = ticks(max);
            assert!(t.len() >= 4 && t.len() <= 7 && t[t.len() - 1] >= max * 0.999, "{max}: {t:?}");
        }
        assert_eq!(on_axis(25_000_000.0, 3e7), "25M");
        assert_eq!(
            (on_axis(2000.0, 8000.0), on_axis(0.5, 1.0), on_axis(0.0, 1e9)),
            ("2,000".into(), "0.5".into(), "0".into())
        );
    }

    #[test]
    fn a_gap_in_a_line_stays_a_gap() {
        let steps: Vec<String> = (1..=5).map(|m| format!("2026-0{m}")).collect();
        let l = Line { name: "a".into(), points: vec![Some(1.0), Some(2.0), None, Some(3.0), None] };
        let s = lines("t", &steps, &[l], None, &|v| v.to_string());
        let path = s.split("line\" d=\"").nth(1).unwrap().split('"').next().unwrap();
        assert_eq!((path.matches('M').count(), path.matches('L').count()), (2, 1), "{path}");
        assert_eq!(s.matches("<circle").count(), 1, "one month between two gaps, which is also the last");
        assert!(s.contains("not known"), "the gap is named");
    }

    #[test]
    fn numbers_in_base64() {
        for (plain, coded) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE=")]
        {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert!(policy().contains("script-src 'sha256-") && !SCRIPT.contains("innerHTML"));
    }
}
