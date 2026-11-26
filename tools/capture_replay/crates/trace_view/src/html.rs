//! Self-contained static HTML viewer.

use std::collections::HashMap;
use std::fmt::Write;

use wave_interp::trace::{RegFile, Record};

use crate::json::{html_escape, opt_num_into, opt_str_into, str_into};
use crate::{Difference, Trace, first_difference};

pub const DEFAULT_MAX_RECORDS: usize = 200_000;

const CSS: &str = include_str!("view.css");
const JS: &str = include_str!("view.js");

#[derive(Clone, Debug)]
pub struct HtmlOptions {
    /// Only the first `max_records` records (global order) of each trace are embedded; the
    /// first difference is still computed on the full traces.
    pub max_records: usize,
}

impl Default for HtmlOptions {
    fn default() -> Self {
        HtmlOptions { max_records: DEFAULT_MAX_RECORDS }
    }
}

/// Deduplicated VGPR lane arrays: an entry is either one number (all 64 lanes equal) or an
/// array of 64 numbers.
#[derive(Default)]
struct Pool<'a> {
    index: HashMap<&'a [u32], usize>,
    json: String,
    len: usize,
}

impl<'a> Pool<'a> {
    fn add(&mut self, v: &'a [u32]) -> usize {
        if let Some(&i) = self.index.get(v) {
            return i;
        }
        let i = self.len;
        self.len += 1;
        if i > 0 {
            self.json.push(',');
        }
        if !v.is_empty() && v.iter().all(|&x| x == v[0]) {
            let _ = write!(self.json, "{}", v[0]);
        } else {
            self.json.push('[');
            for (k, x) in v.iter().enumerate() {
                if k > 0 {
                    self.json.push(',');
                }
                let _ = write!(self.json, "{x}");
            }
            self.json.push(']');
        }
        self.index.insert(v, i);
        i
    }
}

fn trace_json<'a>(out: &mut String, label: &str, t: &'a Trace, max: usize, pool: &mut Pool<'a>) {
    let (h, recs) = t;
    let shown = recs.len().min(max);
    out.push_str("{\"label\":");
    str_into(out, label);
    out.push_str(",\"name\":");
    str_into(out, &h.name);
    let _ = write!(out, ",\"waveSize\":{},\"total\":{},\"shown\":{},\"listing\":[", h.wave_size, recs.len(), shown);
    for (i, (pc, text)) in h.listing.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{pc},");
        str_into(out, text);
        out.push(']');
    }
    out.push_str("],\"streams\":[");
    let mut streams: HashMap<([u32; 3], u32), usize> = HashMap::new();
    let mut recs_json = String::with_capacity(shown * 64);
    for (i, r) in recs[..shown].iter().enumerate() {
        let n = streams.len();
        let s = *streams.entry((r.group, r.wave)).or_insert_with(|| {
            if n > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{},{},{}]", r.group[0], r.group[1], r.group[2], r.wave);
            n
        });
        if i > 0 {
            recs_json.push(',');
        }
        record_json(&mut recs_json, s, r, pool);
    }
    out.push_str("],\"recs\":[");
    out.push_str(&recs_json);
    out.push_str("]}");
}

fn record_json<'a>(o: &mut String, stream: usize, r: &'a Record, pool: &mut Pool<'a>) {
    let _ = write!(o, "[{},{},{},{},{},[", stream, r.pc, r.visit, r.exec as u32, (r.exec >> 32) as u32);
    for (k, w) in r.writes.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let v = if w.file == RegFile::Vgpr { pool.add(&w.values) } else { w.values.first().copied().unwrap_or(0) as usize };
        let _ = write!(o, "[{},{},{}]", w.file as u8, w.index, v);
    }
    o.push_str("],[");
    for (k, m) in r.mem.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(o, "[{},{},{},{},\"{:x}\",\"{:x}\"]", m.op as u8, m.space as u8, m.lane, m.size, m.addr, m.value);
    }
    o.push_str("]]");
}

fn diff_json(o: &mut String, d: &Difference, max: usize) {
    o.push_str("{\"tag\":");
    str_into(o, d.kind.tag());
    o.push_str(",\"kind\":");
    str_into(o, &d.kind.describe());
    o.push_str(",\"text\":");
    str_into(o, &d.to_string());
    let g = d.group;
    let _ = write!(o, ",\"group\":[{},{},{}],\"wave\":{},\"pc\":{},\"visit\":{},\"step\":{},\"lane\":", g[0], g[1], g[2], d.wave, d.pc, d.visit, d.step);
    opt_num_into(o, d.lane);
    o.push_str(",\"reg\":");
    opt_str_into(o, d.register.as_deref());
    o.push_str(",\"va\":");
    opt_str_into(o, d.value_a.map(|v| d.format_value(Some(v))).as_deref());
    o.push_str(",\"vb\":");
    opt_str_into(o, d.value_b.map(|v| d.format_value(Some(v))).as_deref());
    let truncated = d.index_a.is_some_and(|i| i >= max) || d.index_b.is_some_and(|i| i >= max);
    o.push_str(",\"ia\":");
    opt_num_into(o, d.index_a.filter(|&i| i < max));
    o.push_str(",\"ib\":");
    opt_num_into(o, d.index_b.filter(|&i| i < max));
    let _ = write!(o, ",\"truncated\":{truncated}}}");
}

