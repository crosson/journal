# From the repo folder: docker build -f crates/web/Dockerfile -t journal-web .
FROM rust:1.100-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p journal-web

FROM debian:trixie-slim
RUN useradd --uid 10001 --no-create-home journal && install -d -o journal -m 700 /data
COPY --from=build /src/target/release/journal-web /usr/local/bin/journal-web
USER journal
VOLUME /data
ENV JOURNAL_WEB_DATA=/data JOURNAL_WEB_ADDRESS=0.0.0.0
EXPOSE 8080
CMD ["journal-web"]
