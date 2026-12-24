//! Text helpers shared by the agent API surfaces.

/// Strip ANSI escape sequences from a string.
#[must_use]
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Skip escape sequence
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&nc) = chars.peek() {
                    if nc.is_ascii_alphabetic() || nc == 'm' {
                        chars.next();
                        break;
                    }
                    chars.next();
                }
            } else if chars.peek() == Some(&']') {
                // OSC sequence — skip until ST or BEL
                chars.next();
                while let Some(nc) = chars.next() {
                    if nc == '\x07' || nc == '\u{009c}' {
                        break;
                    }
                    if nc == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            } else if chars.peek().is_some_and(|&c| matches!(c, 'P' | 'X' | '^' | '_')) {
                // DCS/SOS/PM/APC string — only ST terminates it. BEL is not a
                // valid terminator for these (that xterm extension is OSC-only).
                chars.next();
                while let Some(nc) = chars.next() {
                    if nc == '\u{009c}' {
                        break;
                    }
                    if nc == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

