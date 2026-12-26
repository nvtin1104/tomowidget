# Môi trường build bản Linux, dùng chung cho máy phát triển và GitHub Actions.
# Ubuntu 22.04 để tệp chạy được trên mọi distro có glibc từ 2.35.
# Font và múi giờ là để chạy test.
FROM ubuntu:22.04

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl dpkg-dev git libasound2-dev pkg-config python3 \
        fonts-noto-core tzdata \
    && rm -rf /var/lib/apt/lists/*

# Cùng phiên bản Rust với máy phát triển.
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --component clippy \
            --default-toolchain 1.100.1 \
    && chmod -R a+rwX /opt/cargo /opt/rustup

# Để ngoài thư mục mã nguồn, không lẫn với target của Windows.
ENV CARGO_TARGET_DIR=/target
WORKDIR /src
