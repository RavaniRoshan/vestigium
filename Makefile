SHELL := /bin/bash
.DEFAULT_GOAL := help

.PHONY: help bootstrap build test demo fmt lint check package clean

help:
	@echo "Vestigium make targets"
	@echo "  make bootstrap  - fetch locked Rust dependencies (network needed once; cargo fetch --locked)"
	@echo "  make test       - run the offline test suite (cargo test --locked --offline)"
	@echo "  make demo       - create a fresh local rsync emulation demo and print the report path"
	@echo "  make check      - fmt + clippy + tests + end-to-end smoke test"
	@echo "  make package    - build the Linux x86_64 artifact and checksums under dist/"
	@echo "  make clean      - remove build/demo/package outputs created by this repo"
	@echo ""
	@echo "Prerequisites: Rust 1.85+ (cargo/rustc), git, rsync, python3 for the demo."
	@echo "Plain command equivalents are listed in README.md."

bootstrap:
	cargo fetch --locked
	@echo "Bootstrap complete: Cargo.lock dependencies are cached."
	@echo "Demo prerequisites (not installed automatically): git, rsync, python3, bash, make."

build:
	cargo build --locked --offline

test:
	cargo test --locked --offline

demo: build
	@bash scripts/demo.sh

fmt:
	cargo fmt --check

lint:
	cargo clippy --locked --offline --all-targets -- -D warnings

check: fmt lint test
	@bash scripts/e2e-smoke.sh

package:
	@bash scripts/package.sh

clean:
	rm -rf target dist demo-out
