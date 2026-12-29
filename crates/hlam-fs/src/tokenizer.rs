//! Tokenizer ported from legacy `utility/Tokenizer.cpp` (whitespace, `//` comments, quotes).

#[derive(Clone, Debug)]
pub struct Tokenizer<'a> {
    data: &'a str,
}

impl<'a> Tokenizer<'a> {
    pub fn new(data: &'a str) -> Self {
        Self { data }
    }

    pub fn next_token(&mut self) -> Option<&'a str> {
        if self.data.is_empty() {
            return None;
        }
        loop {
            while let Some(first) = self.data.chars().next() {
                if first.is_ascii_whitespace() {
                    self.data = &self.data[first.len_utf8()..];
                } else {
                    break;
                }
            }
            if let Some(rest) = self.data.strip_prefix("//") {
                match rest.find(['\r', '\n']) {
                    Some(index) => self.data = &rest[index + 1..],
                    None => self.data = "",
                }
                if self.data.is_empty() {
                    return None;
                }
                continue;
            }
            break;
        }
        if self.data.is_empty() {
            return None;
        }
        if let Some(rest) = self.data.strip_prefix('"') {
            let end = rest.find('"').unwrap_or(rest.len());
            let token = &rest[..end];
            self.data = if end < rest.len() {
                &rest[end + 1..]
            } else {
                &rest[end..]
            };
            Some(token)
        } else {
            let end = self
                .data
                .char_indices()
                .find(|(_, c)| c.is_ascii_whitespace())
                .map_or(self.data.len(), |(i, _)| i);
            let token = &self.data[..end];
            self.data = &self.data[end..];
            Some(token)
        }
    }
}

impl<'a> Iterator for Tokenizer<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_token()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quotes_and_skips_comments() {
        let mut tokenizer = Tokenizer::new(
            "// comment line\r\ngame \"Half-Life\"\n  fallback_dir valve // trailing\n\"a b\" c",
        );
        let tokens: Vec<&str> = tokenizer.by_ref().collect();
        assert_eq!(
            tokens,
            vec!["game", "Half-Life", "fallback_dir", "valve", "a b", "c"]
        );
    }

    #[test]
    fn handles_empty_and_unterminated() {
        let mut tokenizer = Tokenizer::new("   \n\t");
        assert_eq!(tokenizer.next_token(), None);
        let mut tokenizer = Tokenizer::new("\"unterminated");
        assert_eq!(tokenizer.next_token(), Some("unterminated"));
        assert_eq!(tokenizer.next_token(), None);
    }
}
