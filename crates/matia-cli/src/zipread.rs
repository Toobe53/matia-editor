// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! 最小 zip 读取（无外部依赖）。
//!
//! 设计约束（开发规范 §3）：**任何输入都不得 panic**，畸形输入返回 `Err`。
//! 限制：只支持 STORE(method=0)；不支持 ZIP64（>4GB 或 >65535 条目）。
#![deny(missing_docs)]

/// 解析错误。
#[derive(Debug, PartialEq, Eq)]
pub enum ZipError {
    /// 文件太短，不可能是 zip
    TooShort,
    /// 找不到 EOCD（中央目录结尾）
    NoEocd,
    /// 中央目录结构非法
    BadCentralDirectory,
    /// 条目使用压缩，当前不支持
    Compressed,
    /// 找不到指定条目
    NotFound,
    /// 数据区越界
    Truncated,
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ZipError::TooShort => "文件过短",
            ZipError::NoEocd => "找不到 zip 结尾标记",
            ZipError::BadCentralDirectory => "中央目录损坏",
            ZipError::Compressed => "条目为压缩存储（当前只支持 STORE）",
            ZipError::NotFound => "找不到条目",
            ZipError::Truncated => "数据越界",
        };
        f.write_str(s)
    }
}

impl std::error::Error for ZipError {}

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn find_eocd(bytes: &[u8]) -> Result<usize, ZipError> {
    if bytes.len() < 22 {
        return Err(ZipError::TooShort);
    }
    let last = bytes.len() - 22;
    // EOCD 固定 22 字节 + 最长 65535 字节注释
    let start = last.saturating_sub(0xFFFF);
    let mut i = last;
    loop {
        if bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            return Ok(i);
        }
        if i == start {
            return Err(ZipError::NoEocd);
        }
        i -= 1;
    }
}

/// 读取一个 STORE 条目。
pub fn read_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>, ZipError> {
    let eocd = find_eocd(bytes)?;
    let count = u16_at(bytes, eocd + 10).ok_or(ZipError::Truncated)? as usize;
    let mut off = u32_at(bytes, eocd + 16).ok_or(ZipError::Truncated)? as usize;

    for _ in 0..count {
        if bytes.get(off..off + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err(ZipError::BadCentralDirectory);
        }
        let method = u16_at(bytes, off + 10).ok_or(ZipError::Truncated)?;
        let comp_size = u32_at(bytes, off + 20).ok_or(ZipError::Truncated)? as usize;
        let fn_len = u16_at(bytes, off + 28).ok_or(ZipError::Truncated)? as usize;
        let ex_len = u16_at(bytes, off + 30).ok_or(ZipError::Truncated)? as usize;
        let cm_len = u16_at(bytes, off + 32).ok_or(ZipError::Truncated)? as usize;
        let local_off = u32_at(bytes, off + 42).ok_or(ZipError::Truncated)? as usize;

        let raw_name = bytes
            .get(off + 46..off + 46 + fn_len)
            .ok_or(ZipError::Truncated)?;
        let fname = std::str::from_utf8(raw_name).map_err(|_| ZipError::BadCentralDirectory)?;

        if fname == name {
            if method != 0 {
                return Err(ZipError::Compressed);
            }
            if bytes.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
                return Err(ZipError::BadCentralDirectory);
            }
            let lfn = u16_at(bytes, local_off + 26).ok_or(ZipError::Truncated)? as usize;
            let lex = u16_at(bytes, local_off + 28).ok_or(ZipError::Truncated)? as usize;
            let start = local_off
                .checked_add(30)
                .and_then(|v| v.checked_add(lfn))
                .and_then(|v| v.checked_add(lex))
                .ok_or(ZipError::Truncated)?;
            let end = start.checked_add(comp_size).ok_or(ZipError::Truncated)?;
            return bytes
                .get(start..end)
                .map(|s| s.to_vec())
                .ok_or(ZipError::Truncated);
        }

        off = off
            .checked_add(46 + fn_len + ex_len + cm_len)
            .ok_or(ZipError::Truncated)?;
    }
    Err(ZipError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个最小 STORE zip（单条目）。
    fn build_store_zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let crc = 0u32; // 骨架阶段不校验 CRC
        let n = name.len() as u16;
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method=store
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        let local_size = out.len();
        let cd_off = local_size;
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let cd_size = out.len() - cd_off;

        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&(cd_size as u32).to_le_bytes());
        out.extend_from_slice(&(cd_off as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn test_zip_reads_store_entry() {
        let z = build_store_zip("manifest.json", b"{\"a\":1}");
        assert_eq!(read_entry(&z, "manifest.json").unwrap(), b"{\"a\":1}");
    }

    #[test]
    fn test_zip_missing_entry_is_error() {
        let z = build_store_zip("a.txt", b"x");
        assert_eq!(read_entry(&z, "b.txt"), Err(ZipError::NotFound));
    }

    #[test]
    fn test_zip_truncated_does_not_panic() {
        let z = build_store_zip("a.txt", b"hello");
        for cut in 0..z.len() {
            let _ = read_entry(&z[..cut], "a.txt"); // 只要求不 panic
        }
    }

    #[test]
    fn test_zip_random_bytes_do_not_panic() {
        // 确定性伪随机（LCG），不依赖 rand
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..2000 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let len = (seed % 200) as usize;
            let mut buf = Vec::with_capacity(len);
            for i in 0..len {
                buf.push(((seed >> (i % 8)) & 0xFF) as u8);
            }
            let _ = read_entry(&buf, "manifest.json");
        }
    }
}
