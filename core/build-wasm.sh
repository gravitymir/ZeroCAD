#!/bin/sh
# Собрать ядро на Rust в WebAssembly и положить в web/ (сервер вшивает его
# как /zc_core.wasm). Нужна цель: rustup target add wasm32-unknown-unknown
set -e
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/zc_core.wasm ../web/zc_core.wasm
ls -l ../web/zc_core.wasm
