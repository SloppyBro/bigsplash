use wave_interp::trace::{RegFile, Record};

use crate::sample;
use crate::*;

fn find(t: &Trace, wave: u32, pc: u32, visit: u32) -> usize {
    t.1.iter().position(|r| r.wave == wave && r.pc == pc && r.visit == visit).expect("record")
}

fn rec_mut(t: &mut Trace, wave: u32, pc: u32, visit: u32) -> &mut Record {
    let i = find(t, wave, pc, visit);
    &mut t.1[i]
}

#[test]
fn sample_shape() {
    let t = sample::trace();
    assert_eq!(t.1.len(), 2 * (3 + 5 * sample::ITERATIONS as usize + 5));
    assert_eq!(t.1[find(&t, 1, 8, 3)].visit, 3);
    assert!(t.1.iter().any(|r| r.mem.iter().any(|m| m.space == wave_interp::trace::MemSpace::Lds)));
    // Waves interleave at the barrier.
    assert_eq!(t.1.iter().filter(|r| r.pc == 28).map(|r| r.wave).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn identical_traces_have_no_difference() {
    let a = sample::trace();
    assert_eq!(first_difference(&a, &a.clone()), None);
    assert!(!program_differs(&a, &a));
}

#[test]
fn wave_interleaving_does_not_matter() {
    let a = sample::trace();
    let mut b = a.clone();
    b.1.sort_by_key(|r| r.wave);
    assert_ne!(a.1, b.1);
    assert_eq!(first_difference(&a, &b), None);
}

#[test]
fn register_lane_value_mismatch() {
    let a = sample::trace();
    let mut b = a.clone();
    let r = rec_mut(&mut b, 0, 8, 2);
    assert_eq!((r.writes[0].file, r.writes[0].index), (RegFile::Vgpr, 3));
    r.writes[0].values[37] ^= 0x10;
    r.writes[0].values[40] ^= 0x10;
    let d = first_difference(&a, &b).expect("difference");
    assert_eq!(d.kind, DiffKind::RegisterValue);
    assert_eq!((d.group, d.wave, d.pc, d.visit, d.lane), ([0, 0, 0], 0, 8, 2, Some(37)));
    assert_eq!(d.register.as_deref(), Some("v3"));
    let va = 37 * 7 + 2 * 1000;
    assert_eq!((d.value_a, d.value_b), (Some(va), Some(va ^ 0x10)));
    assert_eq!(d.index_a, Some(find(&a, 0, 8, 2)));
    assert_eq!(d.step, 2 + 5 * 2);
    assert!(!d.program_differs);
    let s = d.to_string();
    assert!(s.contains("pc 0x0008 visit 2 lane 37 register v3"), "{s}");
}

#[test]
fn inactive_lanes_are_ignored() {
    let a = sample::trace();
    let mut b = a.clone();
    // Wave 1 runs with lanes 40..63 disabled.
    rec_mut(&mut b, 1, 8, 1).writes[0].values[50] = 0xdead;
    assert_eq!(first_difference(&a, &b), None);
    rec_mut(&mut b, 1, 8, 1).writes[0].values[39] = 0xdead;
    assert_eq!(first_difference(&a, &b).unwrap().lane, Some(39));
}

#[test]
fn exec_bit_mismatch() {
    let a = sample::trace();
    let mut b = a.clone();
    rec_mut(&mut b, 1, 32, 0).exec ^= 1 << 45;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!(d.kind, DiffKind::Exec);
    assert_eq!((d.wave, d.pc, d.visit, d.lane), (1, 32, 0, Some(45)));
    assert_eq!(d.register.as_deref(), Some("exec"));
}

#[test]
fn control_flow_divergence() {
    let a = sample::trace();
    let mut b = a.clone();
    // B leaves the loop one iteration early: the last branch goes to the barrier.
    rec_mut(&mut b, 0, 24, 3).pc = 28;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!(d.kind, DiffKind::ControlFlow);
    assert_eq!((d.wave, d.pc, d.visit, d.lane, d.register.clone()), (0, 24, 3, None, None));
    assert_eq!((d.value_a, d.value_b), (Some(24), Some(28)));
}

#[test]
fn early_end_either_side() {
    let a = sample::trace();
    let mut b = a.clone();
    let last = find(&b, 1, 48, 0);
    b.1.remove(last);
    let d = first_difference(&a, &b).unwrap();
    assert_eq!(d.kind, DiffKind::EarlyEnd { ended: Side::B });
    assert_eq!((d.wave, d.pc, d.visit, d.index_a, d.index_b), (1, 48, 0, Some(last), None));
    let d = first_difference(&b, &a).unwrap();
    assert_eq!(d.kind, DiffKind::EarlyEnd { ended: Side::A });
    assert_eq!((d.wave, d.pc, d.index_a, d.index_b), (1, 48, None, Some(last)));
}

#[test]
fn scalar_written_set_and_memory_mismatches() {
    let a = sample::trace();

    let mut b = a.clone();
    rec_mut(&mut b, 0, 16, 1).writes[0].values[0] = 7;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!((d.kind, d.lane, d.register.as_deref()), (DiffKind::RegisterValue, None, Some("s0")));
    assert_eq!((d.value_a, d.value_b), (Some(2), Some(7)));

    let mut b = a.clone();
    rec_mut(&mut b, 0, 40, 0).writes.pop();
    let d = first_difference(&a, &b).unwrap();
    assert_eq!((d.kind, d.register.as_deref()), (DiffKind::WrittenRegisters, Some("scc")));

    let mut b = a.clone();
    rec_mut(&mut b, 1, 12, 2).mem[5].addr += 4;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!(d.kind, DiffKind::Memory { index: 5, field: MemField::Addr });
    assert_eq!((d.wave, d.pc, d.visit, d.lane), (1, 12, 2, Some(5)));

    let mut b = a.clone();
    rec_mut(&mut b, 0, 44, 0).mem[0].value = 43;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!((d.kind, d.lane), (DiffKind::Memory { index: 0, field: MemField::Value }, None));
}

#[test]
fn program_code_difference() {
    let a = sample::trace();
    let mut b = a.clone();
    b.0.code[3] ^= 1;
    assert!(program_differs(&a, &b));
    let d = first_difference(&a, &b).unwrap();
    assert_eq!((d.kind, d.pc), (DiffKind::ProgramCode, 12));
    rec_mut(&mut b, 0, 0, 0).writes[0].values[0] = 1;
    let d = first_difference(&a, &b).unwrap();
    assert_eq!(d.kind, DiffKind::RegisterValue);
    assert!(d.program_differs);
}

// ---- HTML --------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, k: &str) -> &J {
        match self {
            J::Obj(v) => &v.iter().find(|(n, _)| n == k).unwrap_or_else(|| panic!("missing {k}")).1,
            _ => panic!("not an object"),
        }
    }
    fn arr(&self) -> &[J] {
        match self {
            J::Arr(v) => v,
            _ => panic!("not an array: {self:?}"),
        }
    }
    fn num(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            _ => panic!("not a number: {self:?}"),
        }
    }
    fn str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }
}

