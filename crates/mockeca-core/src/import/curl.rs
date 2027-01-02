//! A `curl` command. It becomes an endpoint that answers 200 with nothing: of the request,
//! only method, host and path are kept.

use super::{Found, ImportError, address};
use crate::{mask::Mask, project::Mock};

/// Options that take a value, which is not used here.
const SKIPPED_WITH_VALUE: [&str; 24] = [
    "-o",
    "--output",
    "-A",
    "--user-agent",
    "-e",
    "--referer",
    "-m",
    "--max-time",
    "--connect-timeout",
    "--retry",
    "-x",
    "--proxy",
    "--resolve",
    "--cacert",
    "--capath",
    "--cert",
    "-E",
    "--key",
    "-w",
    "--write-out",
    "-c",
    "--cookie-jar",
    "--max-redirs",
    "-K",
];

pub(super) fn read(text: &str, mask: &Mask) -> Result<Found, ImportError> {
    let mut words = words(text).ok_or(ImportError::NotCurl)?.into_iter();
    // A prompt is often copied with the command.
    let first = words.find(|word| word != "$");
    if !first.is_some_and(|word| word == "curl" || word.ends_with("/curl")) {
        return Err(ImportError::NotCurl);
    }

    let mut command = Command::default();
    while let Some(word) = words.next() {
        command.take(&word, &mut words);
    }
    command.found(mask)
}

#[derive(Default)]
struct Command {
    method: Option<String>,
    url: Option<String>,
    headers: Vec<String>,
    data: bool,
    /// The data goes in the address.
    get: bool,
    head: bool,
    /// A user or a cookie given by its own option.
    user: bool,
    cookie: bool,
}

impl Command {
    fn take(&mut self, word: &str, rest: &mut impl Iterator<Item = String>) {
        // `--request=POST`, `-XPOST` and `-H'name: value'` carry their value.
        let (option, attached) = split(word);
        let mut value = || attached.clone().or_else(|| rest.next());
        match option.as_str() {
            "-X" | "--request" => self.method = value(),
            "-H" | "--header" => self.headers.extend(value()),
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii"
            | "--data-urlencode" | "--json" | "-F" | "--form" | "-T" | "--upload-file" => {
                self.data = true;
                value();
            }
            "-G" | "--get" => self.get = true,
            "-I" | "--head" => self.head = true,
            "-u" | "--user" => {
                self.user = true;
                value();
            }
            "-b" | "--cookie" => {
                self.cookie = true;
                value();
            }
            "--url" => self.url = value(),
            option if SKIPPED_WITH_VALUE.contains(&option) => {
                value();
            }
            option if option.starts_with('-') => {}
            _ => {
                self.url.get_or_insert_with(|| word.to_owned());
            }
        }
    }

    fn method(&self) -> String {
        if let Some(method) = &self.method {
            method.to_ascii_uppercase()
        } else if self.head {
            "HEAD".to_owned()
        } else if self.data && !self.get {
            "POST".to_owned()
        } else {
            "GET".to_owned()
        }
    }

    fn found(self, mask: &Mask) -> Result<Found, ImportError> {
        let url = self.url.as_deref().ok_or(ImportError::Nothing)?;
        let url = if url.contains("://") {
            url.to_owned()
        } else {
            format!("https://{url}")
        };
        let (host, path) = address(&url).ok_or(ImportError::Nothing)?;

        let mut found = Found {
            requests: 1,
            ..Found::default()
        };
        for header in &self.headers {
            let name = header.split(':').next().unwrap_or_default().trim();
            if mask.hides(name) {
                found.secret(name);
            }
        }
        if self.user {
            found.secret("authorization");
        }
        if self.cookie {
            found.secret("cookie");
        }
        // Secrets of the query, which is left out with it.
        let query = url.split_once('?').map_or("", |(_, query)| query);
        for pair in query.split('&') {
            let name = pair.split('=').next().unwrap_or_default();
            if mask.hides(name) {
                found.secret(name);
            }
        }

        let method = self.method();
        let (headers, has_body) = (self.headers.len(), self.data && !self.get);
        let item = found.item(&method, &host, &path);
        item.headers = headers;
        item.has_body = has_body;
        item.responses.push(Mock {
            id: String::new(),
            name: "200".to_owned(),
            status: Some(200),
            delay_ms: 0,
            headers: Vec::new(),
            body: None,
            failure: None,
        });
        Ok(found)
    }
}

/// An option and the value written with it, if any.
fn split(word: &str) -> (String, Option<String>) {
    if let Some((option, value)) = word.split_once('=')
        && option.starts_with("--")
    {
        return (option.to_owned(), Some(value.to_owned()));
    }
    let short = word.len() > 2 && word.starts_with('-') && !word.starts_with("--");
    match word.char_indices().nth(2) {
        Some((place, _)) if short && "XHdubFoAemxwcEKT".contains(&word[1..2]) => {
            (word[..place].to_owned(), Some(word[place..].to_owned()))
        }
        _ => (word.to_owned(), None),
    }
}

/// The words of a command as a shell takes them. `None` when a quote is left open.
fn words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => words.extend(word.take()),
            '\\' => match chars.next()? {
                // A line that goes on.
                '\n' => {}
                '\r' => {
                    chars.next_if_eq(&'\n');
                }
                escaped => word.get_or_insert_default().push(escaped),
            },
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            '\n' => {}
                            c @ ('"' | '\\' | '$' | '`') => word.push(c),
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            // The quoting that browsers use for text with quotes or new lines.
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        '\\' => word.push(match chars.next()? {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            c => c,
                        }),
                        c => word.push(c),
                    }
                }
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = include_str!("../../../../fixtures/import/request.curl");

    #[test]
    fn a_command_is_an_endpoint_that_answers_200_and_its_secrets_are_left_out() {
        let found = read(COMMAND, &Mask::default()).unwrap();

        let item = &found.items[0];
        assert_eq!(
            (item.method.as_str(), item.host.as_str(), item.path.as_str()),
            ("POST", "api.example.com", "/v1/reviews")
        );
        assert_eq!((item.headers, item.has_body), (2, true));
        assert_eq!(item.responses[0].status, Some(200));
        assert_eq!((found.tokens, found.cookies), (2, 1));
        assert!(!format!("{found:?}").contains("secret-"));
    }

    #[test]
    fn the_method_follows_the_options() {
        let method = |command: &str| {
            let found = read(command, &Mask::default()).unwrap();
            found.items[0].method.clone()
        };

        assert_eq!(method("curl https://example.com/a"), "GET");
        assert_eq!(method("$ curl -I https://example.com/a"), "HEAD");
        assert_eq!(method("curl -XPUT https://example.com/a"), "PUT");
        assert_eq!(
            method("curl --request=patch https://example.com/a"),
            "PATCH"
        );
        assert_eq!(method("curl -d a=1 https://example.com/a"), "POST");
        assert_eq!(method("curl -G -d a=1 https://example.com/a"), "GET");
        assert_eq!(
            method("curl -s -o out.txt --url example.com/a -d$'it\\'s\\n'"),
            "POST"
        );
    }

    #[test]
    fn what_is_not_a_command_with_an_address_is_refused() {
        let error = |command: &str| read(command, &Mask::default()).unwrap_err();

        assert_eq!(error("wget https://example.com"), ImportError::NotCurl);
        assert_eq!(error("curl 'https://example.com"), ImportError::NotCurl);
        assert_eq!(error("curl -s"), ImportError::Nothing);
        assert_eq!(error("curl ftp://example.com/a"), ImportError::Nothing);
    }
}
