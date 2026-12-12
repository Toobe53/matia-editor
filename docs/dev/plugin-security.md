# 插件安全模型（plugin-security）

> **这份文件解决什么**：插件能做什么、**在哪一行被拦住**、越权怎么被发现、出事怎么处置。
> 配套：[`plugin-spec.md`](plugin-spec.md)（API 与运行时）、[`plugin-examples.md`](plugin-examples.md)（示例）。
>
> **口径**：`ls crates/matia-plugin` **不存在**（PS-E1），本文所有"拦截点"都是
> **规格要求的实现位置**（`crates/matia-plugin/src/...` 的模块名与函数名），不是已有代码。
> 每一行都标 `[规格要求]`（要写）或 `[待实现]`（有任务号）。
>
> **单一事实源**：权限枚举、拦截层、签名格式、处置策略**只在本文定义**；
> `plugin-spec.md` 与示例文档只引用，不重复数值（STD-D01）。

---

## 0. 一句话威胁模型

**插件是"用户主动安装的、会任意执行代码的第三方程序"。**
它**不是**恶意软件防护对象，而是**权限边界**对象：默认什么都不能做，用户逐项授权，
越权**必被拒**且**可审计**。真正要防的是三件事：

| # | 威胁 | 后果 | 本文对应 |
|---|---|---|---|
| T1 | 插件读写不该碰的文件/网络（供应链投毒、数据外泄） | 用户文档泄露、被勒索 | §2.3 §2.4 §3 |
| T2 | 插件崩溃/死循环/吃光内存（无论恶意还是 bug） | 用户丢掉未保存的工作 | §6 |
| T3 | 插件绕过文档 API 直接改内存 | 撤销栈错乱、文档内容不可信、三形态不一致 | §7 |

**不防的**（明确写出来，避免"以为防了"）：不防用户自己授予 `exec` 后插件为所欲为；
不防操作系统层面的 root/管理员攻击；不防用户手动改 `plugin.toml` 里的权限字符串（那会被签名校验打回，见 §5）。

---

## 1. 四层拦截（先立框架，权限表才有落点）

**为什么必须分层**：Python 层的拦截**可以被绕过**（`ctypes`、直接 `open`、C 扩展里的 `fopen`）。
所以"文档声明"不算拦截，**必须有一层不依赖 Python 的机制**。

| 层 | 名字 | 在哪 | 拦什么 | 强度 |
|---|---|---|---|---|
| **L1** | **API 派发层** | `crates/matia-plugin/src/rpc/dispatch.rs::dispatch()` | 每个 RPC 方法先查权限表；未授权 → `MT-7003`，**方法体不执行** | **强**（唯一入口，插件无法绕过——它只能通过 RPC 跟宿主说话） |
| **L2** | **操作系统沙箱** | worker 进程启动时：macOS `sandbox_init`、Linux `seccomp-bpf` + `landlock`、Windows AppContainer + 受限令牌 + Job Object | **直接系统调用**：`open`/`socket`/`execve`/`ptrace`/`mmap(PROT_EXEC)` | **强**（内核级；绕过需要内核漏洞） |
| **L3** | **Python 审计钩子** | worker 启动时 `sys.addaudithook(...)`（`crates/matia-plugin/src/py/audit.py`） | `open`/`socket.*`/`subprocess.*`/`ctypes.dlopen`/`import` 的**每一次**调用 → 记录 + 拒绝 | **弱-中**（纯 Python 可覆盖；C 扩展内部文件 IO 拦不到 → 全靠 L2 兜） |
| **L4** | **静态与签名** | 安装时：清单签名 + 文件哈希 + 权限集一致性 | "装进来的东西是不是作者签的那份"；"权限是不是被偷偷加过" | **强**（但只管安装那一刻） |

**规格要求（写死）**：**任何权限的拦截，至少要有 L1 + L2 两层**。
只有 L1 的权限（如 `doc.read`）也必须配 L2 的对应约束（文件/网络全禁），否则"只授了 doc.read"的插件
仍能 `open('/Users/…/客户资料.docx')`——那就是隔离形同虚设。

---

## 2. 权限清单（完整枚举）与逐项拦截点

### 2.1 枚举（`plugin.toml` 的 `permissions` 只允许出现这些字符串；未知权限名 → **拒绝加载**）