/// Minimal strict JSON parser used to check that the embedded data is valid.
struct P<'a> {
    b: &'a [u8],
    p: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.p < self.b.len() && b" \t\r\n".contains(&self.b[self.p]) {
            self.p += 1;
        }
    }
    fn eat(&mut self, c: u8) {
        self.ws();
        assert_eq!(self.b.get(self.p), Some(&c), "expected '{}' at {}", c as char, self.p);
        self.p += 1;
    }
    fn lit(&mut self, s: &str, v: J) -> J {
        assert!(self.b[self.p..].starts_with(s.as_bytes()), "bad literal at {}", self.p);
        self.p += s.len();
        v
    }
    fn string(&mut self) -> String {
        self.eat(b'"');
        let mut out = String::new();
        loop {
            let c = self.b[self.p];
            self.p += 1;
            match c {
                b'"' => return out,
                b'\\' => {
                    let e = self.b[self.p];
                    self.p += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' => {
                            let h = std::str::from_utf8(&self.b[self.p..self.p + 4]).unwrap();
                            out.push(char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap());
                            self.p += 4;
                        }
                        _ => panic!("bad escape"),
                    }
                }
                c if c < 0x20 => panic!("control character in string"),
                _ => {
                    let start = self.p - 1;
                    let len = match c {
                        0..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    out.push_str(std::str::from_utf8(&self.b[start..start + len]).unwrap());
                    self.p = start + len;
                }
            }
        }
    }
    fn value(&mut self) -> J {
        self.ws();
        match self.b[self.p] {
            b'n' => self.lit("null", J::Null),
            b't' => self.lit("true", J::Bool(true)),
            b'f' => self.lit("false", J::Bool(false)),
            b'"' => J::Str(self.string()),
            b'[' => {
                self.p += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b[self.p] == b']' {
                    self.p += 1;
                    return J::Arr(v);
                }
                loop {
                    v.push(self.value());
                    self.ws();
                    self.p += 1;
                    match self.b[self.p - 1] {
                        b',' => continue,
                        b']' => return J::Arr(v),
                        c => panic!("unexpected '{}' in array at {}", c as char, self.p),
                    }
                }
            }
            b'{' => {
                self.p += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b[self.p] == b'}' {
                    self.p += 1;
                    return J::Obj(v);
                }
                loop {
                    let k = self.string();
                    self.eat(b':');
                    v.push((k, self.value()));
                    self.ws();
                    self.p += 1;
                    match self.b[self.p - 1] {
                        b',' => continue,
                        b'}' => return J::Obj(v),
                        c => panic!("unexpected '{}' in object at {}", c as char, self.p),
                    }
                }
            }
            _ => {
                let s = self.p;
                while self.p < self.b.len() && b"+-0123456789.eE".contains(&self.b[self.p]) {
                    self.p += 1;
                }
                J::Num(std::str::from_utf8(&self.b[s..self.p]).unwrap().parse().expect("number"))
            }
        }
    }
}

