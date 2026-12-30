# renovate: datasource=crate depName=cargo-chef
ARG CARGO_CHEF_VERSION=0.1.79

# On Alpine the binary links statically against musl, so it runs with no libc.
FROM rust:1.101.0-alpine@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997 AS chef
ARG CARGO_CHEF_VERSION
RUN cargo install cargo-chef --locked --version "${CARGO_CHEF_VERSION}"
WORKDIR /usr/local/src/gmail-smtp-gateway

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /usr/local/src/gmail-smtp-gateway/recipe.json recipe.json
RUN cargo chef cook --release --locked --recipe-path recipe.json
COPY . .
RUN cargo build --release --locked

FROM gcr.io/distroless/static-debian13:nonroot@sha256:8ce6dd87e9823c5b48dcfb2c8604714ccb351ce59607327bcc4957448da279b5
COPY --from=builder /usr/local/src/gmail-smtp-gateway/target/release/gmail-smtp-gateway /usr/local/bin/gmail-smtp-gateway
USER 65532:65532
EXPOSE 2525
HEALTHCHECK CMD ["/usr/local/bin/gmail-smtp-gateway", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/gmail-smtp-gateway"]
CMD ["serve"]