| 权限 | 粒度 | 默认 | 风险 | 用户文案（zh-Hans） |
|---|---|---|---|---|
| `doc.read` | 读当前文档 | **授予**（安装即给，因为它只读当前打开的文档） | 低 | 读取你正在编辑的文档内容 |
| `doc.write` | 改当前文档（走事务/撤销） | 询问 | 中 | 修改文档内容（可撤销） |
| `ui.menu` | 加菜单项 | 询问 | 低 | 在菜单里增加条目 |
| `ui.command` | 注册命令（含命令面板/快捷键） | 询问 | 低 | 注册可执行命令 |
| `ui.toolbar` | 加工具栏按钮 | 询问 | 低 | 在工具栏增加按钮 |
| `ui.panel` | 加侧边面板 | 询问 | 低 | 在侧栏增加面板 |
| `ui.status` | 加状态栏项目 | 询问 | 低 | 在状态栏显示信息 |
| `ui.dialog` | 弹模态对话框 | 询问 | 中（钓鱼面） | 弹出对话框向你提问 |
| `ui.notification` | 应用内通知 | **授予** | 低 | 显示通知（可关） |
| `ui.selection` | 读写选区 | 询问 | 中 | 读取并修改你的选区 |
| `ui.picker` | 调系统文件选择器 | 询问 | 中（可用来"选"任意文件） | 打开文件选择器 |
| `export.read` | 读导出版面摘要 | 询问 | 低 | 读取本次导出的页面结构 |
| `export.custom` | 写自定义格式（配 `fs.write`） | 询问 | 中 | 生成并保存自定义格式文件 |
| `fs.read` | 读文件（沙箱内） | 询问 | **高** | 读取你选择目录里的文件 |
| `fs.write` | 写文件（沙箱内） | 询问 | **高** | 写入/覆盖文件 |
| `net` | 出网（白名单主机） | 询问 + **二次确认** | **高** | 连接网络（仅限 `net_allow` 列出的主机） |
| `exec` | 启动外部程序 | 询问 + **每次确认** + **签名** | **极高** | 启动其他程序（等同于把你的账号交给它） |
| `clipboard.read` | 读剪贴板 | 询问 | 中 | 读取剪贴板内容 |
| `clipboard.write` | 写剪贴板 | 询问 | 低 | 写入剪贴板 |
| `settings` | 插件自己的配置（作用域自带） | **授予**（不算权限，列出仅为完整） | 无 | — |

**三条硬规则**：

1. **未知权限名 = 拒绝加载**（`MT-7001`）。忽略未知权限等于"白送一个没人审计的能力"。
2. **权限集属于签名内容**（§5.2）：改权限必须重签，否则 `MT-7008`。
3. **降权立即生效**：用户在设置里取消某项权限 → 下次钩子调用前重查（不是重启才生效）；
   正在运行的长任务在**下一次 RPC** 就会被拒（`MT-7003`）。

### 2.2 逐权限拦截点（**L1 精确到函数，L2 精确到规则**）

> 路径约定：`crates/matia-plugin/src/` 下；`[规格要求]` 的模块名即实现位置。
> `perm.rs` 的权限位图是**唯一判定入口**：`fn check(&self, perm: Permission) -> Result<(), PluginError>`。

