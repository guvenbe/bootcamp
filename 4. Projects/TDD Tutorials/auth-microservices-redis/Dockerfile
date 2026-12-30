FROM rust:1-alpine AS builder
RUN apk add --no-cache musl-dev protoc protobuf-dev
WORKDIR /app
COPY . .
RUN cargo build --release --bin auth --bin health-check

FROM alpine:3 AS auth
COPY --from=builder /app/target/release/auth /usr/local/bin/auth
ENTRYPOINT ["/usr/local/bin/auth"]

FROM alpine:3 AS health-check
COPY --from=builder /app/target/release/health-check /usr/local/bin/health-check
ENTRYPOINT ["/usr/local/bin/health-check"]
