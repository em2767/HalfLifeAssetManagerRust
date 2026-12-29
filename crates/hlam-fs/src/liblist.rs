//! `liblist.gam` reader (mirrors legacy `LiblistReader` using `Tokenizer`).

use std::collections::HashMap;
use std::path::Path;

use crate::tokenizer::Tokenizer;

/// Reads `liblist.gam` key/value pairs. Returns `None` if the file cannot be opened.
pub fn read_liblist(file_name: &Path) -> Option<HashMap<String, String>> {
    let contents = std::fs::read_to_string(file_name).ok()?;
    Some(parse_liblist(&contents))
}

pub fn parse_liblist(contents: &str) -> HashMap<String, String> {
    let mut tokenizer = Tokenizer::new(contents);
    let mut keyvalues = HashMap::new();
    while let (Some(key), Some(value)) = (tokenizer.next_token(), tokenizer.next_token()) {
        keyvalues.insert(key.to_string(), value.to_string());
    }
    keyvalues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_game_and_fallback_dir() {
        let content =
            "// liblist\n game \"Half-Life\"\nfallback_dir \"valve\"\nstartmap maps/c0a0\n";
        let map = parse_liblist(content);
        assert_eq!(map.get("game").map(String::as_str), Some("Half-Life"));
        assert_eq!(map.get("fallback_dir").map(String::as_str), Some("valve"));
        assert_eq!(map.get("startmap").map(String::as_str), Some("maps/c0a0"));
        assert!(read_liblist(Path::new("definitely/not/here/liblist.gam")).is_none());
    }
}
