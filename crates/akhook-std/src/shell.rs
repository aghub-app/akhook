//! Shell scripts as simple commands, for `argv`: what a script runs,
//! word by word, as far as reading it can tell.
//!
//! It reads quotes and escapes, splits on `;`, `&&`, `||`, `|`, `&` and
//! newlines, enters subshells, `$(...)` and backticks, and the scripts of
//! `bash -c` and friends. It drops leading assignments (`FOO=1 git`),
//! redirections (`2>&1`, `> out`) and comments. It does not expand
//! variables, and does not look through wrappers such as `sudo` or `env`.

/// Every simple command in the script, as unquoted words.
pub fn simple_commands(script: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    Parser::new(script, &mut commands, 0).run();
    commands
}

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

/// How deep scripts in scripts are read.
const MAX_DEPTH: usize = 8;

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    depth: usize,
    commands: &'a mut Vec<Vec<String>>,
    /// The words of the simple command being read.
    words: Vec<String>,
    /// The word being read.
    word: Option<String>,
    /// The next word is a redirection's target.
    target: bool,
}

impl<'a> Parser<'a> {
    fn new(script: &str, commands: &'a mut Vec<Vec<String>>, depth: usize) -> Self {
        Self {
            chars: script.chars().collect(),
            at: 0,
            depth,
            commands,
            words: Vec::new(),
            word: None,
            target: false,
        }
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn run(mut self) {
        while let Some(c) = self.peek(0) {
            match c {
                ' ' | '\t' => {
                    self.end_word();
                    self.at += 1;
                }
                '\n' | ';' => {
                    self.end_command();
                    self.at += 1;
                }
                '&' if self.peek(1) == Some('>') => {
                    self.at += 1;
                    self.redirect();
                }
                '&' | '|' => {
                    self.end_command();
                    self.at += 1;
                    if matches!(self.peek(0), Some('&' | '|')) {
                        self.at += 1;
                    }
                }
                '(' | ')' => {
                    self.end_command();
                    self.at += 1;
                }
                '<' | '>' => self.redirect(),
                '#' if self.word.is_none() => {
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                '\'' => {
                    self.at += 1;
                    let text = self.until(|c| c == '\'');
                    self.push(&text);
                }
                '"' => {
                    self.at += 1;
                    self.double_quoted();
                }
                '\\' => {
                    self.at += 1;
                    match self.peek(0) {
                        Some('\n') => self.at += 1,
                        Some(c) => {
                            self.push(&c.to_string());
                            self.at += 1;
                        }
                        None => {}
                    }
                }
                '$' if self.peek(1) == Some('(') => self.substitution(),
                '`' => self.backticks(),
                c => {
                    self.push(&c.to_string());
                    self.at += 1;
                }
            }
        }
        self.end_command();
    }

    fn push(&mut self, text: &str) {
        self.word.get_or_insert_default().push_str(text);
    }

    /// The text up to the first `end`, which is passed over.
    fn until(&mut self, end: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            self.at += 1;
            if end(c) {
                break;
            }
            text.push(c);
        }
        text
    }

    fn double_quoted(&mut self) {
        // An empty pair is still a word.
        self.push("");
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.at += 1;
                    return;
                }
                '\\' if matches!(self.peek(1), Some('"' | '\\' | '$' | '`')) => {
                    let escaped = self.peek(1).unwrap_or_default();
                    self.push(&escaped.to_string());
                    self.at += 2;
                }
                '$' if self.peek(1) == Some('(') => self.substitution(),
                '`' => self.backticks(),
                c => {
                    self.push(&c.to_string());
                    self.at += 1;
                }
            }
        }
    }

    /// `$(...)`: its commands are read too; the word keeps it as written.
    fn substitution(&mut self) {
        self.at += 2;
        let mut depth = 1;
        let mut inner = String::new();
        let mut quote = None;
        while let Some(c) = self.peek(0) {
            self.at += 1;
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '\'' | '"') => quote = Some(c),
                (None, '(') => depth += 1,
                (None, ')') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            inner.push(c);
        }
        self.nested(&inner);
        self.push(&format!("$({inner})"));
    }

    /// `` `...` ``: its commands are read too; the word keeps it as written.
    fn backticks(&mut self) {
        self.at += 1;
        let inner = self.until(|c| c == '`');
        self.nested(&inner);
        self.push(&format!("`{inner}`"));
    }

    fn nested(&mut self, script: &str) {
        if self.depth < MAX_DEPTH {
            Parser::new(script, self.commands, self.depth + 1).run();
        }
    }

    /// A redirection: a file descriptor before it and its target after it
    /// are no words of the command.
    fn redirect(&mut self) {
        if self
            .word
            .as_ref()
            .is_some_and(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()))
        {
            self.word = None;
        } else {
            self.end_word();
        }
        while matches!(self.peek(0), Some('<' | '>' | '&' | '|')) {
            self.at += 1;
        }
        self.target = true;
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            if self.target {
                self.target = false;
            } else {
                self.words.push(word);
            }
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        self.target = false;
        let mut words = std::mem::take(&mut self.words);
        let assignments = words.iter().take_while(|w| is_assignment(w)).count();
        words.drain(..assignments);
        if words.is_empty() {
            return;
        }
        if let Some(script) = shell_script(&words) {
            let script = script.to_owned();
            self.nested(&script);
        }
        self.commands.push(words);
    }
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The script a shell runs with `-c`: `bash -c '...'`, `sh -lc '...'`.
fn shell_script(words: &[String]) -> Option<&str> {
    let name = words[0].rsplit('/').next().unwrap_or_default();
    if !SHELLS.contains(&name) {
        return None;
    }
    let flag = words[1..]
        .iter()
        .position(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('c'))?;
    words.get(flag + 2).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::simple_commands;

    fn commands(script: &str) -> Vec<Vec<&'static str>> {
        simple_commands(script)
            .into_iter()
            .map(|words| words.into_iter().map(|w| &*w.leak()).collect())
            .collect()
    }

    #[test]
    fn lists_and_pipelines() {
        assert_eq!(
            commands("cargo test && git push -f origin main; echo done | tee log &"),
            [
                vec!["cargo", "test"],
                vec!["git", "push", "-f", "origin", "main"],
                vec!["echo", "done"],
                vec!["tee", "log"],
            ]
        );
        assert_eq!(commands("a || b\nc"), [vec!["a"], vec!["b"], vec!["c"]]);
    }

    #[test]
    fn quotes_and_escapes() {
        assert_eq!(
            commands(r#"git commit -m "fix: it's \"done\"" 'a b' c\ d"#),
            [vec![
                "git",
                "commit",
                "-m",
                r#"fix: it's "done""#,
                "a b",
                "c d"
            ]]
        );
        assert_eq!(commands(r#"echo "" x"#), [vec!["echo", "", "x"]]);
        assert_eq!(commands("echo 'a;b'"), [vec!["echo", "a;b"]]);
    }

    #[test]
    fn nested_scripts() {
        assert_eq!(
            commands("echo $(git rev-parse HEAD) `whoami`"),
            [
                vec!["git", "rev-parse", "HEAD"],
                vec!["whoami"],
                vec!["echo", "$(git rev-parse HEAD)", "`whoami`"],
            ]
        );
        assert_eq!(
            commands("(cd sub && rm -rf build)"),
            [vec!["cd", "sub"], vec!["rm", "-rf", "build"]]
        );
        assert_eq!(
            commands(r#"bash -lc "git push --force""#),
            [
                vec!["git", "push", "--force"],
                vec!["bash", "-lc", "git push --force"]
            ]
        );
    }

    #[test]
    fn assignments_redirections_and_comments_are_no_words() {
        assert_eq!(
            commands("RUST_LOG=debug FOO=1 cargo run 2>&1 > out.log # run it"),
            [vec!["cargo", "run"]]
        );
        assert_eq!(commands("cat < in &> both"), [vec!["cat"]]);
        assert_eq!(commands("FOO=1"), Vec::<Vec<&str>>::new());
    }
}
