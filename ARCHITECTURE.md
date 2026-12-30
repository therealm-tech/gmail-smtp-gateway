# Architecture

## Overview

One process, with no state of its own. It speaks SMTP on one side and the Gmail API on the other.

```mermaid
sequenceDiagram
    participant C as SMTP client
    participant G as gmail-smtp-gateway
    participant O as Google OAuth
    participant M as Gmail API
    C->>G: STARTTLS, MAIL, RCPT, DATA
    G->>G: check the sender and the recipients
    opt no valid access token
        G->>O: refresh token
        O-->>G: access token
    end
    G->>M: messages.send
    M-->>G: message ID, or an error
    G-->>C: 250, 451 or 554
```

## Components

| Module | Responsibility |
| --- | --- |
| [`smtp`](src/smtp.rs) | connections, their limit and the shutdown; the protocol is in [`session`](src/smtp/session.rs), [`command`](src/smtp/command.rs) and [`data`](src/smtp/data.rs) |
| [`message`](src/message.rs) | what a message may say, and the envelope recipients its headers miss |
| [`gmail`](src/gmail.rs) | access tokens, and the call that sends |
| [`tls`](src/tls.rs) | the STARTTLS certificate |
| [`authorize`](src/authorize.rs) | the consent that gives the refresh token, on a person's machine |

## Design decisions

- **The answer to `DATA` is Gmail's.** With no queue, an accepted message is a sent one, nothing is lost with a pod,
  and any number of replicas can run. The client does the retrying: `451` when a new attempt can succeed, a revoked
  token included, and `554` when it cannot. A connection to Gmail that breaks after the message was taken leads to a
  second copy, which is better than none.
- **The headers must agree with the envelope.** Gmail ignores the envelope and sends to `To`, `Cc` and `Bcc`. A header
  recipient the client did not declare is refused, since it would get a message it was not meant to. A declared one
  the headers miss is added in a `Bcc`, which Gmail strips.
- **An unknown `From` is refused.** Gmail would silently replace it with the account's address.
- **There is no SMTP login.** A password would be one more secret for each client to hold, for what a NetworkPolicy
  already decides from the identity of the pod. The chart's policy admits nobody until it is told whom.
- **Credentials and certificates are read from files when they are used**, not once at startup, so a renewed one needs
  no restart. The access token is kept in memory until shortly before it expires.
- **The token belongs to a user.** A service account with domain-wide delegation would survive a password change, but
  its key could send as every user of the domain.
- **The SMTP side is written here.** It is a short list of commands. What a parser gets wrong is in
  [the invariants](#invariants-and-constraints), each covered by a test.

## Invariants and constraints

- A message ends with `<CRLF>.<CRLF>` only, and one with a bare line feed or carriage return is refused: taking one for
  a line end would let a second message hide in the first.
- Nothing received before the TLS handshake is used after it.
- An accepted recipient has no character that means something in a header, since it can be written in one.
- Memory is bounded by `MAX_CONNECTIONS` times twice `MAX_MESSAGE_SIZE`: a message is copied once, to be sent again
  with a new access token.
- No log holds a token, a client secret or the content of a message.

## Limitations

- Google revokes the refresh token when the account's password changes. Nothing is sent until it is replaced, alerts
  about it included when they go through here.
- Gmail's sending limits are those of the account, shared by every client.
- Addresses with quoted or non-ASCII parts are refused.
