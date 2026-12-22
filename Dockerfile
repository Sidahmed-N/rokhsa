# The online demo: the screens plus the app's own Rust commands, on a server.
# Not the product: schools get the Windows installer (npm run release).
# See src-tauri/src/demo.rs and src-tauri/src/bin/demo_server.rs.

# --- the screens ------------------------------------------------------------
FROM node:22-bookworm AS screens
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY . .
# Both builds: the desktop one because the Rust crate embeds it at compile
# time (tauri::generate_context!), the demo one because it is what is served.
RUN npm run build && npm run build:demo

# --- the server -------------------------------------------------------------
FROM rust:1-bookworm AS server
# Tauri links GTK and WebKit on Linux even though the demo never opens a window.
RUN apt-get update && apt-get install -y --no-install-recommends \
      libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
      librsvg2-dev libssl-dev libxdo-dev \
    && rm -rf /var/lib/apt/lists/*
COPY --from=screens /app /app
WORKDIR /app/src-tauri
# The installer's release profile is tuned for size (LTO) and aborts on a
# panic. A server wants the opposite: a quicker build, and a panic that ends
# one request rather than every visitor's demo.
ENV CARGO_PROFILE_RELEASE_LTO=false \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
    CARGO_PROFILE_RELEASE_PANIC=unwind
RUN cargo build --release --features demo --bin demo_server --bin seed

# --- what runs --------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
      libwebkit2gtk-4.1-0 libgtk-3-0 libayatana-appindicator3-1 librsvg2-2 libxdo3 \
      ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=server /app/src-tauri/target/release/demo_server /app/src-tauri/target/release/seed /usr/local/bin/
COPY --from=screens /app/dist-demo /srv/screens
ENV ROKHSA_DIST=/srv/screens \
    ROKHSA_DEMO_WORK=/tmp/rokhsa-demo \
    PORT=8080
EXPOSE 8080
CMD ["demo_server"]
