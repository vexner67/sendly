.PHONY: check check-worker test build evaluate web bench load-check
check: check-worker
web:
	scripts/build_web.sh
check-worker: web
	cargo fmt --manifest-path backend/Cargo.toml --check
	cargo fmt --manifest-path frontend/Cargo.toml --check
	cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings
	cargo test --manifest-path backend/Cargo.toml
	cargo test --manifest-path frontend/Cargo.toml
	PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tests/tooling -p 'test_*.py'
test: web
	cargo test --manifest-path backend/Cargo.toml
build: web
	mkdir -p bin
	cargo build --manifest-path backend/Cargo.toml --release --locked
	cp backend/target/release/sendly bin/sendly
bench:
	cargo bench --manifest-path backend/Cargo.toml --locked
load-check: build
	mkdir -p work/optimization
	python3 scripts/load_check.py --output work/optimization/current-load.json
evaluate:
	python3 scripts/evaluate.py --output docs/performance/evaluation-$$(date +%F).md
