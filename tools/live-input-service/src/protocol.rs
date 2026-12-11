pub const HEADER: usize = 5;
pub const MAX_TEXT: usize = 32_768;
pub const MAX_FRAME: usize = HEADER + MAX_TEXT;
const PIPE_PREFIX: &str = r"\\.\pipe\Draftr.LiveInput.Trial.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: u32,
    pub modifiers: u32,
}

impl Shortcut {
    pub const F8: Self = Self { key: 0x77, modifiers: 0 };

    fn parse(input: &str) -> Option<Self> {
        let (key, modifiers) = input.split_once(':')?;
        let key: u32 = key.parse().ok()?;
        let modifiers: u32 = modifiers.parse().ok()?;
        let function = (0x70..=0x87).contains(&key) && key != 0x7b;
        let modified = modifiers != 0
            && matches!(key, 0x08 | 0x0d | 0x20..=0x28 | 0x2d..=0x2e | 0x30..=0x39 | 0x41..=0x5a);
        if modifiers > 7 || !(function || modified) || matches!((key, modifiers), (0x73, 1) | (0x2e, 3)) {
            return None;
        }
        Some(Self { key, modifiers })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcuts {
    pub plain: Option<Shortcut>,
    pub clean: Option<Shortcut>,
}

pub fn discovery(input: &str) -> Option<(&str, Shortcuts)> {
    let mut lines = input.trim_end().lines();
    let pipe = pipe_name(lines.next()?)?;
    let Some(first) = lines.next() else {
        return Some((pipe, Shortcuts { plain: None, clean: Some(Shortcut::F8) }));
    };
    // Keep the test driver and older cleanup-only Draftr hosts working.
    if let Some(key) = Shortcut::parse(first) {
        return lines.next().is_none().then_some((pipe, Shortcuts { plain: None, clean: Some(key) }));
    }
    let mut shortcuts = Shortcuts { plain: None, clean: None };
    for line in std::iter::once(first).chain(lines) {
        let (slot, key) = line.split_once(':')?;
        let field = match slot {
            "plain" => &mut shortcuts.plain,
            "clean" => &mut shortcuts.clean,
            _ => return None,
        };
        if field.is_some() {
            return None;
        }
        *field = Some(Shortcut::parse(key)?);
    }
    (shortcuts.plain != shortcuts.clean).then_some((pipe, shortcuts))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Begin,
    BeginAtKey,
    ArmShortcut,
    Update(String),
    Finish(String),
    Cancel,
}

pub fn pipe_name(input: &str) -> Option<&str> {
    let name = input.trim();
    let token = name.strip_prefix(PIPE_PREFIX)?;
    if token.is_empty()
        || token.len() > 96
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return None;
    }
    Some(name)
}

pub fn decode(buffer: &[u8]) -> Result<Option<Command>, ()> {
    if buffer.len() < HEADER {
        return Ok(None);
    }
    let length = u32::from_le_bytes(buffer[1..HEADER].try_into().map_err(|_| ())?) as usize;
    if length > MAX_TEXT || buffer.len() > HEADER + length {
        return Err(());
    }
    if buffer.len() < HEADER + length {
        return Ok(None);
    }
    let payload = &buffer[HEADER..];
    let text = std::str::from_utf8(payload).map_err(|_| ())?;
    if text.contains('\0') {
        return Err(());
    }
    match (buffer[0], text.is_empty()) {
        (b'B', true) => Ok(Some(Command::Begin)),
        (b'K', true) => Ok(Some(Command::BeginAtKey)),
        (b'R', true) => Ok(Some(Command::ArmShortcut)),
        (b'U', _) => Ok(Some(Command::Update(text.to_owned()))),
        (b'F', _) => Ok(Some(Command::Finish(text.to_owned()))),
        (b'C', true) => Ok(Some(Command::Cancel)),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_distinguishes_both_saved_shortcuts() {
        let pipe = r"\\.\pipe\Draftr.LiveInput.Trial.sample";
        let plain = Shortcut { key: 0x25, modifiers: 2 };
        let clean = Shortcut { key: 0x28, modifiers: 2 };
        assert_eq!(
            discovery(&format!("{pipe}\nplain:37:2\nclean:40:2\n")),
            Some((pipe, Shortcuts { plain: Some(plain), clean: Some(clean) }))
        );
        assert_eq!(
            discovery(&format!("{pipe}\nplain:37:2\n")),
            Some((pipe, Shortcuts { plain: Some(plain), clean: None }))
        );
        for fields in ["plain:37:2\nclean:37:2", "plain:37:2\nplain:40:2", "other:40:2", "40:2\nplain:37:2"] {
            assert_eq!(discovery(&format!("{pipe}\n{fields}")), None, "{fields}");
        }
    }

    #[test]
    fn continuous_shortcut_arm_accepts_no_payload() {
        assert_eq!(decode(b"R\0\0\0\0"), Ok(Some(Command::ArmShortcut)));
        assert_eq!(decode(b"R\x01\0\0\0x"), Err(()));
    }

    #[test]
    fn discovery_accepts_the_saved_ctrl_down_chord_and_rejects_invalid_keys() {
        let pipe = r"\\.\pipe\Draftr.LiveInput.Trial.sample";
        assert_eq!(
            discovery(&format!("{pipe}\n40:2\n")),
            Some((pipe, Shortcuts { plain: None, clean: Some(Shortcut { key: 0x28, modifiers: 2 }) }))
        );
        assert_eq!(discovery(pipe), Some((pipe, Shortcuts { plain: None, clean: Some(Shortcut::F8) })));
        for key in ["40:8", "17:0", "123:0", "46:3", "115:1", "40:2\n17:0"] {
            assert_eq!(discovery(&format!("{pipe}\n{key}\n")), None, "{key}");
        }
    }

    #[test]
    fn preview_begin_requires_a_preserved_key_and_an_empty_frame() {
        assert_eq!(
            decode(b"K\0\0\0\0"),
            Ok(Some(Command::BeginAtKey))
        );
        assert_eq!(decode(b"K\x01\0\0\0a"), Err(()));
    }

    #[test]
    fn only_the_private_local_trial_pipe_is_accepted() {
        assert_eq!(
            pipe_name(" \\\\.\\pipe\\Draftr.LiveInput.Trial.a-2_F\r\n"),
            Some(r"\\.\pipe\Draftr.LiveInput.Trial.a-2_F")
        );
        for candidate in [
            r"\\server\pipe\Draftr.LiveInput.Trial.x",
            r"\\.\pipe\another-pipe",
            r"\\.\pipe\Draftr.LiveInput.Trial.",
            r"\\.\pipe\Draftr.LiveInput.Trial.a\b",
        ] {
            assert_eq!(pipe_name(candidate), None, "{candidate}");
        }
    }

    #[test]
    fn only_native_begin_is_accepted() {
        assert_eq!(decode(b"B\x00\x00\x00\x00"), Ok(Some(Command::Begin)));
        assert_eq!(decode(b"A\x00\x00\x00\x00"), Err(()));
        assert_eq!(decode(b"A\x01\x00\x00\x00x"), Err(()));
    }

    #[test]
    fn dead_or_partial_messages_have_distinct_outcomes() {
        assert!(matches!(decode(b"U\x02\x00\x00\x00x"), Ok(None)));
        assert!(matches!(
            decode(b"U\x02\x00\x00\x00\xc3\xa9"),
            Ok(Some(Command::Update(text))) if text == "é"
        ));
        assert!(matches!(decode(b"U\xff\xff\xff\xff"), Err(())));
        assert!(matches!(decode(b"U\x01\x00\x00\x00\xff"), Err(())));
        assert!(matches!(decode(b"B\x01\x00\x00\x00x"), Err(())));
        assert!(matches!(decode(b"B\x00\x00\x00\x00x"), Err(())));
    }
}
