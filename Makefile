PYTHON ?= python3
# Matia 常用动作（make 目标只是别名，真正逻辑在 scripts/ 与 tools/）
.PHONY: help gates test sample boot docs clean bench std fast-flutter run-macos app app-win

help:
	@echo "make boot    新机器一键到绿（scripts/bootstrap.sh）"
	@echo "make gates   G1+G2+G2b+G4+G5"
	@echo "make test    只跑测试"
	@echo "make sample  出样张（PDF+SVG+HTML+首页 PNG）"
	@echo "make docs    重新生成所有 docx"
	@echo "make bench   性能预算实测（G8）"
	@echo "make std     规范集自检（编号/可检查性/PR 覆盖）"
	@echo "make fast-flutter  flutter analyze + flutter test（MIG-1 起）"
	@echo "make run-macos     flutter run -d macos（MIG-1 起）"
	@echo "make app           macOS unsigned .app 打包（scripts/package-macos.sh → dist/Matia.app，H-11）"
	@echo "make app-win       Windows 本地构建（经 SSH matia-win 在真机 C 盘构建 → dist/Matia-Windows-*.zip，H-23）"

disk-check:
	@avail=$$(df -k . | tail -1 | awk '{print $$4}'); \
	 if [ "$$avail" -lt 10485760 ]; then \
	   echo "  ❌ 磁盘只剩 $$((avail/1024)) MB（低于 10 GB 阈值）——先清 target/<worker> 与 /tmp，见 docs/dev/disk-budget.md"; \
	   exit 1; \
	 fi; \
	 echo "  ✅ 磁盘 $$((avail/1024/1024)) GB 可用"

# ---------------------------------------------------------------- 门禁三档（docs/dev/ai-velocity-guide.md §2）
# fast：worker 每次改完跑（<60s）；land：integrator 合并候选前跑（<5min）；gates：每批落地一次（全 22 步）。
fast:
	@$(MAKE) -s disk-check
	cargo fmt --all --check
	bash tools/check-code-rules.sh
	cargo test --workspace --lib

fast-flutter:
	cd flutter && export FLUTTER_SWIFT_PACKAGE_MANAGER=true && flutter analyze && flutter test

run-macos:
	cd flutter && FLUTTER_SWIFT_PACKAGE_MANAGER=true flutter run -d macos

# H-11：unsigned .app（Flutter 壳 + Rust ABI + 字体/样张 + 启动器；ad-hoc 签名，不公证）
app:
	bash scripts/package-macos.sh

# H-23：Windows 本地构建（Mac 端经 SSH 在 Windows 真机 D 盘构建并回传 zip）
app-win:
	bash scripts/remote-windows-build.sh

land:
	@$(MAKE) -s fast
	cargo test --workspace
	python3 tools/check-dead-code.py
	bash tools/check-verify-list.sh
	python3 tools/check-standards.py

gates:
	@$(MAKE) -s disk-check
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	bash tools/check-code-rules.sh
	bash tools/fixtures/r1-float/run.sh
	bash tools/fixtures/r2-unwrap/run.sh
	bash tools/fixtures/r3-continuation/run.sh
	cargo test --workspace
	bash tools/check-verify-list.sh
	bash tools/fixtures/g5-cache-negative.sh
	python3 tools/check-standards.py
	python3 tools/check-dead-code.py
	bash tools/fixtures/r7-negative.sh
	bash tools/fixtures/r8-api-negative.sh
	bash tools/fixtures/pixel-diff-negative.sh
	python3 tools/check-assert-strength.py
	bash tools/check-verify-manifest.sh
	bash tools/check-known-missing.sh
	bash tools/fixtures/manifest-negative.sh
	bash tools/fixtures/g6-negative.sh
	bash tools/gate-g6-typeset.sh
	bash tools/fixtures/perf-gate-negative.sh
	bash tools/gate-perf.sh

test:
	cargo test --workspace

bench:
	./target/debug/matia-cli bench --font assets/fonts/SourceHanSerifSC-Regular.otf --size 40 --rounds 5

sample:
	bash scripts/sample.sh

boot:
	bash scripts/bootstrap.sh

docs:
	@for f in "Matia-产品需求文档-v2.0" "Matia-产品开发文档-v1.1" "Matia-开发手册-入门篇" "Matia-开发手册-日常篇" "Matia-架构图" "Matia-开发规范" "Matia-ADR-合集" "Matia-稳健性审查报告"; do \
	  [ -f "$$f.md" ] && $(PYTHON) scripts/md_to_docx.py "$$f.md" "$$f.docx" >/dev/null || true; \
	done

std:
	python3 tools/check-standards.py
	python3 tools/check-dead-code.py
	bash tools/fixtures/r7-negative.sh
	python3 tools/check-assert-strength.py
	bash tools/check-verify-manifest.sh
	bash tools/check-known-missing.sh
	bash tools/gate-g6-typeset.sh

clean:
	cargo clean
	rm -rf out
