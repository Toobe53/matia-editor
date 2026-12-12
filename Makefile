PYTHON ?= python3
# Matia 常用动作（make 目标只是别名，真正逻辑在 scripts/ 与 tools/）
.PHONY: help gates test sample boot docs clean

help:
	@echo "make boot    新机器一键到绿（scripts/bootstrap.sh）"
	@echo "make gates   G1+G2+G2b+G4+G5"
	@echo "make test    只跑测试"
	@echo "make sample  出样张（PDF+SVG+HTML+首页 PNG）"
	@echo "make docs    重新生成所有 docx"

gates:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	bash tools/check-code-rules.sh
	cargo test --workspace
	bash tools/check-verify-list.sh

test:
	cargo test --workspace

sample:
	bash scripts/sample.sh

boot:
	bash scripts/bootstrap.sh

docs:
	@for f in "Matia-产品需求文档-v2.0" "Matia-产品开发文档-v1.1" "Matia-开发手册-入门篇" "Matia-开发手册-日常篇" "Matia-架构图" "Matia-开发规范" "Matia-ADR-合集" "Matia-稳健性审查报告"; do \
	  [ -f "$$f.md" ] && $(PYTHON) scripts/md_to_docx.py "$$f.md" "$$f.docx" >/dev/null || true; \
	done

clean:
	cargo clean
	rm -rf out
