//! 选区字数统计。
//!
//! 从上游 `src/docinfo.rs` 内联：那个模块还带着文档库、回收站、导入导出的
//! 耦合（渲染层不需要），真正被编辑器用到的只有下面这几个函数。

pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fa1f
        | 0x3040..=0x30ff | 0xac00..=0xd7af)
}

/// 字数：每个 CJK 字符、全角标点各算一个；一段连续的拉丁字母/数字算一个词，
/// ASCII 标点与空白不计。
pub(crate) fn word_count(s: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        let wordy =
            c.is_alphanumeric() && !is_cjk(c) || (in_word && matches!(c, '\'' | '’' | '-' | '.' | '_'));
        if wordy {
            if !in_word {
                n += 1;
            }
            in_word = true;
            continue;
        }
        in_word = false;
        if c.is_whitespace() || c.is_ascii() || c == '\u{fffc}' {
            continue;
        }
        n += 1;
    }
    n
}

/// 对块树统计字数（含子块与表格单元格）。
pub(crate) fn blocks_word_count(blocks: &[crate::model::Block]) -> usize {
    blocks
        .iter()
        .map(|b| {
            let cells = match &b.kind {
                crate::model::BlockKind::Table(t) => {
                    t.rows.iter().flatten().map(|c| blocks_word_count(&c.blocks)).sum()
                }
                _ => 0,
            };
            word_count(&b.text.text) + blocks_word_count(&b.children) + cells
        })
        .sum()
}
