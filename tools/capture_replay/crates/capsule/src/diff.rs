//! Byte-range comparison helpers.

/// Half-open ranges `[start, end)` where `a` and `b` differ. A length mismatch counts as a
/// difference over the tail.
pub fn byte_ranges(a: &[u8], b: &[u8]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    let n = a.len().min(b.len());
    let mut i = 0;
    while i < n {
        if a[i] != b[i] {
            let s = i;
            while i < n && a[i] != b[i] {
                i += 1;
            }
            out.push((s as u64, i as u64));
        } else {
            i += 1;
        }
    }
    if a.len() != b.len() {
        let e = a.len().max(b.len()) as u64;
        match out.last_mut() {
            Some(l) if l.1 == n as u64 => l.1 = e,
            _ => out.push((n as u64, e)),
        }
    }
    out
}

/// Format ranges as `[0x10, 0x14) ...` with an added base, truncated after `max` entries.
pub fn fmt_ranges(r: &[(u64, u64)], base: u64, max: usize) -> String {
    let mut s: Vec<String> = r.iter().take(max).map(|(a, b)| format!("[{:#x}, {:#x})", a + base, b + base)).collect();
    if r.len() > max {
        s.push(format!("... ({} more)", r.len() - max));
    }
    s.join(" ")
}

/// Total number of bytes in ranges.
pub fn total(r: &[(u64, u64)]) -> u64 {
    r.iter().map(|(a, b)| b - a).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(byte_ranges(&[1, 2, 3, 4], &[1, 0, 0, 4]), vec![(1, 3)]);
        assert_eq!(byte_ranges(&[1, 2], &[0, 2, 5]), vec![(0, 1), (2, 3)]);
        assert_eq!(byte_ranges(&[1, 2], &[1, 3, 5]), vec![(1, 3)]);
        assert!(byte_ranges(&[], &[]).is_empty());
        assert_eq!(fmt_ranges(&[(1, 3), (5, 6)], 0x100, 1), "[0x101, 0x103) ... (1 more)");
        assert_eq!(total(&[(1, 3), (5, 6)]), 3);
    }
}
