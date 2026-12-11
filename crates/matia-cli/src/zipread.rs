//! 最小 STORE/DEFLATE zip 读取（无外部依赖，够 M1 前用）。
#![allow(dead_code)]

/// 从 zip 字节中取出指定条目（只支持 STORE，method=0）。
pub fn read_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let eocd = find_eocd(bytes)?;
    let cd_count = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let mut off = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;
    for _ in 0..cd_count {
        if bytes.get(off..off + 4)? != [0x50u8, 0x4b, 0x01, 0x02] {
            return None;
        }
        let method = u16::from_le_bytes([bytes[off + 10], bytes[off + 11]]);
        let comp_size = u32::from_le_bytes([
            bytes[off + 20],
            bytes[off + 21],
            bytes[off + 22],
            bytes[off + 23],
        ]) as usize;
        let fn_len = u16::from_le_bytes([bytes[off + 28], bytes[off + 29]]) as usize;
        let ex_len = u16::from_le_bytes([bytes[off + 30], bytes[off + 31]]) as usize;
        let cm_len = u16::from_le_bytes([bytes[off + 32], bytes[off + 33]]) as usize;
        let local_off = u32::from_le_bytes([
            bytes[off + 42],
            bytes[off + 43],
            bytes[off + 44],
            bytes[off + 45],
        ]) as usize;
        let fname = std::str::from_utf8(bytes.get(off + 46..off + 46 + fn_len)?).ok()?;
        if fname == name {
            if method != 0 {
                return None; // 骨架阶段只支持 STORE
            }
            let lfn = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
            let lex = u16::from_le_bytes([bytes[local_off + 28], bytes[local_off + 29]]) as usize;
            let start = local_off + 30 + lfn + lex;
            return Some(bytes.get(start..start + comp_size)?.to_vec());
        }
        off += 46 + fn_len + ex_len + cm_len;
    }
    None
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let mut i = bytes.len() - 22;
    loop {
        if bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            return Some(i);
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}
