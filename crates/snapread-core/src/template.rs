use crate::{Result, SnapreadError};

pub fn tokenize(template: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = template.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else if ch == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    in_token = true;
                } else if ch.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                } else if ch == '\\' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                        in_token = true;
                    }
                } else {
                    current.push(ch);
                    in_token = true;
                }
            }
        }
    }
    if quote.is_some() {
        return Err(SnapreadError::Config(format!(
            "命令模板引号未闭合: {template}"
        )));
    }
    if in_token {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return Err(SnapreadError::Config("命令模板为空".into()));
    }
    Ok(tokens)
}

pub fn expand_template(template: &str, vars: &[(&str, String)]) -> Result<Vec<String>> {
    let tokens = tokenize(template)?;
    Ok(tokens
        .into_iter()
        .map(|token| {
            let mut expanded = token;
            for (key, value) in vars {
                expanded = expanded.replace(&format!("{{{key}}}"), value);
            }
            expanded
        })
        .collect())
}

pub fn command_program(template: &str) -> Option<String> {
    tokenize(template).ok().and_then(|mut tokens| {
        if tokens.is_empty() {
            None
        } else {
            Some(tokens.remove(0))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_capture_template() {
        let vars = vec![
            ("mode", "draw".to_string()),
            ("dir", "/tmp/shots".to_string()),
            ("name", "probe.png".to_string()),
            ("out", "/tmp/shots/probe.png".to_string()),
        ];
        let args = expand_template(
            "dms screenshot {mode} --dir {dir} --filename {name} --no-notify --no-clipboard",
            &vars,
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "dms",
                "screenshot",
                "draw",
                "--dir",
                "/tmp/shots",
                "--filename",
                "probe.png",
                "--no-notify",
                "--no-clipboard"
            ]
        );
    }

    #[test]
    fn expand_external_annotate_with_quotes() {
        let vars = vec![
            ("in", "/a b/in.png".to_string()),
            ("out", "/a b/out.png".to_string()),
        ];
        let args = expand_template(
            "satty --filename \"{in}\" --output-filename '{out}' --fullscreen",
            &vars,
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "satty",
                "--filename",
                "/a b/in.png",
                "--output-filename",
                "/a b/out.png",
                "--fullscreen"
            ]
        );
    }

    #[test]
    fn placeholder_in_middle_of_token() {
        let vars = vec![("out", "/tmp/x.png".to_string())];
        let args = expand_template("cp {out} {out}.bak", &vars).unwrap();
        assert_eq!(args, vec!["cp", "/tmp/x.png", "/tmp/x.png.bak"]);
    }

    #[test]
    fn empty_or_unclosed_template_errors() {
        assert!(tokenize("   ").is_err());
        assert!(tokenize("cmd \"unclosed").is_err());
    }

    #[test]
    fn program_extraction() {
        assert_eq!(
            command_program("satty --filename {in}").as_deref(),
            Some("satty")
        );
        assert_eq!(command_program(""), None);
    }
}
