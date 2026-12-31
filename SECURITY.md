# Security policy

## Reporting a vulnerability

Report it through GitHub's
[private vulnerability reporting](https://github.com/therealm-tech/gmail-smtp-gateway/security/advisories/new): only
you and the maintainers see the report.

Never open a public issue, pull request or discussion about a vulnerability: it would be disclosed before it is fixed.

A useful report holds:

- the version of the image or of the chart, or the commit you built from;
- the steps to reproduce;
- the impact as you see it.

## Supported versions

Fixes ship in a new release; only the latest release is supported.

## Scope

In scope: the server, its chart, the workflows of this repository and what they publish. In particular, a way to:

- send from an address outside `ALLOWED_SENDERS`, or to a recipient the client did not declare;
- hide a second message or a header in a message (SMTP smuggling, header injection);
- have what was received before the TLS handshake used after it;
- read a token, a client secret or the content of a message, in the logs or elsewhere;
- stop the server, or exhaust its memory past the documented bound, from a client the network admits;
- reach the server through the chart's NetworkPolicy without being admitted by the values.

Out of scope:

- the absence of an SMTP login: whoever reaches the server can send, [by design](ARCHITECTURE.md#design-decisions);
- a server exposed to a network its operator does not trust, or run with `ALLOW_PLAINTEXT`;
- a vulnerability in a dependency that is already public: report it upstream;
- an attack that needs an already compromised host or Google account;
- scanner output with no path to exploitation.

## What happens next

You get a first response within 14 days. The rest is handled on a best-effort basis.

1. The maintainers acknowledge the report.
2. They assess it.
3. A fix is prepared in the advisory's private fork.
4. A release ships the fix.
5. The advisory is published, with a CVE requested through GitHub when the impact warrants one, and you are credited
   unless you prefer otherwise.