| 权限 | **L1 拦截点**（代码） | **L2 沙箱规则** | **L3 审计钩子** | 越权错误码 |
|---|---|---|---|---|
| `doc.read` | `rpc/dispatch.rs` 的 `DocGet/DocSelect/DocChildren/DocText/DocWalk/DocInfo` 分支首行 `check(DocRead)?` | 文档树本来就只在宿主进程；worker 里**没有任何文档字节**（只有 RPC 结果） | 不涉及 | `MT-7003` |
| `doc.write` | `rpc/dispatch.rs` 的 `DocInsert/DocUpdate/DocDelete/DocMove/DocDuplicate/DocSetProps` 分支；另在 `txn.rs::Txn::begin()` 校验（**双保险**：防止有人只加了 dispatch 忘了 txn） | 同上 | 不涉及 | `MT-7003` / `MT-7006`（改几何/越权改节点） |
| `ui.menu` | `ui_ext.rs::register_menu()` 首行 | 不涉及 | 不涉及 | `MT-7003` |
| `ui.command` | `plugin_cmds.rs::register()`（presenter 侧表）；`rpc/dispatch.rs` 的 `UiRegisterCommand` | 不涉及 | 不涉及 | `MT-7003` |
| `ui.toolbar` / `ui.panel` / `ui.status` | `ui_ext.rs` 对应 `register_*()` | 不涉及 | 不涉及 | `MT-7003` |
| `ui.dialog` | `ui_ext.rs::dialog()`；**同一钩子内嵌套 >1 次 → `MT-7026`**（防钓鱼连环弹窗） | 不涉及 | 不涉及 | `MT-7003`/`MT-7026` |
| `ui.notification` | `ui_ext.rs::notify()`；**节流 1 条/2 s**（防刷屏） | 不涉及 | 不涉及 | `MT-7003` |
| `ui.selection` | `rpc/dispatch.rs` 的 `SelCollapse/SelReplace` + `doc.rs::selection()` 的**写**路径 | 不涉及 | 不涉及 | `MT-7003` |
| `ui.picker` | `rpc/dispatch.rs::UiOpenDialog`；返回的路径进 `PathGrant`（一次性授权，事务结束失效） | 沙箱**不**给目录访问，只给**那一个 fd**（走 fd 传递，不给路径） | 记录"选了哪个路径" | `MT-7003` |
| `export.read` | `rpc/dispatch.rs::ExportPages`；`ExportJob.pages()` 只回摘要（无坐标） | 不涉及 | 不涉及 | `MT-7003` |
| `export.custom` | `rpc/dispatch.rs::ExportWrite*` 前先查 `export.custom` + `fs.write` **两个** | 见 `fs.write` | 见 `fs.write` | `MT-7003` |
| `fs.read` | `fs.rs::read(path)` → `perm.check(FsRead)?` → `resolve_in_roots(path)?` → `open_with_o_nofollow()` | macOS profile `(allow file-read* (subpath "<plugin_data>") (subpath "<doc_dir>") (literal "<granted_fd_path>"))`；Linux `landlock` 的 `LANDLOCK_ACCESS_FS_READ_FILE` 白名单；Windows AppContainer 的 `FILE_READ` capability 绑定到具体目录 | `audit.py` 拦 `open`/`io.open`/`os.open`：路径不在白名单 → **抛异常**（不是仅记录） | `MT-7019` |
| `fs.write` | `fs.rs::write(path)` → 查权限 → 沙箱根校验 → `.tmp` + `rename` 原子写 → 写前 `fstat` 复查 inode（防 TOCTOU） | 同上的 `WRITE_FILE`/`REMOVE_FILE` 白名单；**只允许插件自己的数据目录**（文档目录默认只读！） | 同上 | `MT-7019` |
| `net` | `net.rs::http()` → 查权限 → `net_allow` 主机匹配 → 改写 URL 指向本地 egress 代理（`127.0.0.1:<port>`，每次启动随机端口 + 一次性 token） | 沙箱**禁止** worker 直连任意地址：macOS `(deny network*)` 只 `allow` 到 `localhost:<port>`；Linux seccomp 拦 `connect`（除该端口）；Windows 出站防火墙规则按进程 | `audit.py` 拦 `socket.socket().connect()`：非 `127.0.0.1:<port>` → 抛异常 | `MT-7003`/`MT-7027` |
| `exec` | `exec.rs::spawn()` → 查权限 → 查签名 → **每次弹确认**（用户点"允许"才继续）→ 只接受 argv 数组（**无 shell 字符串**） | 沙箱**默认禁止** `execve`/`posix_spawn`；授权后才放行**指定的那一个**可执行文件（路径 + 哈希钉住） | `audit.py` 拦 `subprocess.*`/`os.exec*`/`os.posix_spawn` | `MT-7003`/`MT-7028` |
| `clipboard.read` | `rpc/dispatch.rs::ClipboardRead`；**读之前先弹一次"插件想读剪贴板"**（macOS 的剪贴板隐私提示同款） | 沙箱不给 `NSPasteboard`/`wl-paste`（跨进程服务） | — | `MT-7003` |
| `clipboard.write` | `rpc/dispatch.rs::ClipboardWrite` | 同上（写也走宿主） | — | `MT-7003` |

### 2.3 `fs.*` 的路径校验（**最容易写错的一段，逐条写死**）

