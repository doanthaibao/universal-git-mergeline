//! Syntax highlighting for diff lines, computed in Rust and emitted as a small
//! set of token classes that the stylesheet colours.

use std::collections::HashMap;

use syntect::easy::ScopeRegionIterator;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

/// The token classes the theme knows how to colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Plain,
    Comment,
    String,
    Number,
    Constant,
    Keyword,
    Function,
    Type,
}

impl Token {
    /// The CSS class for this token; plain text carries none.
    pub fn class(self) -> &'static str {
        match self {
            Token::Plain => "",
            Token::Comment => "tk-comment",
            Token::String => "tk-string",
            Token::Number => "tk-number",
            Token::Constant => "tk-const",
            Token::Keyword => "tk-keyword",
            Token::Function => "tk-fn",
            Token::Type => "tk-type",
        }
    }
}

/// A run of one token class, ending at byte offset `end` of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub end: u32,
    pub token: Token,
}

/// Lines longer than this are shown unhighlighted: they are almost always
/// minified or generated, and parsing them costs more than it helps.
const MAX_HIGHLIGHT_LEN: usize = 2000;

/// Holds the grammars and a memo of scope classifications.
pub struct Highlighter {
    syntaxes: SyntaxSet,
    classes: HashMap<Scope, Option<Token>>,
}

impl Default for Highlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl Highlighter {
    pub fn new() -> Self {
        Self {
            syntaxes: two_face::syntax::extra_newlines(),
            classes: HashMap::new(),
        }
    }

    /// Starts highlighting one side of one file, picked by the path's extension.
    /// Returns `None` when no grammar matches, so the file renders as plain text.
    pub fn start(&self, path: &str) -> Option<FileState> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let syntax: &SyntaxReference = name
            .rsplit_once('.')
            .and_then(|(_, ext)| self.syntaxes.find_syntax_by_extension(ext))
            .or_else(|| self.syntaxes.find_syntax_by_extension(name))?;
        Some(FileState {
            parse: ParseState::new(syntax),
            stack: ScopeStack::new(),
        })
    }

    /// Highlights the next line of a file, advancing `state` past it.
    pub fn line(&mut self, state: &mut FileState, text: &str) -> Vec<Span> {
        if text.len() > MAX_HIGHLIGHT_LEN {
            return Vec::new();
        }
        // The grammars are the "newlines" set: each line must end with one.
        let mut line = String::with_capacity(text.len() + 1);
        line.push_str(text);
        line.push('\n');
        let Ok(ops) = state.parse.parse_line(&line, &self.syntaxes) else {
            return Vec::new();
        };
        let mut spans: Vec<Span> = Vec::new();
        let mut offset = 0usize;
        for (region, op) in ScopeRegionIterator::new(&ops, &line) {
            if state.stack.apply(op).is_err() {
                return Vec::new();
            }
            if region.is_empty() {
                continue;
            }
            offset += region.len();
            let end = offset.min(text.len()) as u32;
            let token = self.token_for(&state.stack);
            match spans.last_mut() {
                Some(last) if last.token == token => last.end = end,
                Some(last) if last.end == end => {}
                _ => spans.push(Span { end, token }),
            }
        }
        // A line of nothing but plain text needs no spans at all.
        if spans.iter().all(|s| s.token == Token::Plain) {
            spans.clear();
        }
        spans
    }

    /// The innermost scope the theme colours decides the token.
    fn token_for(&mut self, stack: &ScopeStack) -> Token {
        for scope in stack.as_slice().iter().rev() {
            let class = *self
                .classes
                .entry(*scope)
                .or_insert_with(|| classify(&scope.build_string()));
            if let Some(token) = class {
                return token;
            }
        }
        Token::Plain
    }
}

/// Parser state for one side (old or new) of one file.
#[derive(Clone)]
pub struct FileState {
    parse: ParseState,
    stack: ScopeStack,
}

/// Maps a TextMate scope name to a token, or `None` to defer to outer scopes.
fn classify(scope: &str) -> Option<Token> {
    const RULES: &[(&str, Token)] = &[
        ("comment", Token::Comment),
        ("string", Token::String),
        ("constant.numeric", Token::Number),
        ("constant.character.escape", Token::Constant),
        ("constant", Token::Constant),
        ("keyword.operator", Token::Plain),
        ("keyword", Token::Keyword),
        ("storage", Token::Keyword),
        ("entity.name.function", Token::Function),
        ("support.function", Token::Function),
        ("variable.function", Token::Function),
        ("entity.name.tag", Token::Keyword),
        ("entity.other.attribute-name", Token::Function),
        ("entity.name", Token::Type),
        ("support.type", Token::Type),
        ("support.class", Token::Type),
    ];
    RULES
        .iter()
        .find(|(prefix, _)| {
            scope == *prefix
                || scope
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
        .map(|(_, token)| *token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(path: &str, text: &str) -> Vec<(String, Token)> {
        let mut hl = Highlighter::new();
        let mut state = hl.start(path).expect("grammar for path");
        let spans = hl.line(&mut state, text);
        let mut start = 0usize;
        spans
            .iter()
            .map(|s| {
                let piece = text[start..s.end as usize].to_string();
                start = s.end as usize;
                (piece, s.token)
            })
            .collect()
    }

    #[test]
    fn rust_line_gets_keyword_function_and_string() {
        let got = tokens("src/main.rs", "fn greet() { let s = \"hi\"; } // done");
        let find = |needle: &str| {
            got.iter()
                .find(|(piece, _)| piece.contains(needle))
                .map(|(_, t)| *t)
        };
        assert_eq!(find("fn"), Some(Token::Keyword));
        assert_eq!(find("greet"), Some(Token::Function));
        assert_eq!(find("hi"), Some(Token::String));
        assert_eq!(find("done"), Some(Token::Comment));
    }

    #[test]
    fn spans_cover_the_line_without_the_added_newline() {
        let text = "let total = 42;";
        let mut hl = Highlighter::new();
        let mut state = hl.start("a.rs").unwrap();
        let spans = hl.line(&mut state, text);
        assert_eq!(spans.last().map(|s| s.end as usize), Some(text.len()));
    }

    #[test]
    fn state_carries_across_lines() {
        let mut hl = Highlighter::new();
        let mut state = hl.start("a.rs").unwrap();
        hl.line(&mut state, "/* open");
        let spans = hl.line(&mut state, "still a comment */");
        assert_eq!(spans.first().map(|s| s.token), Some(Token::Comment));
    }

    #[test]
    fn unknown_extension_and_long_lines_stay_plain() {
        let mut hl = Highlighter::new();
        assert!(hl.start("data.unknownext").is_none());
        let mut state = hl.start("a.rs").unwrap();
        let long = "x".repeat(MAX_HIGHLIGHT_LEN + 1);
        assert!(hl.line(&mut state, &long).is_empty());
    }

    #[test]
    fn typescript_has_a_grammar() {
        assert!(Highlighter::new().start("src/app.tsx").is_some());
    }
}