const DATA_OPEN: &str = "<script type=\"application/json\" id=\"trace-data\">";

fn embedded_data(html: &str) -> J {
    let start = html.find(DATA_OPEN).expect("data block") + DATA_OPEN.len();
    let end = start + html[start..].find("</script>").unwrap();
    let mut p = P { b: html[start..end].as_bytes(), p: 0 };
    let v = p.value();
    p.ws();
    assert_eq!(p.p, end - start, "trailing data after JSON");
    v
}

fn inline_script(html: &str) -> &str {
    let open = "<script>\n";
    let start = html.find(open).expect("script") + open.len();
    &html[start..start + html[start..].find("</script>").unwrap()]
}

fn assert_self_contained(html: &str) {
    let lower = html.to_ascii_lowercase();
    for bad in ["http://", "https://", "<link", "src=", "@import", "url(", "//cdn", "<iframe", "<img"] {
        assert!(!lower.contains(bad), "HTML references external resource: {bad}");
    }
    assert_eq!(lower.matches("<script").count(), 2);
    assert_eq!(lower.matches("</script>").count(), 2);
}

#[test]
fn html_single_trace() {
    let a = sample::trace();
    let html = render_html(&a, None, &HtmlOptions::default());
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert_self_contained(&html);
    for (_, text) in sample::LISTING {
        assert!(html.contains(text), "listing line {text} missing");
    }
    let d = embedded_data(&html);
    let traces = d.get("traces").arr();
    assert_eq!(traces.len(), 1);
    let t = &traces[0];
    assert_eq!(t.get("name").str(), "sample_loop");
    assert_eq!(t.get("total").num() as usize, a.1.len());
    assert_eq!(t.get("shown").num() as usize, a.1.len());
    assert_eq!(t.get("recs").arr().len(), a.1.len());
    assert_eq!(t.get("listing").arr().len(), sample::LISTING.len());
    assert_eq!(t.get("streams").arr().len(), 2);
    assert_eq!(d.get("diff"), &J::Null);
    // VGPR lane arrays are pooled; v1 = 0 in every lane is stored as one number.
    let pool = d.get("pool").arr();
    assert!(pool.contains(&J::Num(0.0)));
    let full = pool.iter().filter(|p| matches!(p, J::Arr(v) if v.len() == 64)).count();
    assert!(full >= 2 * sample::ITERATIONS as usize);
    // Record layout: [stream, pc, visit, exec_lo, exec_hi, writes, mem].
    let r = &t.get("recs").arr()[find(&a, 1, 12, 3)];
    let r = r.arr();
    assert_eq!((r[1].num(), r[2].num(), r[3].num(), r[4].num()), (12.0, 3.0, u32::MAX as f64, 255.0));
    assert_eq!(r[6].arr().len(), 40);
}

