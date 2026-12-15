//! Platform-neutral key names. The model writes keys however it likes
//! ("ctrl", "Control_L", "cmd", "Return", "pagedown"); this normalizes them so
//! each backend maps one small enum.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTok {
    Ctrl,
    Alt,
    Shift,
    /// Command on macOS, Super on Linux.
    Meta,
    Enter,
    Tab,
    Esc,
    Backspace,
    Delete,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
    Char(char),
}

impl KeyTok {
    pub fn is_modifier(self) -> bool {
        matches!(self, KeyTok::Ctrl | KeyTok::Alt | KeyTok::Shift | KeyTok::Meta)
    }
}

/// Parses one key name. Returns `None` for names nobody knows.
pub fn parse_key(raw: &str) -> Option<KeyTok> {
    let name = raw.trim();
    if name.chars().count() == 1 {
        let c = name.chars().next()?;
        return Some(if c == ' ' { KeyTok::Space } else { KeyTok::Char(c.to_ascii_lowercase()) });
    }
    // X11 names carry a side marker: Control_L, Shift_R.
    let lowered = name.to_ascii_lowercase();
    let unsided = lowered.strip_suffix("_l").or_else(|| lowered.strip_suffix("_r")).unwrap_or(&lowered);
    let full = lowered.replace(['_', '-', ' '], "");
    let lower = unsided.replace(['_', '-', ' '], "");
    let pick = |s: &str| -> Option<KeyTok> {
        Some(match s {
            "ctrl" | "control" | "ctl" => KeyTok::Ctrl,
            "alt" | "option" | "opt" => KeyTok::Alt,
            "shift" => KeyTok::Shift,
            "cmd" | "command" | "meta" | "super" | "win" | "windows" => KeyTok::Meta,
            "enter" | "return" | "kpenter" => KeyTok::Enter,
            "tab" => KeyTok::Tab,
            "esc" | "escape" => KeyTok::Esc,
            "backspace" => KeyTok::Backspace,
            "delete" | "del" => KeyTok::Delete,
            "space" | "spacebar" => KeyTok::Space,
            "up" | "arrowup" | "uparrow" => KeyTok::Up,
            "down" | "arrowdown" | "downarrow" => KeyTok::Down,
            "left" | "arrowleft" | "leftarrow" => KeyTok::Left,
            "right" | "arrowright" | "rightarrow" => KeyTok::Right,
            "home" => KeyTok::Home,
            "end" => KeyTok::End,
            "pageup" | "pgup" | "prior" => KeyTok::PageUp,
            "pagedown" | "pgdn" | "pgdown" | "next" => KeyTok::PageDown,
            "plus" => KeyTok::Char('+'),
            "minus" => KeyTok::Char('-'),
            "period" | "dot" => KeyTok::Char('.'),
            "comma" => KeyTok::Char(','),
            "slash" => KeyTok::Char('/'),
            _ => {
                let n = s.strip_prefix('f')?.parse::<u8>().ok()?;
                if (1..=12).contains(&n) {
                    KeyTok::F(n)
                } else {
                    return None;
                }
            }
        })
    };
    pick(&full).or_else(|| pick(&lower))
}

