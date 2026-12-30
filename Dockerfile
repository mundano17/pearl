FROM rust:1-trixie AS build
WORKDIR /app
COPY . .
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN useradd --system pearl && mkdir /data && chown pearl /data
COPY --from=build /app/target/release/pearl /usr/local/bin/pearl
USER pearl
CMD ["pearl"]
