# gmail-smtp-gateway

[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/therealm-tech/gmail-smtp-gateway/badge)](https://scorecard.dev/viewer/?uri=github.com/therealm-tech/gmail-smtp-gateway)

SMTP server that sends the messages it receives through the Gmail API, with an OAuth token that can only send.

## Description

For applications that only speak SMTP, when mail goes out through Google Workspace. Google's SMTP servers take an
app password or a full-access token, which also read the mailbox, or trust a public IP address, which every
workload behind it shares. The Gmail API has a `gmail.send` scope that does nothing but send: this server puts SMTP
in front of it.

- STARTTLS, required as soon as a certificate is set.
- A closed list of `From` addresses.
- No queue: the client gets Gmail's answer, and tries again if it wants to.

It has no login: whoever reaches it sends as you. The network decides who does.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the design and the reasoning behind it.

## Getting started

### Prerequisites

- A Google Workspace or Gmail account that owns each sender address, as its own or as a
  ["Send mail as"](https://support.google.com/mail/answer/22370) alias.
- [mise](https://mise.jdx.dev/getting-started.html), which installs the toolchain.

### Installation

```sh
git clone https://github.com/therealm-tech/gmail-smtp-gateway.git
```

```sh
cd gmail-smtp-gateway && mise trust && mise install
```

```sh
cargo install --path . --locked
```

### Credentials

1. In a project of the [Google Cloud console](https://console.cloud.google.com/), enable the **Gmail API**.
2. Configure the OAuth consent screen with the **Internal** audience. With an *External* app in testing, the refresh
   token expires after 7 days.
3. Create an OAuth client of type **Desktop app**. Keep its ID, and save its secret in a file.
4. Get the refresh token, which goes to the standard output, so pipe it to a secret store:

   ```sh
   gmail-smtp-gateway authorize --google-client-id <client-id> --google-client-secret-file <file> > <refresh-token-file>
   ```

**Changing the account's password revokes the token.** Run `authorize` again and replace the file: a running server
picks it up at the next message.

### Configuration

`gmail-smtp-gateway serve --help` has the matching flags.

| Variable | Required | Default | Description |
| --- | --- | --- | --- |
| `GOOGLE_CLIENT_ID` | yes | | ID of the OAuth client |
| `GOOGLE_CLIENT_SECRET_FILE` | yes | | File holding the secret of the OAuth client |
| `GOOGLE_REFRESH_TOKEN_FILE` | yes | | File holding the refresh token |
| `ALLOWED_SENDERS` | yes | | Addresses a message may have in its `From` header, comma-separated |
| `TLS_CERT_FILE`, `TLS_KEY_FILE` | unless `ALLOW_PLAINTEXT` | | PEM certificate chain and key for STARTTLS |
| `ALLOW_PLAINTEXT` | no | `false` | Serve without a certificate |
| `BIND_ADDR` | no | `0.0.0.0:2525` | Address the server listens on |
| `MAX_MESSAGE_SIZE` | no | `5242880` | Largest message accepted, in bytes |
| `MAX_CONNECTIONS` | no | `16` | Connections served at once; the next ones wait |
| `IDLE_TIMEOUT` | no | `60` | How long a client may stay silent, in seconds |
| `SHUTDOWN_TIMEOUT` | no | `25` | How long a shutdown waits for the messages being sent, in seconds |
| `CA_CERTS_FILE` | no | | PEM bundle of authorities to trust on top of the system's |
| `LOG_FILTER` | no | `info` | [`tracing` filter directive](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html#directives) |
| `LOG_FORMAT` | no | `text` | `text` or `json` |

### Usage

With the three `GOOGLE_*` variables set:

```sh
gmail-smtp-gateway serve --bind-addr 127.0.0.1:2525 --allow-plaintext --allowed-senders noreply@example.com
```

```sh
printf 'From: noreply@example.com\nTo: you@example.com\nSubject: Hello\n\nIt works.\n' | curl --crlf --url smtp://127.0.0.1:2525 --mail-from noreply@example.com --mail-rcpt you@example.com --upload-file -
```

### Deployment

The image is `ghcr.io/therealm-tech/gmail-smtp-gateway`, and the chart takes the values its
[README](charts/gmail-smtp-gateway/README.md) lists:

```sh
helm install gmail-smtp-gateway oci://ghcr.io/therealm-tech/charts/gmail-smtp-gateway --version 0.1.0 --values values.yaml
```

The [GitHub CLI](https://cli.github.com/) checks that this repository's CI built the image or the chart, and from which
commit:

```sh
gh attestation verify oci://ghcr.io/therealm-tech/gmail-smtp-gateway:<version> --repo therealm-tech/gmail-smtp-gateway
```

```sh
gh attestation verify oci://ghcr.io/therealm-tech/charts/gmail-smtp-gateway:<version> --repo therealm-tech/gmail-smtp-gateway
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache-2.0 — see [LICENSE](LICENSE).
