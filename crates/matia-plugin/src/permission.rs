// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 权限模型（ADR-0019）：**7 个权限 + 默认拒绝**。
//!
//! 规则来自 `docs/dev/plugin-spec.md` §9.2：
//!
//! - `permissions` 里出现未知权限名**必须拒绝加载**（忽略 = 给了免费的未知能力）；
//! - 权限集属于被签名内容，用户授权后才交给宿主（[`HostGrants`]）；
//! - 未授权调用一律 `MT-7003`，**默认拒绝**（空集合拒绝一切）。
use std::collections::BTreeSet;
use std::fmt;

use crate::error::{PluginError, PluginErrorCode};
use crate::manifest::PluginId;

/// 权限枚举（7 个；单一真源是 `plugin-spec.md` §9.2 的 `permissions` 数组）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    /// `doc.read` 读文档
    DocRead,
    /// `doc.write` 写文档（事务内）
    DocWrite,
    /// `ui.menu` 注册菜单/面板等 UI 扩展
    UiMenu,
    /// `fs.read` 读文件
    FsRead,
    /// `fs.write` 写文件
    FsWrite,
    /// `net` 网络访问
    Net,
    /// `exec` 启动外部进程（白名单制）
    Exec,
}

impl Permission {
    /// 全部 7 个权限（顺序 = 规格里的写法）。
    pub fn all() -> [Permission; 7] {
        [
            Permission::DocRead,
            Permission::DocWrite,
            Permission::UiMenu,
            Permission::FsRead,
            Permission::FsWrite,
            Permission::Net,
            Permission::Exec,
        ]
    }

    /// 清单里的规范名（`doc.read` 等）。
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::DocRead => "doc.read",
            Permission::DocWrite => "doc.write",
            Permission::UiMenu => "ui.menu",
            Permission::FsRead => "fs.read",
            Permission::FsWrite => "fs.write",
            Permission::Net => "net",
            Permission::Exec => "exec",
        }
    }

    /// 从清单名字解析；**未知权限拒绝**（不许当"未知值"放过）。
    pub fn from_name(name: &str) -> Result<Self, PluginError> {
        Self::all()
            .iter()
            .copied()
            .find(|permission| permission.as_str() == name)
            .ok_or_else(|| {
                let known: Vec<&str> = Self::all()
                    .iter()
                    .map(|permission| permission.as_str())
                    .collect();
                PluginError::new(
                    PluginErrorCode::ManifestInvalid,
                    format!(
                        "未知权限 `{name}`（合法值只有：{}；忽略未知权限等于给出免费能力）",
                        known.join("/")
                    ),
                )
            })
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 权限集合。**默认拒绝**：[`PermissionSet::empty`] 对任何权限都拒绝。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionSet {
    granted: BTreeSet<Permission>,
}

impl PermissionSet {
    /// 空集合（默认拒绝）。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 从权限列表构造（重复项自动合并）。
    pub fn from_permissions(permissions: &[Permission]) -> Self {
        let mut granted = BTreeSet::new();
        for permission in permissions {
            granted.insert(*permission);
        }
        Self { granted }
    }

    /// 是否包含某个权限。
    pub fn contains(&self, permission: Permission) -> bool {
        self.granted.contains(&permission)
    }

    /// `self` 是否是 `other` 的子集（用于"宿主授权不得超出清单声明"）。
    pub fn is_subset_of(&self, other: &PermissionSet) -> bool {
        self.granted.is_subset(&other.granted)
    }
}

/// 主机侧授权集合：安装/启用时用户授权后固化，插件调用受限 API 前由宿主校验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostGrants {
    plugin_id: PluginId,
    granted: PermissionSet,
}

impl HostGrants {
    /// 构造（记录授权属于哪个插件，防止把 A 的授权套到 B 上）。
    pub fn new(plugin_id: PluginId, granted: PermissionSet) -> Self {
        Self { plugin_id, granted }
    }

    /// 宿主授权了哪些权限（只读）。
    pub fn granted(&self) -> &PermissionSet {
        &self.granted
    }

    /// 授权归属的插件。
    pub fn plugin_id(&self) -> &PluginId {
        &self.plugin_id
    }

    /// 插件调用受限能力前由宿主调用：没授权就 `MT-7003`（默认拒绝）。
    pub fn authorize(&self, permission: Permission) -> Result<(), PluginError> {
        if self.granted.contains(permission) {
            Ok(())
        } else {
            Err(PluginError::new(
                PluginErrorCode::PermissionDenied,
                format!(
                    "permission={}（插件 {} 未获授权；默认拒绝）",
                    permission.as_str(),
                    self.plugin_id.as_str()
                ),
            ))
        }
    }
}
