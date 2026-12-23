# Environ development recipes. Run `just` to list recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

test-core:
    cargo nextest run -p environ-core -p environ-shells

test-services:
    cargo nextest run -p environ-services

test-live:
    REQUIRE_SHELLS=1 cargo test -p environ-shells --features live-shells

test-app:
    cargo test -p environ-app --features test-support

check:
    just fmt-check
    just clippy
    just test-core
    just test-services
    just test-app

run:
    cargo run -p environ-app

run-driver:
    cargo run -p environ-app --features driver

build-release:
    cargo build --release --locked -p environ-app

package:
    ./packaging/build-deb.sh
