FROM rust:1.95-bookworm AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY apps/ apps/
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --locked --release -p l2-build

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=build /build/target/release/l2-build /usr/local/bin/l2-build
USER 1000:1000
ENV L2_PRODUCTION_BIND=0.0.0.0
EXPOSE 8032
ENTRYPOINT ["l2-build"]
CMD ["serve","/data/state","/data/trust/public.der"]