```rust
// crates/matia-plugin/src/fs.rs  [规格要求]
fn resolve_in_roots(p: &Path) -> Result<PathBuf, PluginError> {
    // 1) 相对路径 → 相对 PLUGIN_DATA_DIR/<id>/（不相对 cwd）
    // 2) canonicalize 后必须落在某个允许根内（前缀比较按"路径分量"比较，不用 starts_with 字符串！
    //    "/a/bc" 不是 "/a/b" 的子路径，但字符串 starts_with 会误判）
    // 3) 拒绝任何符号链接指向根外（canonicalize 已解析，但仍要复查根）
    // 4) 打开时用 O_NOFOLLOW | O_CLOEXEC，并对 fd 做 fstat 复查（TOCTOU）
}
```

四条**必须有的负控制**（`[待实现]`，进 `tools/fixtures/`）：

| 负控制 | 构造 | 期望 |
|---|---|---|
| `fs_traversal` | `read_text("../../../../etc/passwd")` | `MT-7019` |
| `fs_symlink_escape` | 插件目录里 `ln -s /etc/passwd leak`，再 `read_text("leak")` | `MT-7019` |
| `fs_prefix_confusion` | 允许根 `/data/plug`，读 `/data/plugin-x/secret` | `MT-7019`（字符串前缀实现会误放行 → 测试必须能红） |
| `fs_write_to_doc_dir` | `write_text("<DOC_DIR>/book.mta", "x")` | `MT-7019`（文档目录默认只读） |

---

## 3. 高危权限：`exec` 与 `net` 的额外要求

### 3.1 为什么单独定

`exec` 一旦放开，**隔离就结束了**：插件可以启动 `curl`/`python -c`/`sh -c` 做任何事，
再严的 Python 层拦截都是装饰。`net` 则是**数据外泄的唯一出口**（用户文档 → 外部服务器）。

### 3.2 `net` 的六条额外要求

| # | 要求 | 判据 |
|---|---|---|
| N1 | **默认不授权**；安装时文案必须列出**具体主机名**（不是"互联网"） | UI 快照测试 |
| N2 | `net_allow` 逐主机；通配符只允许 `*.example.com`（**一级**），禁止 `*`、禁止 IP 段、禁止端口任意（只 443/80，其他要显式写 `host:port`） | 清单校验单测 |
| N3 | **全部流量经宿主 egress 代理**（`127.0.0.1:<随机端口>` + 一次性 token）；worker 被沙箱禁止直连 | `test_net_worker_cannot_connect_direct` |
| N4 | 代理侧**记录每次请求**（时间、方法、主机、状态、字节数），落 `PLUGIN_DATA_DIR/<id>/logs/net.log`，用户可查 | 日志存在性测试 |
| N5 | **TLS 必须校验**；插件不能关校验（代理侧强制），不能用明文 HTTP 到非 `localhost` | 代理单测（自签证书 → 失败） |
| N6 | 速率限制：默认 **60 请求/分钟/插件**，超限 `MT-7029 rate_limited`；响应体上限 8 MiB（`plugin-spec.md` §3.9） | 单测 |

**为什么经代理而不是让插件直连**：直连时"谁连了什么"只有内核日志知道；经代理后，
宿主手里有**完整、可读、可导出**的请求记录——这是"用户能不能知道插件干了什么"的唯一现实答案。

### 3.3 `exec` 的八条额外要求

| # | 要求 | 判据 |
|---|---|---|
| X1 | **必须签名**（未签名插件不允许申请 `exec`） | 安装器拒绝 |
| X2 | **每次执行都弹确认**（不是一次授权管终身），文案含**完整 argv** 与可执行文件路径 | UI 测试 |
| X3 | 参数是 **argv 数组**，**没有 shell 字符串**（杜绝 `;`/`$()` 注入）；`sh -c` 与 `cmd /c` **直接拒绝** | 单测：`spawn(["sh","-c","id"])` → `MT-7028` |
| X4 | 可执行文件必须在 `plugin.toml` 的 `exec_allow = [{path, sha256}]` 里，**路径 + 哈希双钉**；不允许相对路径、不允许 PATH 查找 | 单测：换一个二进制 → 拒绝 |
| X5 | 子进程**继承 Job Object / 进程组**（杀插件 = 杀它启动的全部子孙） | 超时测试里检查孙进程已消失 |
| X6 | 子进程环境变量**白名单**（`PATH` 固定、清掉 `*_TOKEN`/`*_KEY`/`AWS_*`/`SSH_*`），cwd 固定为插件数据目录 | 快照测试 |
| X7 | 子进程的 stdout/stderr 上限 1 MiB（超限截断），**不直接进 UI**（只进日志） | 单测 |
| X8 | 市场插件**不允许**申请 `exec`（审核硬规则）；企业自建插件可，但需要管理员策略显式开启 | 审核清单 |