#[test]
fn html_two_traces_has_difference_banner() {
    let a = sample::trace();
    let mut b = a.clone();
    b.0.name = "sample_loop_b".into();
    rec_mut(&mut b, 0, 8, 2).writes[0].values[37] ^= 1;
    let html = render_html(&a, Some(&b), &HtmlOptions::default());
    assert_self_contained(&html);
    assert!(html.contains("First difference"));
    let d = embedded_data(&html);
    assert_eq!(d.get("traces").arr().len(), 2);
    let diff = d.get("diff");
    assert_eq!(diff.get("tag").str(), "reg");
    assert_eq!(diff.get("reg").str(), "v3");
    assert_eq!(diff.get("lane").num(), 37.0);
    assert_eq!(diff.get("ia").num() as usize, find(&a, 0, 8, 2));
    assert!(diff.get("text").str().contains("register value mismatch"));
    assert_eq!(d.get("programDiffers"), &J::Bool(false));

    let html = render_html(&a, Some(&a.clone()), &HtmlOptions::default());
    assert_eq!(embedded_data(&html).get("diff"), &J::Null);
}

#[test]
fn html_truncation_and_escaping() {
    let mut a = sample::trace();
    a.0.name = "</script><script>alert(1)</script> & \"x\"".into();
    a.0.listing[0].1 = "s_mov_b32 s0, 0 // <b>&".into();
    let html = render_html(&a, Some(&a.clone()), &HtmlOptions { max_records: 10 });
    assert_self_contained(&html);
    let d = embedded_data(&html);
    let t = &d.get("traces").arr()[0];
    assert_eq!(t.get("shown").num(), 10.0);
    assert_eq!(t.get("total").num() as usize, a.1.len());
    assert_eq!(t.get("recs").arr().len(), 10);
    assert_eq!(t.get("name").str(), a.0.name);
    assert_eq!(t.get("listing").arr()[0].arr()[1].str(), a.0.listing[0].1);
    assert_eq!(d.get("maxRecords").num(), 10.0);
    assert!(inline_script(&html).contains("truncated: showing the first"));
}

/// Syntax-checks the inline script with node when it is installed (skipped otherwise).
#[test]
fn html_script_parses_with_node() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let html = render_html(&sample::trace(), Some(&sample::trace()), &HtmlOptions::default());
    let mut src = String::from("new Function(");
    crate::json::str_into(&mut src, inline_script(&html));
    src.push_str(");\n");
    let Ok(mut child) = Command::new("node").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() else {
        eprintln!("node not found; skipping");
        return;
    };
    child.stdin.take().unwrap().write_all(src.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
