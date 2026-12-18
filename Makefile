CHANT := ./target/release/chant
OUT_DIR ?= target/scripts_bin
SCRIPTS := $(wildcard scripts_bin/*.chs)

.PHONY: build-cli test check-scripts build-scripts clean-scripts bench

build-cli:
	cargo build -p chant_cli --release

test:
	cargo test

bench: build-cli
	@bash scripts/bench.sh

check-scripts: build-cli
	@for f in $(SCRIPTS); do \
		$(CHANT) check "$$f" || exit 1; \
	done

build-scripts: build-cli
	@mkdir -p "$(OUT_DIR)"
	@for f in $(SCRIPTS); do \
		base=$$(basename "$$f" .chs); \
		$(CHANT) build "$$f" --release --stats -o "$(OUT_DIR)/$$base" || exit 1; \
	done

clean-scripts:
	rm -rf "$(OUT_DIR)"