/// Render one self-contained HTML document (inline CSS, JS and JSON data; no external
/// resources) for trace `a`, optionally compared against trace `b`.
pub fn render_html(a: &Trace, b: Option<&Trace>, opts: &HtmlOptions) -> String {
    let max = opts.max_records;
    let mut pool = Pool::default();
    let mut data = String::new();
    let _ = write!(data, "{{\"v\":1,\"maxRecords\":{max},\"traces\":[");
    trace_json(&mut data, "A", a, max, &mut pool);
    if let Some(b) = b {
        data.push(',');
        trace_json(&mut data, "B", b, max, &mut pool);
    }
    data.push_str("],\"pool\":[");
    data.push_str(&pool.json);
    data.push_str("],\"programDiffers\":");
    data.push_str(if b.is_some_and(|b| crate::program_differs(a, b)) { "true" } else { "false" });
    data.push_str(",\"diff\":");
    match b.and_then(|b| first_difference(a, b)) {
        Some(d) => diff_json(&mut data, &d, max),
        None => data.push_str("null"),
    }
    data.push('}');

    let title = match b {
        Some(b) => format!("trace view: {} vs {}", a.0.name, b.0.name),
        None => format!("trace view: {}", a.0.name),
    };
    let mut html = String::with_capacity(data.len() + CSS.len() + JS.len() + 4096);
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>");
    html.push_str(&html_escape(&title));
    html.push_str("</title>\n<style>\n");
    html.push_str(CSS);
    html.push_str("</style>\n</head>\n<body>\n");
    html.push_str(BODY);
    html.push_str("<script type=\"application/json\" id=\"trace-data\">");
    html.push_str(&data);
    html.push_str("</script>\n<script>\n");
    html.push_str(JS);
    html.push_str("</script>\n</body>\n</html>\n");
    html
}

const BODY: &str = r#"<header>
<h1 id="title">trace view</h1>
<div id="summary"></div>
<div id="notes"></div>
<div id="banner" hidden></div>
</header>
<div id="controls">
<label id="trace-pick-wrap" hidden>trace <select id="trace-pick"></select></label>
<label>group/wave <select id="wave-pick"></select></label>
<button id="b-first" title="first record of wave (Home)">&#x23EE;</button>
<button id="b-prev-visit" title="previous visit of this pc (Up / k)">&#x2191; visit</button>
<button id="b-prev" title="previous instruction (Left / h)">&#x2190; instr</button>
<button id="b-next" title="next instruction (Right / l)">instr &#x2192;</button>
<button id="b-next-visit" title="next visit of this pc (Down / j)">visit &#x2193;</button>
<button id="b-last" title="last record of wave (End)">&#x23ED;</button>
<button id="b-diff" title="first difference (d)" hidden>first difference</button>
<span id="msg"></span>
<label>record # <input id="goto" type="number" min="0" step="1"></label>
<span class="sep"></span>
<label>format <select id="fmt">
<option value="hex">hex</option><option value="u">unsigned</option><option value="s">signed</option><option value="f">f32</option>
</select></label>
<label>register <input id="reg" list="reg-names" size="9" placeholder="v0, s4, vcc_lo"></label>
<datalist id="reg-names"></datalist>
<label title="select the first register written by each record when stepping"><input id="follow" type="checkbox" checked> follow writes</label>
</div>
<main>
<section id="listing-pane"><h2>disassembly <span class="hint">(count = executions in selected wave; click to jump to first visit)</span></h2><div id="listing"></div></section>
<section id="detail">
<div id="rec-info"></div>
<h2>register writes</h2><div id="writes"></div>
<h2 id="grid-title">register</h2><div id="grid"></div>
<h2>memory accesses</h2><div id="mem"></div>
</section>
</main>
<footer>Keys: Left/Right or h/l = previous/next instruction in wave; Up/Down or k/j = previous/next visit of the same pc; Home/End = first/last record of wave; d = first difference; t = switch trace; f = cycle value format.</footer>
"#;
