// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 从参考页的内嵌样例生成并校验离线包，写入指定的新文件。

use matia_anim::Timeline;
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: demo OUTPUT.mdeck")?;
    let (_, rest) = include_str!("../../../web/player/player.html")
        .split_once("<script id=\"animation\" type=\"application/json\">")
        .ok_or("missing demo")?;
    let (data, _) = rest.split_once("</script>").ok_or("unterminated demo")?;
    let bytes = Timeline::from_json(data.as_bytes())?.to_mdeck()?;
    Timeline::open_mdeck(&bytes)?;
    std::fs::File::create_new(path)?.write_all(&bytes)?;
    Ok(())
}
