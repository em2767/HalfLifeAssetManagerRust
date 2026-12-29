//! Valve KeyValues (VDF) parser used for Steam `libraryfolders.vdf` and game configs.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VdfValue {
    String(String),
    Object(Vec<(String, VdfValue)>),
}

impl VdfValue {
    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        let VdfValue::Object(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::String(value) => Some(value),
            VdfValue::Object(_) => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, VdfValue)]> {
        match self {
            VdfValue::Object(entries) => Some(entries),
            VdfValue::String(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Open,
    Close,
    Text(String),
}

struct Lexer<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            let rest = &self.input[self.pos..];
            let trimmed = rest.trim_start();
            self.pos = self.input.len() - trimmed.len();
            if trimmed.starts_with("//") {
                match trimmed.find('\n') {
                    Some(index) => self.pos += index + 1,
                    None => self.pos = self.input.len(),
                }
                continue;
            }
            break;
        }
    }

    fn next(&mut self) -> Option<Token> {
        self.skip_ws_and_comments();
        let rest = &self.input[self.pos..];
        let first = rest.chars().next()?;
        if first == '{' {
            self.pos += 1;
            return Some(Token::Open);
        }
        if first == '}' {
            self.pos += 1;
            return Some(Token::Close);
        }
        if first == '"' {
            let mut out = String::new();
            let mut chars = self.input[self.pos + 1..].char_indices().peekable();
            let mut end_pos = self.input.len();
            while let Some((i, c)) = chars.next() {
                if c == '"' {
                    end_pos = self.pos + 1 + i + 1;
                    break;
                }
                if c == '\\' {
                    if let Some((_, escaped)) = chars.next() {
                        match escaped {
                            'n' => out.push('\n'),
                            't' => out.push('\t'),
                            '"' => out.push('"'),
                            '\\' => out.push('\\'),
                            other => {
                                out.push('\\');
                                out.push(other);
                            }
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            self.pos = end_pos;
            return Some(Token::Text(out));
        }
        let end = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace() || *c == '{' || *c == '}')
            .map_or(rest.len(), |(i, _)| i);
        let text = rest[..end].to_string();
        self.pos += end;
        Some(Token::Text(text))
    }
}

fn parse_object(lexer: &mut Lexer<'_>, nested: bool) -> Result<VdfValue, String> {
    let mut entries = Vec::new();
    loop {
        let Some(token) = lexer.next() else {
            if nested {
                return Err("unexpected end of VDF input".to_string());
            }
            break;
        };
        let key = match token {
            Token::Close => {
                if nested {
                    break;
                }
                return Err("unexpected '}'".to_string());
            }
            Token::Open => return Err("unexpected '{'".to_string()),
            Token::Text(text) => text,
        };
        let Some(next) = lexer.next() else {
            return Err(format!("missing value for key '{key}'"));
        };
        let value = match next {
            Token::Open => parse_object(lexer, true)?,
            Token::Text(text) => VdfValue::String(text),
            Token::Close => return Err(format!("unexpected '}}' after key '{key}'")),
        };
        entries.push((key, value));
    }
    Ok(VdfValue::Object(entries))
}

/// Parses a VDF/KeyValues document into a root object.
pub fn parse_vdf(text: &str) -> Result<VdfValue, String> {
    if text.trim().is_empty() {
        return Ok(VdfValue::Object(Vec::new()));
    }
    let mut lexer = Lexer::new(text);
    parse_object(&mut lexer, false)
}

/// Extracts Steam library paths from `libraryfolders.vdf` (new nested format and old flat format).
pub fn parse_library_folders(text: &str) -> Result<Vec<PathBuf>, String> {
    let root = parse_vdf(text)?;
    let folders = root.get("libraryfolders").unwrap_or(&root);
    let mut paths = Vec::new();
    if let Some(entries) = folders.as_object() {
        for (key, value) in entries {
            let is_numeric = !key.is_empty() && key.chars().all(|c| c.is_ascii_digit());
            if !is_numeric {
                if key.eq_ignore_ascii_case("path")
                    && let Some(path) = value.as_str()
                {
                    paths.push(PathBuf::from(path));
                }
                continue;
            }
            match value {
                VdfValue::String(path) => paths.push(PathBuf::from(path)),
                VdfValue::Object(_) => {
                    if let Some(path) = value.get("path").and_then(VdfValue::as_str) {
                        paths.push(PathBuf::from(path));
                    }
                }
            }
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_and_old_library_folders() {
        let nested = r#"
"libraryfolders"
{
    "0"
    {
        "path"        "C:\\Program Files (x86)\\Steam"
        "label"       ""
        "apps"
        {
            "228980"  "123456"
        }
    }
    "1"
    {
        "path"        "D:\\SteamLibrary"
    }
}
"#;
        let paths = parse_library_folders(nested).expect("vdf parses");
        assert_eq!(
            paths,
            vec![
                PathBuf::from("C:\\Program Files (x86)\\Steam"),
                PathBuf::from("D:\\SteamLibrary")
            ]
        );
        let old = "\"LibraryFolders\"\n{\n \"0\" \"C:/Steam\"\n \"1\" \"D:/Games\"\n}\n";
        let paths = parse_library_folders(old).expect("old vdf parses");
        assert_eq!(
            paths,
            vec![PathBuf::from("C:/Steam"), PathBuf::from("D:/Games")]
        );
        assert!(parse_vdf("\"a\" { \"b\" }").is_err());
        let parsed = parse_vdf("\"Root\" { \"Key\" \"Value\" }").expect("simple");
        assert_eq!(
            parsed
                .get("root")
                .and_then(|v| v.get("key"))
                .and_then(VdfValue::as_str),
            Some("Value")
        );
    }
}
