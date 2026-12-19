//! The host ships a single executable with built-in editor catalogs.
use crate::settings::Lang;
use std::collections::HashMap;
use std::sync::OnceLock;

/// `Lang` 对应的文件名（不含扩展名）：与主程序 `i18n/` 的 locale 同名。
fn code(lang: Lang) -> &'static str {
    lang.code()
}

/// 一段字符串只留一份 `'static`：表很小（每语言几百条），进程内只读一次。
fn intern(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn parse(text: &str) -> HashMap<&'static str, &'static str> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text) else {
        log::warn!("quiet-md i18n: 语言包不是 JSON 对象，忽略");
        return HashMap::new();
    };
    map.into_iter()
        .filter_map(|(k, v)| v.as_str().map(|v| (intern(k), intern(v.to_string()))))
        .collect()
}

fn load(lang: Lang) -> HashMap<&'static str, &'static str> {
    parse(match code(lang) {
        "da" => include_str!("i18n/da.json"),
        "de-CH" => include_str!("i18n/de-CH.json"),
        "de" => include_str!("i18n/de.json"),
        "el" => include_str!("i18n/el.json"),
        "es" => include_str!("i18n/es.json"),
        "fi" => include_str!("i18n/fi.json"),
        "fr" => include_str!("i18n/fr.json"),
        "hi" => include_str!("i18n/hi.json"),
        "hu" => include_str!("i18n/hu.json"),
        "id" => include_str!("i18n/id.json"),
        "it" => include_str!("i18n/it.json"),
        "ja" => include_str!("i18n/ja.json"),
        "ko" => include_str!("i18n/ko.json"),
        "ms" => include_str!("i18n/ms.json"),
        "nl" => include_str!("i18n/nl.json"),
        "no" => include_str!("i18n/no.json"),
        "pt" => include_str!("i18n/pt.json"),
        "ru" => include_str!("i18n/ru.json"),
        "th" => include_str!("i18n/th.json"),
        "tr" => include_str!("i18n/tr.json"),
        "uk" => include_str!("i18n/uk.json"),
        "vi" => include_str!("i18n/vi.json"),
        "zh-CN" => include_str!("i18n/zh-CN.json"),
        "zh-TW" => include_str!("i18n/zh-TW.json"),
        _ => include_str!("i18n/en.json"),
    })
}

fn table(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    static TABLES: [OnceLock<HashMap<&'static str, &'static str>>; Lang::COUNT] =
        [const { OnceLock::new() }; Lang::COUNT];
    TABLES[lang as usize].get_or_init(|| load(lang))
}

/// 中文原文 → 键（由 `zh-CN.json` 反推，只建一次）。
fn reverse() -> &'static HashMap<&'static str, &'static str> {
    static REVERSE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    REVERSE.get_or_init(|| {
        table(Lang::Zh)
            .iter()
            .map(|(key, zh)| (*zh, *key))
            .collect()
    })
}

/// `text` 对应的键：既接受键本身，也接受中文原文。
fn key_of(text: &str) -> Option<&'static str> {
    table(Lang::Zh)
        .get_key_value(text)
        .map(|(key, _)| *key)
        .or_else(|| reverse().get(text).copied())
}

/// `text`（键或中文原文）在 `lang` 里的文案；缺了先回落英文，再回落中文。
pub fn lookup(lang: Lang, text: &str) -> Option<&'static str> {
    let key = key_of(text)?;
    table(lang)
        .get(key)
        .copied()
        .or_else(|| table(Lang::En).get(key).copied())
        .or_else(|| table(Lang::Zh).get(key).copied())
}

/// 当前语言下键的文案（键必须是字面量）。
pub fn t(key: &'static str) -> &'static str {
    lookup(crate::settings::lang(), key).unwrap_or(key)
}

/// `text` was formatted from the Chinese `template`: read its values back
/// out and put them into `lang`'s version of the template. A translation
/// names a placeholder as the template does — `{n}`, or `{}` / `{0}` `{1}` …
/// for the unnamed ones in order; format specs only apply in the template.
pub fn refill(lang: Lang, template: &str, text: &str) -> Option<String> {
    let target = lookup(lang, template)?;
    fill(target, &read_back(template, text)?)
}

/// `refill` against every template of `lang` (core diagnostics arrive already formatted).
pub fn refill_any(lang: Lang, text: &str) -> Option<String> {
    table(Lang::Zh)
        .values()
        .filter(|zh| zh.contains('{'))
        .find_map(|zh| refill(lang, zh, text))
}

#[derive(Debug, PartialEq)]
enum Piece {
    Lit(String),
    Arg(String),
}

/// A `format!` string as literal runs and placeholder keys: the name, or the
/// position of an unnamed one.
fn pieces(template: &str) -> Option<Vec<Piece>> {
    let (mut out, mut lit, mut next) = (Vec::new(), String::new(), 0);
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                lit.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                lit.push('}');
            }
            '{' => {
                let mut inner = String::new();
                loop {
                    match chars.next()? {
                        '}' => break,
                        c => inner.push(c),
                    }
                }
                let name = inner.split(':').next().unwrap_or("").trim();
                let key = if name.is_empty() {
                    next += 1;
                    (next - 1).to_string()
                } else {
                    name.to_string()
                };
                if !lit.is_empty() {
                    out.push(Piece::Lit(std::mem::take(&mut lit)));
                }
                out.push(Piece::Arg(key));
            }
            c => lit.push(c),
        }
    }
    if !lit.is_empty() {
        out.push(Piece::Lit(lit));
    }
    Some(out)
}

