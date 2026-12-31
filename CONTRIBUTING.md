# Contributing

Bugs and ideas go in the [issue tracker](https://github.com/therealm-tech/gmail-smtp-gateway/issues), and
vulnerabilities through [SECURITY.md](SECURITY.md) instead. In short: run `task test` and `task lint`, open a pull
request.

## Development setup

Install [mise](https://mise.jdx.dev/getting-started.html), which installs the rest from [`mise.toml`](mise.toml), then:

```sh
mise trust
```

```sh
mise install
```

```sh
task setup
```

`task setup` installs the git hooks, and deploys the agent skills [`pollen.yaml`](pollen.yaml) declares into
`.claude/skills/` and `.agents/skills/`. Add a skill there, never in those directories, which
[pollen](https://github.com/groupbees/pollen) manages and git ignores.

`task --list` shows the other commands. See the [README](README.md#getting-started) to run the server.

## Running the tests

```sh
task test
```

One test:

```sh
cargo test refuses_a_message_before_starttls
```

They need no service and no Google account: a local server stands in for Google. `task test:chart` runs those of the
[chart](charts/gmail-smtp-gateway/tests/), which render it without a cluster. `task coverage` measures the program's,
and writes its report in `target/llvm-cov/html/`.

New behaviour comes with a test, and a fix with a regression test.

## Pre-commit hooks

`task setup` installs them. They must pass before a push, and CI runs them again.

```sh
task lint
```

```sh
pre-commit run <hook-id> --all-files
```

The list is in [`.pre-commit-config.yaml`](.pre-commit-config.yaml). Fix a finding rather than skip its hook.
`helm-docs` writes the chart's README from [`README.md.gotmpl`](charts/gmail-smtp-gateway/README.md.gotmpl) and the
comments of [`values.yaml`](charts/gmail-smtp-gateway/values.yaml): edit those, then stage the result.

## Continuous integration

| Workflow | Purpose | Reproduce locally |
| --- | --- | --- |
| [`quality.yaml`](.github/workflows/quality.yaml) | hooks and tests, required | `task lint`, `task test` |
| [`security.yaml`](.github/workflows/security.yaml) | known vulnerabilities in the lockfile, and daily in the published image; its `filesystem` job is required | `trivy fs .` |
| [`build.yaml`](.github/workflows/build.yaml) | image build and scan | `task image` |
| [`coverage.yaml`](.github/workflows/coverage.yaml) | coverage report | `task coverage` |
| [`release.yaml`](.github/workflows/release.yaml) | image published to `ghcr.io/therealm-tech` from a tag, with its provenance and its SBOM | none |
| [`chart.yaml`](.github/workflows/chart.yaml) | chart published to `ghcr.io/therealm-tech/charts` from a tag, with its provenance | `helm package charts/gmail-smtp-gateway` |
| [`scorecard.yaml`](.github/workflows/scorecard.yaml) | [OpenSSF Scorecard](https://scorecard.dev/), weekly and on every push to `main` | none |
| [`renovate.yaml`](.github/workflows/renovate.yaml) | dependency updates, with the `RENOVATE_TOKEN` secret | none |

`security` can fail with no change of yours, when a vulnerability is published.

The findings of `security` and `scorecard`, and CodeQL's, are in the repository's code scanning alerts.

[`.bestpractices.json`](.bestpractices.json) proposes the answers to the
[OpenSSF Best Practices](https://www.bestpractices.dev/en/criteria/0) badge. A change that makes one false updates it.

## Submitting a change

Subjects are short, imperative and lowercase, as in `git log --oneline`. A pull request carries one label of
[`.github/release.yaml`](.github/release.yaml), which sorts the release notes, and updates the documentation it affects.

## Releasing

From an up-to-date `main`:

```sh
task release -- app --minor
```

It bumps the version, commits, tags, and asks before pushing. Pushing the tag publishes the image. The script is the
only supported way to release.

The chart has its own version, and `chart-X.Y.Z` tags:

```sh
task release -- chart --minor
```

It deploys the latest stable release of the image, or the one `--app-version` names, so release that first.