/// Parses a key press: a list of keys held together, each entry either one
/// key or a "ctrl+shift+t" style combination.
pub fn parse_combo(keys: &[String]) -> Result<Vec<KeyTok>, String> {
    let mut out = Vec::new();
    for entry in keys {
        let parts: Vec<&str> = if entry.chars().count() == 1 {
            vec![entry.as_str()]
        } else {
            entry.split('+').filter(|p| !p.is_empty()).collect()
        };
        if parts.is_empty() && entry.contains('+') {
            out.push(KeyTok::Char('+'));
            continue;
        }
        for part in parts {
            match parse_key(part) {
                Some(key) => out.push(key),
                // "ctrl c": some models separate keys with spaces. Tried
                // second, so "page down" stays one key.
                None => {
                    for word in part.split_whitespace() {
                        out.push(parse_key(word).ok_or_else(|| format!("unknown key {part:?}"))?);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err("no keys given".into());
    }
    Ok(out)
}

/// The xdotool name for a key.
pub fn xdotool_name(key: KeyTok) -> String {
    match key {
        KeyTok::Ctrl => "ctrl".into(),
        KeyTok::Alt => "alt".into(),
        KeyTok::Shift => "shift".into(),
        KeyTok::Meta => "super".into(),
        KeyTok::Enter => "Return".into(),
        KeyTok::Tab => "Tab".into(),
        KeyTok::Esc => "Escape".into(),
        KeyTok::Backspace => "BackSpace".into(),
        KeyTok::Delete => "Delete".into(),
        KeyTok::Space => "space".into(),
        KeyTok::Up => "Up".into(),
        KeyTok::Down => "Down".into(),
        KeyTok::Left => "Left".into(),
        KeyTok::Right => "Right".into(),
        KeyTok::Home => "Home".into(),
        KeyTok::End => "End".into(),
        KeyTok::PageUp => "Prior".into(),
        KeyTok::PageDown => "Next".into(),
        KeyTok::F(n) => format!("F{n}"),
        KeyTok::Char(c) => match c {
            '+' => "plus".into(),
            '-' => "minus".into(),
            '.' => "period".into(),
            ',' => "comma".into(),
            '/' => "slash".into(),
            '=' => "equal".into(),
            ';' => "semicolon".into(),
            '\'' => "apostrophe".into(),
            '[' => "bracketleft".into(),
            ']' => "bracketright".into(),
            '\\' => "backslash".into(),
            '`' => "grave".into(),
            c => c.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(keys: &[&str]) -> Vec<KeyTok> {
        parse_combo(&keys.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn parses_separate_and_joined_keys() {
        assert_eq!(combo(&["ctrl", "c"]), vec![KeyTok::Ctrl, KeyTok::Char('c')]);
        assert_eq!(combo(&["ctrl+shift+T"]), vec![KeyTok::Ctrl, KeyTok::Shift, KeyTok::Char('t')]);
        assert_eq!(combo(&["cmd", "space"]), vec![KeyTok::Meta, KeyTok::Space]);
    }

    #[test]
    fn space_separated_keys_split_but_two_word_names_do_not() {
        assert_eq!(combo(&["ctrl c"]), vec![KeyTok::Ctrl, KeyTok::Char('c')]);
        assert_eq!(combo(&["ctrl shift t"]), vec![KeyTok::Ctrl, KeyTok::Shift, KeyTok::Char('t')]);
        assert_eq!(combo(&["page down"]), vec![KeyTok::PageDown]);
        assert!(parse_combo(&["ctrl nonsense".to_string()]).is_err());
    }

    #[test]
    fn parses_x11_and_browser_style_names() {
        assert_eq!(combo(&["Control_L", "Return"]), vec![KeyTok::Ctrl, KeyTok::Enter]);
        assert_eq!(combo(&["ArrowDown"]), vec![KeyTok::Down]);
        assert_eq!(combo(&["Page_Down"]), vec![KeyTok::PageDown]);
        assert_eq!(combo(&["F5"]), vec![KeyTok::F(5)]);
        assert_eq!(combo(&["Delete"]), vec![KeyTok::Delete]);
        assert_eq!(combo(&["del"]), vec![KeyTok::Delete]);
    }

    #[test]
    fn single_characters_are_literal() {
        assert_eq!(combo(&["+"]), vec![KeyTok::Char('+')]);
        assert_eq!(combo(&["l"]), vec![KeyTok::Char('l')]);
        assert_eq!(combo(&["r"]), vec![KeyTok::Char('r')]);
    }

    #[test]
    fn rejects_unknown_names() {
        assert!(parse_combo(&["hyperdrive".to_string()]).is_err());
        assert!(parse_combo(&[]).is_err());
    }

    #[test]
    fn xdotool_names() {
        assert_eq!(xdotool_name(KeyTok::PageDown), "Next");
        assert_eq!(xdotool_name(KeyTok::Meta), "super");
        assert_eq!(xdotool_name(KeyTok::Char('a')), "a");
    }
}