fn read_back(template: &str, text: &str) -> Option<HashMap<String, String>> {
    let pieces = pieces(template)?;
    let (mut values, mut rest, mut i) = (HashMap::new(), text, 0);
    while i < pieces.len() {
        match &pieces[i] {
            Piece::Lit(s) => rest = rest.strip_prefix(s.as_str())?,
            Piece::Arg(key) => {
                let value = match pieces.get(i + 1) {
                    None => std::mem::take(&mut rest),
                    // The last literal is matched from the end, so a value may contain it.
                    Some(Piece::Lit(s)) if i + 2 == pieces.len() => {
                        let v = rest.strip_suffix(s.as_str())?;
                        rest = "";
                        v
                    }
                    Some(Piece::Lit(s)) => {
                        let (v, next) = rest.split_once(s.as_str())?;
                        rest = next;
                        v
                    }
                    Some(Piece::Arg(_)) => return None,
                };
                if values
                    .insert(key.clone(), value.to_string())
                    .is_some_and(|old| old != value)
                {
                    return None;
                }
                i += 1;
            }
        }
        i += 1;
    }
    rest.is_empty().then_some(values)
}

fn fill(target: &str, values: &HashMap<String, String>) -> Option<String> {
    pieces(target)?
        .into_iter()
        .map(|p| match p {
            Piece::Lit(s) => Some(s),
            Piece::Arg(key) => values.get(&key).cloned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_back_into_the_translation() {
        let values = read_back("{vy}年 {vm}月", "2026年 11月").unwrap();
        assert_eq!(fill("{vy}년 {vm}월", &values).as_deref(), Some("2026년 11월"));
        let values = read_back("无法清理过期回收站文档 {}：{}", "无法清理过期回收站文档 笔记：甲.xml：Permission denied").unwrap();
        assert_eq!(fill("{1} — {0}", &values).as_deref(), Some("甲.xml：Permission denied — 笔记"), "middle literals split at their first match");
        let values = read_back("已删除「{}」", "已删除「a」b」").unwrap();
        assert_eq!(values["0"], "a」b", "the last literal is matched from the end");
        assert_eq!(read_back("{h:02}:{mi:02}", "09:05").unwrap()["mi"], "05");
        assert!(read_back("{a}{b}", "12").is_none(), "adjacent placeholders are ambiguous");
        assert!(read_back("已选 {n} 项", "Selected: 3").is_none());
        assert!(fill("{missing}", &values).is_none());
        assert_eq!(pieces("{{x}} {}").unwrap(), vec![Piece::Lit("{x} ".into()), Piece::Arg("0".into())]);
    }

    /// 译文只能用中文模板里有的占位符，否则每次都会回落到英文。
    #[test]
    fn translations_only_use_their_templates_placeholders() {
        let keys = |s: &str| -> Vec<String> {
            pieces(s)
                .unwrap_or_else(|| panic!("bad template {s:?}"))
                .into_iter()
                .filter_map(|p| match p {
                    Piece::Arg(k) => Some(k),
                    Piece::Lit(_) => None,
                })
                .collect()
        };
        for (key, zh) in table(Lang::Zh) {
            let have = keys(zh);
            for lang in Lang::ALL {
                let Some(tr) = table(lang).get(key) else { continue };
                for placeholder in keys(tr) {
                    assert!(
                        have.contains(&placeholder),
                        "{lang:?} {key} uses {{{placeholder}}}, which the Chinese template lacks"
                    );
                }
            }
        }
    }

    /// 五个语言包都要能读出来，且键集合一致。
    #[test]
    fn language_packs_load() {
        let zh = table(Lang::Zh);
        assert!(!zh.is_empty(), "zh 语言包为空");
        for lang in Lang::ALL {
            assert_eq!(table(lang).len(), zh.len(), "{lang:?} 的键数量与 zh 不一致");
        }
    }

    /// 源码里两种写法都要能查到：直接给键，或给中文原文。
    #[test]
    fn keys_and_chinese_resolve_alike() {
        let (key, zh_text) = table(Lang::Zh).iter().next().map(|(k, v)| (*k, *v)).unwrap();
        assert_eq!(lookup(Lang::Zh, key), Some(zh_text), "键要能查到中文");
        assert_eq!(lookup(Lang::Zh, zh_text), Some(zh_text), "中文原文要能查到自己");
        let ja = table(Lang::Ja).get(key).copied().unwrap();
        assert_eq!(lookup(Lang::Ja, key), Some(ja));
        assert_eq!(lookup(Lang::Ja, zh_text), Some(ja), "中文原文要能反查到译文");
    }
}
