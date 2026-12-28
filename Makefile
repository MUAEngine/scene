# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Maifee Ul Asad
#
# Author: Maifee Ul Asad
#
# MUA Engine scene.

include ../build/mk/common.mk
.DEFAULT_GOAL := help

.PHONY: help
help: mua-help ## Show available targets

.PHONY: build
build: ## Debug build
	$(CARGO) build $(CARGO_PROFILE_FLAG) --all-targets

.PHONY: release
release: ## Optimized build
	$(CARGO) build --release --all-targets

.PHONY: test
test: ## Unit tests, integration tests and doctests
	$(CARGO) test --all-features

.PHONY: run
	./target/release/examples/hello $(ARGS)

.PHONY: bench
bench: ## Benchmarks
	@printf '  $(c_dim)--$(c_off)    no benchmarks in this repository yet\n'

.PHONY: fmt
fmt: ## Format
	$(CARGO) fmt --all

.PHONY: fmt-check
fmt-check: ## Check formatting
	$(CARGO) fmt --all -- --check

.PHONY: lint
lint: fmt-check check-headers check-layering ## All static checks
	$(CARGO) clippy --all-targets --all-features -- -D warnings

.PHONY: docs
docs: ## Build API documentation
	$(CARGO) doc --no-deps --all-features

.PHONY: audit
audit: scan-secrets ## Secret scan and dependency audit
	@command -v cargo-audit >/dev/null 2>&1 && $(CARGO) audit || \
	  printf '  $(c_warn)skip$(c_off)  cargo-audit not installed\n'

.PHONY: ci
ci: fmt-check lint build test audit ## The gate — run before pushing

.PHONY: clean
clean: ## Remove build outputs
	$(CARGO) clean