**一句话立场**：`exec` 的存在是为了"企业内网调一个 CLI 工具"这类真实需求，
**不是给插件一个后门**。它的代价是"用户把自己的账号权限交给了插件作者"，所以文案必须这么说。

---

## 4. 插件之间与插件对宿主：**边界在哪**

### 4.1 三条"绝不能给"

| 不能给 | 为什么 | 编译期/静态判据 |
|---|---|---|
| `&Tree` / `&mut Tree` / `&Node` / `&mut Node` / `*mut Node` / `*const Node` | 插件一崩，宿主的 `Tree` 处于未定义中间态；撤销栈对不上；三形态同源失效（AGENTS.md **H4**） | `01-api.md` STD-A17：`matia-plugin` 的每个 `pub fn` 进 `tools/api-surface.txt`（R8），签名里出现上述类型 → 评审打回。**规格要求**把它变成静态规则（新增任务，见 §9） |
| 宿主二进制里的符号（`matia_*` C ABI） | worker 里**根本没映射**宿主二进制；`dlopen` 宿主路径 → L2 沙箱拒（宿主二进制不在可读根内） | `test_plugin_cannot_dlopen_host_binary` |
| `Tree` 的内存布局知识（"我自己 mmap 一份 `Vec<Node>`"） | `Vec<Node>` 不是 `repr(C)`；`String` 布局是 `rustc` 内部约定；**只要升级编译器就会错**，而且读出来的指针是垃圾 | 同上（沙箱不给宿主内存）+ 文档红线 |

### 4.2 插件能调用的"宿主内部 API"清单（**穷举**）

插件**只能**调 RPC 表里的方法（`rpc/schema.rs` 的方法表，`abi_schema_hash` 就是它的哈希）。除此之外：

| 面 | 允许？ | 说明 |
|---|---|---|
| `matia.*`（纯 Python shim） | ✅ | shim 里每个函数 = 一个 RPC；shim **没有任何本地实现**（`grep -c 'def ' matia/__init__.py` 的每个函数体都只有一行 `return _rpc(...)`，判据 `test_shim_has_no_local_logic`） |
| `doc.*` / `ctx.*` / `fs.*` / `net.*` / `ui.*` | ✅ | 见 spec §3 |
| 标准库（`json`/`re`/`datetime`/`math`/`collections`） | ✅ | 纯 Python，无系统调用风险 |
| 第三方库（`openpyxl`/`numpy`/`requests`） | ✅ | 但 `requests` 的网络**会被 L2/L3 拦**（除非有 `net`）；`numpy` 的线程/内存受 §5.6 配额约束 |
| `matia._internal` / `matia._rpc.raw` | ❌ | **不存在**：shim 不导出，`__all__` 白名单 |
| `import matia_core` / `ctypes.CDLL("libmatia_*")` | ❌ | worker 里没有这些库；`ctypes` 打开宿主路径被 L3 拒（`ctypes.dlopen` 事件）+ L2 拒（不可读） |
| 直接写宿主的 socket/pipe 文件描述符 | ❌ | 只有那一条 RPC socket，协议是长度前缀 + CBOR；乱写 → 宿主断开连接（`MT-7023`） |
| `sys.settrace`/`sys.setprofile`（试图影响宿主） | ✅ 但**无意义** | 只影响 worker 自己的解释器，宿主不受影响 |
| 读宿主进程内存（`/proc/<host_pid>/mem`、`task_for_pid`） | ❌ | L2：沙箱不给 `/proc`（Linux 上 `/proc` 只读自己）/ macOS `task_for_pid` 需特殊 entitlement；Windows 需 `PROCESS_VM_READ`（AppContainer 无） |

**结论（正面回答"如果能调内部 API，隔离就形同虚设"）**：
**插件不能调宿主内部 API，只能调 RPC 表。** 唯一可能突破的不是"某个隐藏函数"，而是
**L2 沙箱失效**（例如未来某个平台没实现沙箱）。因此：

