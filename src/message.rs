use mail_parser::MessageParser;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum MessageError {
    #[error("the message has no readable header")]
    Unreadable,
    #[error("the message needs exactly one From header with one address")]
    AmbiguousSender,
    #[error("sender {0} is not allowed")]
    ForbiddenSender(String),
    #[error("recipient {0} is in the headers but not in the envelope")]
    UndeclaredRecipient(String),
    #[error("a Bcc header is not accepted: give the recipient in the envelope only")]
    BccHeader,
}

/// Makes `raw` safe to hand to Gmail, which ignores the envelope: it sends to
/// the header recipients, and rewrites a `From` the account does not own.
/// Envelope recipients absent from the headers are added in a `Bcc`, which
/// Gmail strips. `allowed_senders` are lowercase.
pub fn prepare(
    raw: Vec<u8>,
    recipients: &[String],
    allowed_senders: &[String],
) -> Result<Vec<u8>, MessageError> {
    let blind = {
        let message = MessageParser::default()
            .parse_headers(&raw)
            .ok_or(MessageError::Unreadable)?;
        let headers = message.headers();
        let addresses = |name: &'static str| {
            headers
                .all(name)
                .filter_map(|header| header.value().as_address())
                .flat_map(|list| list.mailboxes())
                .map(|mailbox| mailbox.address().unwrap_or_default().to_ascii_lowercase())
                .collect::<Vec<_>>()
        };

        let senders = addresses("From");
        let [sender] = senders.as_slice() else {
            return Err(MessageError::AmbiguousSender);
        };
        if headers.all("From").count() != 1 {
            return Err(MessageError::AmbiguousSender);
        }
        if !allowed_senders.contains(sender) {
            return Err(MessageError::ForbiddenSender(sender.clone()));
        }
        if headers.contains("Bcc") {
            return Err(MessageError::BccHeader);
        }

        let visible = [addresses("To"), addresses("Cc")].concat();
        let known = |address: &String| {
            recipients
                .iter()
                .any(|recipient| recipient.eq_ignore_ascii_case(address))
        };
        if let Some(address) = visible.iter().find(|address| !known(address)) {
            return Err(MessageError::UndeclaredRecipient(address.clone()));
        }
        recipients
            .iter()
            .filter(|recipient| !visible.contains(&recipient.to_ascii_lowercase()))
            .cloned()
            .collect::<Vec<_>>()
    };
    if blind.is_empty() {
        return Ok(raw);
    }
    let mut message = format!("Bcc: {}\r\n", blind.join(",\r\n ")).into_bytes();
    message.extend_from_slice(&raw);
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare_for(raw: &str, recipients: &[&str]) -> Result<String, MessageError> {
        let recipients: Vec<_> = recipients.iter().map(ToString::to_string).collect();
        prepare(raw.into(), &recipients, &["lab@example.com".into()])
            .map(|message| String::from_utf8(message).unwrap())
    }

    #[test]
    fn leaves_a_message_whose_headers_name_every_recipient_untouched() {
        let raw = "From: Lab <Lab@example.com>\r\nTo: A <a@example.org>\r\nCc: b@example.org\r\n\r\nhi\r\n";

        let result = prepare_for(raw, &["A@example.org", "b@example.org"]);

        assert_eq!(result.unwrap(), raw);
    }

    #[test]
    fn adds_the_recipients_missing_from_the_headers_as_bcc() {
        let raw = "From: lab@example.com\r\nTo: a@example.org\r\n\r\nhi\r\n";

        let result = prepare_for(raw, &["a@example.org", "b@example.org", "c@example.org"]);

        assert_eq!(
            result.unwrap(),
            format!("Bcc: b@example.org,\r\n c@example.org\r\n{raw}")
        );
    }

    #[test]
    fn refuses_a_header_recipient_missing_from_the_envelope() {
        let raw = "From: lab@example.com\r\nTo: a@example.org, b@example.org\r\n\r\nhi\r\n";

        let result = prepare_for(raw, &["a@example.org"]);

        assert_eq!(
            result,
            Err(MessageError::UndeclaredRecipient("b@example.org".into()))
        );
    }

    #[test]
    fn refuses_a_sender_that_is_not_allowed() {
        let raw = "From: ceo@example.com\r\nTo: a@example.org\r\n\r\nhi\r\n";

        let result = prepare_for(raw, &["a@example.org"]);

        assert_eq!(
            result,
            Err(MessageError::ForbiddenSender("ceo@example.com".into()))
        );
    }

    #[test]
    fn refuses_a_message_without_a_single_sender() {
        for from in [
            "",
            "From: lab@example.com, ceo@example.com\r\n",
            "From: lab@example.com\r\nFrom: ceo@example.com\r\n",
            "From: ceo\r\nFrom: lab@example.com\r\n",
        ] {
            let raw = format!("{from}To: a@example.org\r\n\r\nhi\r\n");

            let result = prepare_for(&raw, &["a@example.org"]);

            assert_eq!(result, Err(MessageError::AmbiguousSender), "{from:?}");
        }
    }

    #[test]
    fn refuses_a_bcc_header() {
        let raw = "From: lab@example.com\r\nBcc: a@example.org\r\n\r\nhi\r\n";

        let result = prepare_for(raw, &["a@example.org"]);

        assert_eq!(result, Err(MessageError::BccHeader));
    }
}
