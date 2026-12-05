use std::path::PathBuf;

// why: 只认这两个字段名，`COMMANDCODE_API_KEY` 优先。
const FIELDS: [&str; 2] = ["COMMANDCODE_API_KEY", "CC2_API_KEY"];

pub fn from_credentials() -> Option<String> {
    let path = credentials_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    read_refs(&text)
}

fn credentials_path() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("DSH_HOME") {
        return Some(PathBuf::from(home).join(".credentials.yaml"));
    }
    std::env::var("HOME")
        .ok()
        .map(|home| PathBuf::from(home).join(".dsh/.credentials.yaml"))
}

fn read_refs(text: &str) -> Option<String> {
    let refs = text.split_once("refs:")?.1;
    let mut found: [Option<String>; 2] = [None, None];
    for line in refs.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches(['"', '\'']).to_owned();
        if value.is_empty() {
            continue;
        }
        if let Some(slot) = FIELDS.iter().position(|field| *field == key) {
            found[slot] = Some(value);
        }
    }
    found.into_iter().flatten().next()
}

#[cfg(test)]
mod tests {
    use super::read_refs;

    #[test]
    fn prefers_commandcode_key() {
        let text =
            "records:\n  a:\n    b: c\nrefs:\n  CC2_API_KEY: cc2\n  COMMANDCODE_API_KEY: primary\n";
        assert_eq!(read_refs(text).as_deref(), Some("primary"));
    }

    #[test]
    fn falls_back_to_cc2() {
        let text = "refs:\n  CC2_API_KEY: cc2\n";
        assert_eq!(read_refs(text).as_deref(), Some("cc2"));
    }

    #[test]
    fn ignores_keys_outside_refs() {
        let text = "records:\n  COMMANDCODE_API_KEY: decoy\n";
        assert!(read_refs(text).is_none());
    }

    #[test]
    fn tolerates_quotes_and_blank_lines() {
        let text = "refs:\n\n  CC2_API_KEY: \"quoted\"\n";
        assert_eq!(read_refs(text).as_deref(), Some("quoted"));
    }
}