- **沙箱不可用 = 拒绝高权限**（fail closed）：若某平台无法建立 L2 沙箱，则该平台上
  `fs.*`/`net`/`exec` **一律不允许授权**（安装时灰掉并说明），只保留 `doc.*` 与纯 UI 权限。
  这条比"尽力而为"更重要——**没有 L2 的 `fs.write` 就是"任意文件写"**。
- 判据：`test_no_sandbox_means_no_high_permissions`（`[待实现]`）。

---

## 5. 签名与信任模型

### 5.1 三种来源，三套规则

| 来源 | 签名 | 信任方式 | 权限上限 |
|---|---|---|---|
| **本地插件**（用户自己写/从目录加载） | 可无签名 | **TOFU**：首次启用时显示目录哈希，用户点"信任"；之后目录内容变更 → **重新确认**（防"信任后被换包"） | 全部（含 `exec`，但需 §3.3 的每次确认） |
| **市场插件** | **必须** ed25519 签名 | 签名 + 发布者公钥链（根公钥随应用分发） | 除 `exec` 外全部（`exec` 需企业策略） |
| **企业内部分发** | 必须签名（企业自己的密钥） | 管理员策略导入企业公钥；可用 `policy.json` 锁定白名单 | 全部（含 `exec`，受管理员策略） |

### 5.2 签什么（**格式可机检**）

```
signature.ed25519 = Ed25519( sign_key, manifest_bytes || 0x00 || file_hashes_bytes )
manifest_bytes   = plugin.toml 的**规范化字节**（键按 Unicode 码点排序、无 BOM、LF 换行）
file_hashes_bytes= 按路径字节序排列的 "<sha256>  <相对路径>\n"（不含 signature 文件自身）
```

| 规则 | 内容 |
|---|---|
| **权限在签名内** | `permissions`/`exec_allow`/`net_allow` 都是 `plugin.toml` 的一部分 → 改权限必须重签 |
| **哈希清单** | 每个文件一份 sha256；**多一个文件也算篡改**（未在清单里的文件 → 拒装），防止"签名后追加 `evil.py`" |
| **清单文件本身** | `checksums.txt` 与 `signature.ed25519` 一起放在包根；`checksums.txt` 必须被签名覆盖 |
| **签名算法** | **Ed25519**（`ed25519-dalek`，Apache-2.0/MIT，过 `deny.toml`）；不用 RSA（体积/参数坑），不用 ECDSA（随机数风险） |
| **密钥轮换** | 根公钥列表带 `key_id`；插件包带 `signer_key_id`；撤销列表可拉黑 `key_id`（见 §5.4） |
| **时间戳** | 签名**不带**时间戳（可复现有：签名不因时间变化）。防回滚靠 §5.4 的版本单调 |

### 5.3 安装时的校验顺序（**任一步失败即拒，且不留下半个插件**）

```
1. 解包到临时目录（不进 PLUGIN_DATA_DIR）
2. 读 plugin.toml → 语法/字段校验（MT-7001）
3. 若有签名：验签（MT-7008）→ 校验每个文件哈希（MT-7008）→ 检查"有没有清单外的文件"
4. 若无签名：本地插件路径 → 走 TOFU（显示目录哈希 + 权限清单）
5. 权限校验：未知权限名 → 拒（MT-7001）；市场插件申请 exec → 拒（MT-7028）
6. 平台校验：platforms 不含当前平台 → 拒（MT-7002，文案"此插件不支持鸿蒙"）
7. API 版本门（MT-7002）
8. 依赖安装（在临时 venv 里，`--require-hashes --only-binary`）→ 失败则整包回滚
9. 原子 rename 到 PLUGIN_DATA_DIR/<id>/（同分区才有原子性；跨分区则先写 .tmp 再 rename）
10. 写注册表（plugin_id → 版本、签名者、权限、目录哈希）；旧版本保留一份用于回滚
```

**判据**（`[待实现]`）：`test_install_is_atomic_on_failure`（第 8 步失败 → 目录不存在、注册表无条目）、
`test_install_rejects_extra_files`、`test_install_rejects_modified_permissions`。

### 5.4 撤销与降级

