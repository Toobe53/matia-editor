## 关联
fix #

## 改了什么（一句话）

## 改了哪个不变量

## 测试
- [ ] 新增/修改单测：
- [ ] G5 清单条目已补（docs/verify/）
- [ ] G6 差分：一致率 __%（前 __%）
- [ ] 截图（若影响版面）：B1 第 __ 页 before / after

## 质量门自检（8 道）
- [ ] G1 fmt    - [ ] G2 clippy    - [ ] G3 deny    - [ ] G4 test
- [ ] G5 清单   - [ ] G6 差分      - [ ] G7 基线    - [ ] G8 性能

## 风险
（是否引入不可回退的依赖升级 / 是否跳过某道门及原因 + ADR 链接）

## 规范集勾选（`docs/dev/standards/00-index.md`，缺一不可）

> 每条都对应一条 `[REVIEW]` 规则；族文件里的勾选文案与本段逐字一致（G2c 比对）。

- [ ] STD-A04 我只新增了开发文档 §26 表内承诺的公开 API
- [ ] STD-A05 API 变更已写进 CHANGELOG 的 Changed/Removed
- [ ] STD-A06 没有删除任何公开类型字段
- [ ] STD-A12 新增的 trait 方法都带了默认实现
- [ ] STD-A15 错误 detail 里没有用户文档正文（只有路径/字段名/数值）
- [ ] STD-T12 增量重排的缓存键里，块文本/PageSetup/字体哈希三者都在
- [ ] STD-P06 新增的 unsafe 块有 // SAFETY: 注释、有 ADR、有测试覆盖
- [ ] STD-P07 没有引入 Arc<Mutex<Document>> / static mut / 裸指针跨线程
- [ ] STD-P14 字形图集与内存熔断仍有硬上限，超限走降级
- [ ] STD-P15 平台差异只在 shells/<平台> 里，core 没有平台条件编译
- [ ] STD-Q11 我没有修改任何断言/清单条目/基线来让门变绿
- [ ] STD-Q13 新增测试不依赖系统字体、时区、locale、网络或当前时间
- [ ] STD-D05 废弃走的是三步（CHANGELOG Deprecated → #[deprecated] → 满 2 个 minor 才删）
- [ ] STD-R01 本次改动 ≤ 3 天，属于某个可交付切片
- [ ] STD-R02 没有新增输出形态或文档节点类型（M2 前冻结）
- [ ] STD-R05 没有回收已交付的切片（延期不归零）
