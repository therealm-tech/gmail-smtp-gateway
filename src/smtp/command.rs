#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Hello { extended: bool },
    StartTls,
    Mail { size: Option<usize> },
    Recipient(String),
    Data,
    Reset,
    Noop,
    Quit,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CommandError {
    Unknown,
    Syntax,
    UnsupportedParameter,
}

impl Command {
    pub fn parse(line: &str) -> Result<Self, CommandError> {
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        match verb.to_ascii_uppercase().as_str() {
            "EHLO" | "HELO" if rest.is_empty() => Err(CommandError::Syntax),
            "EHLO" => Ok(Self::Hello { extended: true }),
            "HELO" => Ok(Self::Hello { extended: false }),
            "MAIL" => {
                let (address, parameters) = path(rest, "FROM:")?;
                if !address.is_empty() && !is_address(address) {
                    return Err(CommandError::Syntax);
                }
                Ok(Self::Mail {
                    size: mail_size(parameters)?,
                })
            }
            "RCPT" => {
                let (address, parameters) = path(rest, "TO:")?;
                if !is_address(address) {
                    return Err(CommandError::Syntax);
                }
                if !parameters.is_empty() {
                    return Err(CommandError::UnsupportedParameter);
                }
                Ok(Self::Recipient(address.into()))
            }
            "NOOP" => Ok(Self::Noop),
            "STARTTLS" | "DATA" | "RSET" | "QUIT" if !rest.is_empty() => Err(CommandError::Syntax),
            "STARTTLS" => Ok(Self::StartTls),
            "DATA" => Ok(Self::Data),
            "RSET" => Ok(Self::Reset),
            "QUIT" => Ok(Self::Quit),
            _ => Err(CommandError::Unknown),
        }
    }
}

/// Splits `FROM:<address> parameters`.
fn path<'a>(argument: &'a str, keyword: &str) -> Result<(&'a str, &'a str), CommandError> {
    argument
        .split_at_checked(keyword.len())
        .filter(|(start, _)| start.eq_ignore_ascii_case(keyword))
        .and_then(|(_, path)| path.trim_start().strip_prefix('<'))
        .and_then(|path| path.split_once('>'))
        .map(|(address, parameters)| (address, parameters.trim()))
        .ok_or(CommandError::Syntax)
}

fn mail_size(parameters: &str) -> Result<Option<usize>, CommandError> {
    let mut size = None;
    for parameter in parameters.split_ascii_whitespace() {
        match parameter.to_ascii_uppercase().split_once('=') {
            Some(("SIZE", value)) => {
                size = Some(value.parse().map_err(|_| CommandError::Syntax)?);
            }
            Some(("BODY", "7BIT" | "8BITMIME")) => {}
            _ => return Err(CommandError::UnsupportedParameter),
        }
    }
    Ok(size)
}

/// Stricter than RFC 5321, which allows quoted local parts: an accepted
/// address can be written in a `Bcc` header as is.
fn is_address(value: &str) -> bool {
    let allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~.-".contains(&byte);
    value.split_once('@').is_some_and(|(local, domain)| {
        [local, domain]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(allowed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_commands_whatever_their_case() {
        let cases = [
            ("ehlo host", Command::Hello { extended: true }),
            ("HELO host", Command::Hello { extended: false }),
            ("mail from:<> body=8bitmime", Command::Mail { size: None }),
            (
                "MAIL FROM: <a@example.org> SIZE=12",
                Command::Mail { size: Some(12) },
            ),
            (
                "Rcpt To:<a+b@example.org>",
                Command::Recipient("a+b@example.org".into()),
            ),
            ("starttls", Command::StartTls),
            ("Data", Command::Data),
            ("NOOP whatever", Command::Noop),
        ];
        for (line, expected) in cases {
            let result = Command::parse(line);

            assert_eq!(result, Ok(expected), "{line}");
        }
    }

    #[test]
    fn refuses_a_recipient_that_could_alter_a_header() {
        for address in [
            "",
            "a",
            "@example.org",
            "a@b@example.org",
            "a@example.org,b@example.org",
            "a@example.org\rTo: b",
            "\"a b\"@example.org",
            "é@example.org",
        ] {
            let result = Command::parse(&format!("RCPT TO:<{address}>"));

            assert_eq!(result, Err(CommandError::Syntax), "{address:?}");
        }
    }

    #[test]
    fn refuses_malformed_and_unknown_commands() {
        let cases = [
            ("EHLO", CommandError::Syntax),
            ("DATA now", CommandError::Syntax),
            ("MAIL TO:<a@example.org>", CommandError::Syntax),
            ("MAIL FROM:<a@example.org> SIZE=x", CommandError::Syntax),
            (
                "MAIL FROM:<a@example.org> SMTPUTF8",
                CommandError::UnsupportedParameter,
            ),
            (
                "RCPT TO:<a@example.org> NOTIFY=NEVER",
                CommandError::UnsupportedParameter,
            ),
            ("AUTH PLAIN", CommandError::Unknown),
            ("", CommandError::Unknown),
        ];
        for (line, expected) in cases {
            let result = Command::parse(line);

            assert_eq!(result, Err(expected), "{line}");
        }
    }
}
