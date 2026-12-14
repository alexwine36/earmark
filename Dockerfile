# syntax=docker/dockerfile:1
# Earmark: the server and the web app in one image. Build args:
#   GPU=vulkan  whisper.cpp on Vulkan (Mesa RADV); run with /dev/dri passed through
#   AVX512=ON   x86 only: AVX-512 kernels (Zen 4/5, recent Intel). The default build needs
#               only AVX2 (x86-64-v3) so it runs on any recent x86 CPU.
ARG GPU=cpu

# Vite runs on Node (its bin is `#!/usr/bin/env node`): under Bun the SPA shell's prerender
# fails to load react-dom/server. Bun installs the packages.
FROM node:24-slim AS web
COPY --from=oven/bun:1.3.11 /usr/local/bin/bun /usr/local/bin/
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/root/.bun/install/cache \
    bun install --frozen-lockfile --ignore-scripts
RUN cd apps/web && bun run build

FROM rust:1-slim-trixie AS server
ARG GPU
ARG AVX512=OFF
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends cmake g++ make libclang-dev \
    && if [ "$GPU" = vulkan ]; then apt-get install -y --no-install-recommends libvulkan-dev glslc; fi \
    && rm -rf /var/lib/apt/lists/*
# Explicit CPU flags, not GGML_NATIVE=ON, which tunes for the build machine's CPU. ggml's
# runtime dispatch (GGML_BACKEND_DL + GGML_CPU_ALL_VARIANTS) needs shared libraries, and
# whisper-rs links ggml statically. The x86 flags are ignored on arm64.
ENV GGML_NATIVE=OFF GGML_SSE42=ON GGML_AVX=ON GGML_AVX2=ON GGML_FMA=ON GGML_F16C=ON GGML_BMI2=ON \
    GGML_AVX512=${AVX512} GGML_AVX512_VBMI=${AVX512} GGML_AVX512_VNNI=${AVX512} GGML_AVX512_BF16=${AVX512}
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY crates crates
COPY apps/server apps/server
# One target cache per variant: whisper-rs-sys doesn't rebuild when GGML_* flags change.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target,id=earmark-target-${TARGETARCH}-${GPU}-${AVX512} \
    cargo build --release --locked -p server $([ "$GPU" = vulkan ] && echo --features vulkan) \
    && cp target/release/earmark-server /usr/local/bin/

FROM debian:trixie-slim
ARG GPU
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg ca-certificates curl \
    && if [ "$GPU" = vulkan ]; then apt-get install -y --no-install-recommends mesa-vulkan-drivers libvulkan1; fi \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1000 --user-group --home-dir /data earmark \
    && mkdir -p /data && chown earmark:earmark /data
COPY --from=server /usr/local/bin/earmark-server /usr/local/bin/
COPY --from=web /src/apps/web/dist/client /app/web
# Models download into the Hugging Face cache on first use; keep it on the data volume.
# HOME too: run as another user (compose `user:`), HOME would be /, which isn't writable.
ENV DATA_DIR=/data HF_HOME=/data/hf HOME=/data WEB_DIR=/app/web PORT=8080
# The image's release version (docker.yml), which /api/health reports and Settings shows.
ARG EARMARK_VERSION=dev
ENV EARMARK_VERSION=$EARMARK_VERSION
USER earmark
WORKDIR /data
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s \
    CMD curl -fsS "http://localhost:$PORT/api/health" || exit 1
CMD ["earmark-server"]