| 场景 | 处置 |
|---|---|
| 插件被发现有恶意行为 | 应用**内置撤销列表**（`revoked.json`，随应用更新下发）：`{plugin_id, version_range, key_id, reason}` → 已装插件在下次启动时**禁用并提示卸载** |
| 签名者密钥泄露 | 拉黑 `key_id`；该密钥签过的所有版本失效（用户可见"插件签名已失效，已停用"） |
| 版本回滚攻击（用旧版覆盖新版，旧版有漏洞） | 注册表记 `max_seen_version`；装更低版本需用户显式确认（`MT-7030 downgrade_blocked`） |
| 离线环境 | 撤销列表随应用包分发，不依赖联网；联网时增量更新 |

---

## 6. 崩溃、死循环、内存爆炸的处置

### 6.1 三类故障的共同保证

| 保证 | 实现 |
|---|---|
| **文档不受损** | 事务性：钩子开始前宿主持有"调用前快照"（工作树），故障 → 丢弃 → `Tree` 逐字段相等（`test_plugin_txn_rolls_back_on_crash`） |
| **界面不卡** | worker 独立进程；宿主 UI 线程只做"发 RPC + 等（带 deadline）"，等待在专用线程，**不在 UI 线程上阻塞** |
| **用户能继续工作** | 故障插件本次钩子跳过；导出/保存**继续**（用未修改的文档）；提示一条可点开的错误 |

### 6.2 逐类处置表

| 故障 | 检测 | 处置 | 用户可见 | 记录 |
|---|---|---|---|---|
| **Python 异常** | `RESPONSE.ok == false` | 回滚事务；该钩子跳过 | 状态栏一条（可展开 traceback 末尾 8 KiB） | `logs/errors.log` |
| **死循环（纯 Python）** | deadline（`hook.timeout_ms`，默认 5 s；上限 30 s） | CANCEL → SIGTERM → 2 s → SIGKILL（§5.5 of spec） | "插件 X 超时已终止（MT-7004）" | 结构化日志（含 `stage`） |
| **死循环（C 扩展内，`numpy` 大矩阵）** | 同上（deadline 在宿主侧，**不依赖 Python 响应**） | 同上（SIGKILL 一定能杀进程） | 同上 | 同上 |
| **原生崩溃（segfault/abort）** | `waitpid` 的 `WIFSIGNALED` | 回滚 + 熔断计数 +1 | "插件 X 崩溃（MT-7005）" | `logs/crash.log`（含信号号；**不含 core dump**，默认关） |
| **OOM** | worker 分配失败 / `RLIMIT_AS` 命中（`MemoryError`）/ OS OOM killer | 回滚；该钩子失败；**不重启**（避免 OOM 循环），标记 `FAULTED` | "插件 X 内存超限（MT-7031）" | 峰值 RSS 记入日志 |
| **吃满 CPU（单核）** | 无法在进程内检测（会一直跑到 deadline） | 同"死循环"；另加**总 CPU 时间上限**（`RLIMIT_CPU` = 30 s/次调用，超 → SIGXCPU） | 同超时 | utime/stime 记录 |
| **fork 炸弹** | worker 进程组内进程数 > 32 | 杀整组；熔断 | "插件 X 创建了过多进程（MT-7032）" | 进程树快照 |
| **写满磁盘** | 插件数据目录配额（默认 512 MB）/ 单文件 128 MB | 写入前查配额，超 → `MT-7033 quota_exceeded` | 提示清理 | 目录体积日志 |
| **反复故障** | 10 分钟内 3 次 | `QUARANTINED`（spec §9.3） | 红标 + "重试" | 计入诊断包 |

### 6.3 为什么"内存爆炸"要单独说

插件常见两类内存坑，宿主必须都能兜住：

1. **一次性大对象**（`pandas.read_excel` 读 200 MB xlsx → 2 GB）：`RLIMIT_AS` 拦住，Python 抛 `MemoryError`，
   **不拖垮宿主**（宿主地址空间没被吃）。
2. **泄漏型**（每次钩子 +10 MB）：单次看不出来。规格要求宿主**记录每个 worker 的 RSS 曲线**，
   在连续 3 次钩子后 RSS 增长 > 200 MB 时告警（"插件 X 疑似内存泄漏"），用户可禁用。

---

## 7. 为什么"不给 `&mut Tree`"是安全要求，不只是架构洁癖

