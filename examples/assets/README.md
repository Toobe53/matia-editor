# H-24 素材库样例

在仓库根目录运行 `cargo test -p matia-core --test assets_library`。

- `asset_library.json` 声明烧杯、水和支座，覆盖 §5 七个操作。测试为素材提供同页整数包围盒，验证合法布局和单项违规。
- `invalid_asset_library.json` 声明白名单之外的操作，加载器会拒绝它。

两份样例的 `hash` 是固定测试值。测试使用该值验证调用方预期哈希的比对。
