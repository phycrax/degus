#!/bin/sh
set -ex

# Fail on warnings from rustc, clippy, rustdoc, and Cargo's own lints such as unused dependencies.
export CARGO_BUILD_WARNINGS=deny

has_target() {
  rustup target list --installed | grep -q "$1"
}
ensure_target() {
  has_target "$1" || rustup target add "$1"
}

ensure_target thumbv6m-none-eabi

has_toolchain() {
  rustup toolchain list | grep -q "^$1-"
}
ensure_toolchain() {
  # The runner's default rustup profile is `minimal`, so request components explicitly.
  # `--allow-downgrade` picks the latest nightly that actually ships them.
  has_toolchain "$1" || rustup toolchain install "$1" --profile=minimal --component=rustfmt --allow-downgrade
}

has_component() {
  rustup component list --toolchain "$1" --installed | grep -q "$2"
}
ensure_component() {
  has_component "$1" "$2" || rustup component add --toolchain "$1" "$2"
}

ensure_toolchain nightly
# The toolchain may predate the check above (cached CI, local dev), so verify separately.
ensure_component nightly rustfmt

cargo_check() {
  cargo check --all "$@"
  cargo clippy --all "$@"
}
cargo_test() {
  cargo_check --all-targets "$@"
  cargo test --all "$@"
}

cargo_test

# The crates that run on the firmware, without std.
no_std_check() {
  cargo check -p degus-codec -p degus-driver --target=thumbv6m-none-eabi "$@"
  cargo clippy -p degus-codec -p degus-driver --target=thumbv6m-none-eabi "$@"
}
no_std_check
no_std_check --all-features

# Minimum supported Rust version, keep in sync with `rust-version` in Cargo.toml.
has_toolchain 1.100 || rustup toolchain install 1.100 --profile=minimal
cargo +1.100 check --all --all-features

cargo +nightly fmt --all -- --check

# Check docs.rs build
env RUSTDOCFLAGS='--cfg=docsrs' cargo +nightly doc --all --no-deps --all-features