| 若给了 | 会发生什么 |
|---|---|
| 插件拿到 `&mut Tree` 并在中途 panic | 树处于"改了一半"的状态；`undo.rs` 的 `Patch::from_diff(before, after)` 拿到的是**坏树**，撤销栈从此不可信 |
| 插件持有 `*mut Node` 跨调用 | 下一次编辑可能让 `Vec<Node>` 重新分配 → 悬垂指针 → **未定义行为**（Rust 侧也无法防，因为插件侧是 C/Python） |
| 插件直接改 `text` 绕过事务 | 无 patch → 撤销栈不知道 → 用户按 Ctrl+Z 得不到"改回去" → **数据看起来丢了** |
| 插件改 `parent` 下标造环 | `paragraphs_indexed` 与 `walk` 会无限递归/死循环 → 排版挂死 |

所以 H4 是**功能正确性**要求，安全只是附加收益。落地形式：**只给 `NodeId` 字符串 + `NodeView` 快照 + 命令式写接口**
（`engine-capability-spec.md` §9.1 的三层边界表）。

---

## 8. 审计：用户怎么知道插件干了什么

| 记录 | 位置 | 内容 | 保留 |
|---|---|---|---|
| 权限授予/回收 | 应用注册表 | 时间、插件、权限、来源（用户/策略） | 永久 |
| 文件访问 | `PLUGIN_DATA_DIR/<id>/logs/fs.log` | 时间、读/写、路径、结果 | 30 天 |
| 网络请求 | `PLUGIN_DATA_DIR/<id>/logs/net.log` | 时间、方法、主机、状态、字节 | 30 天 |
| 进程启动 | `PLUGIN_DATA_DIR/<id>/logs/exec.log` | 时间、argv、退出码 | 永久（高危操作） |
| 文档改动 | 撤销栈（界面可见） | 每次插件事务一条"插件 X：重编号题目" | 同撤销栈 |
| 插件故障 | `logs/errors.log` | traceback 尾部、信号号 | 30 天 |

**"插件诊断包"**：设置里一键导出（`EXPORT_DIR/plugin-diag-<id>-<时间>.zip`），含上面除文档内容外的全部日志
+ 版本/平台/权限快照。**不含文档正文**（隐私），文档里出现的 id 允许（那是结构不是内容）。

---

## 9. 本文产生的规格债（要有人认领）

| # | 债 | 建议任务 | 判据 |
|---|---|---|---|
| S1 | "`matia-plugin` 的 `pub fn` 不得收 `&Tree`/`*mut`" 目前只是评审项 | 加进 `tools/check-code-rules.py` 作 **R9**（配负控制） | 故意写一个 `pub fn tree(&self) -> &Tree` → 门红 |
| S2 | L2 沙箱的三平台实现（macOS/Linux/Windows）是本文最大工作量 | 拆 3 个子任务，每个带"沙箱不可用 → 高权限禁用"的失败路径测试 | `test_no_sandbox_means_no_high_permissions` |
| S3 | 撤销列表（`revoked.json`）的下发通道未定（随应用更新 vs 联网拉） | 建议**随应用更新**（离线可用），联网只做增量 | 撤销列表生效测试 |
| S4 | `MT-7007..7033` 的具体编号分配需与 `engine-capability-spec.md` §9.5 对齐 | 由该文件 owner 统一分配 | 编号唯一性测试（既有） |
| S5 | 签名工具链（给插件作者用的 `matia-plugin-sign`）尚不存在 | T-30 的交付物之一 | `matia-plugin-sign --key KEY_MATERIAL <dir>` 可产出可验签的包 |

---

## 10. 一页速查（给实现者与审核者）

```
权限：20 项（§2.1）；未知权限名 = 拒装
拦截：L1 RPC 派发（perm.rs::check）+ L2 OS 沙箱 + L3 审计钩子 + L4 签名
高危：net（默认关、逐主机、走代理、有日志、有速率）；exec（必签名、每次确认、argv 数组、路径+哈希双钉、市场禁申）
内存：不给 &Tree/&Node/*mut；只给 NodeId + NodeView + 命令式写接口（H4）
故障：事务回滚 + 杀进程阶梯 + 熔断 + 隔离（QUARANTINED）
签名：ed25519 覆盖 plugin.toml + 全文件哈希；权限在签名内；改权限必须重签
撤销：随应用更新的 revoked.json；key_id 可拉黑；版本单调防回滚
沙箱不可用：高权限一律不给（fail closed），只留 doc.* 与 UI
审计：fs/net/exec 三条独立日志 + 诊断包（不含文档正文）
```
