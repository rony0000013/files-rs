//! Zero-dependency VT100/ANSI escape stripper and rolling scrollback screen buffer.

/// A lightweight VT100-compatible line buffer for rendering PTY output inside the F4 drawer.
#[derive(Debug, Clone)]
pub struct VtScreen {
    lines: Vec<String>,
    max_lines: usize,
    state: ParseState,
    csi_buf: String,
    cr_pending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Normal,
    Escape,
    Csi,
    Osc,
    OscEsc,
}

impl VtScreen {
    pub fn new(max_lines: usize) -> Self {
        Self {
            lines: vec![String::new()],
            max_lines: max_lines.max(32),
            state: ParseState::Normal,
            csi_buf: String::new(),
            cr_pending: false,
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push(String::new());
    }

    /// Feed raw UTF-8 bytes from a PTY reader into the screen buffer.
    pub fn feed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for ch in text.chars() {
            match self.state {
                ParseState::Normal => match ch {
                    '\x1b' => self.state = ParseState::Escape,
                    '\r' => {
                        self.cr_pending = true;
                    }
                    '\n' => {
                        self.cr_pending = false;
                        self.lines.push(String::new());
                        if self.lines.len() > self.max_lines {
                            let overflow = self.lines.len() - self.max_lines;
                            self.lines.drain(0..overflow);
                        }
                    }
                    '\x08' => {
                        if let Some(last) = self.lines.last_mut() {
                            last.pop();
                        }
                    }
                    '\t' => {
                        if self.cr_pending {
                            if let Some(last) = self.lines.last_mut() {
                                last.clear();
                            }
                            self.cr_pending = false;
                        }
                        if let Some(last) = self.lines.last_mut() {
                            last.push_str("    ");
                        }
                    }
                    c if !c.is_control() => {
                        if self.cr_pending {
                            if let Some(last) = self.lines.last_mut() {
                                last.clear();
                            }
                            self.cr_pending = false;
                        }
                        if let Some(last) = self.lines.last_mut() {
                            last.push(c);
                        }
                    }
                    _ => {}
                },
                ParseState::Escape => match ch {
                    '[' => {
                        self.csi_buf.clear();
                        self.state = ParseState::Csi;
                    }
                    ']' => self.state = ParseState::Osc,
                    _ => self.state = ParseState::Normal,
                },
                ParseState::Csi => {
                    if ('\x40'..='\x7e').contains(&ch) {
                        if ch == 'J' && (self.csi_buf == "2" || self.csi_buf == "3") {
                            self.clear();
                        } else if ch == 'K'
                            && let Some(last) = self.lines.last_mut()
                        {
                            last.clear();
                        }
                        self.csi_buf.clear();
                        self.state = ParseState::Normal;
                    } else if self.csi_buf.len() < 32 {
                        self.csi_buf.push(ch);
                    }
                }
                ParseState::Osc => match ch {
                    '\x07' => self.state = ParseState::Normal,
                    '\x1b' => self.state = ParseState::OscEsc,
                    _ => {}
                },
                ParseState::OscEsc => {
                    if ch == '\\' {
                        self.state = ParseState::Normal;
                    } else {
                        self.state = ParseState::Osc;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vt_screen_strips_ansi_and_handles_newlines() {
        let mut vt = VtScreen::new(100);
        vt.feed(b"\x1b[32mhello\x1b[0m world\nline 2\r\n");
        assert_eq!(vt.lines()[0], "hello world");
        assert_eq!(vt.lines()[1], "line 2");
    }

    #[test]
    fn test_vt_screen_clear_and_scrollback_cap() {
        let mut vt = VtScreen::new(32);
        vt.feed(b"a\nb\x1b[2Jfresh");
        assert_eq!(vt.lines(), &["fresh"]);

        for i in 0..50 {
            vt.feed(format!("line-{i}\n").as_bytes());
        }
        assert_eq!(vt.lines().len(), 32);
    }
}
