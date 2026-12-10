# 하네스 시험용 우분투 환경(가짜 엔진 시험 전용 — 진짜 Claude CLI는 넣지 않는다)
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config curl git ca-certificates rsync xz-utils file \
      libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev \
    && rm -rf /var/lib/apt/lists/*
# ubuntu:24.04 기본 사용자(uid 1000)를 치우고 lab(uid 1001)을 만든다
RUN (userdel -r ubuntu 2>/dev/null || true) && useradd -m -u 1001 -s /bin/bash lab \
    && mkdir -p /work /cargo /target && chown lab:lab /work /cargo /target
USER lab
ENV CARGO_HOME=/cargo RUSTUP_HOME=/cargo/rustup CARGO_TARGET_DIR=/target PATH=/cargo/bin:$PATH
# rust-toolchain.toml 의 채널과 같게 맞춘다(필요하면 --build-arg RUST_TOOLCHAIN=...)
ARG RUST_TOOLCHAIN=1.99.0
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain ${RUST_TOOLCHAIN} -c rustfmt -c clippy
WORKDIR /work
