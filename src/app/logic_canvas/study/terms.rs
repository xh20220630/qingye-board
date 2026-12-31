use super::search;
use regex::Regex;
use std::sync::OnceLock;

// 只向搜索服务发送能从提问中单独切出的短名称。带上下文的句子由提词流程处理。
pub(super) fn direct(question: &str) -> Option<Vec<String>> {
    static FORM: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    static SENSITIVE: OnceLock<Regex> = OnceLock::new();
    let question = question.trim();
    if question.is_empty()
        || question.chars().count() > 128
        || question.chars().any(char::is_control)
    {
        return None;
    }
    let sensitive = SENSITIVE.get_or_init(|| Regex::new(concat!(
        r"(?i)(?:密钥|密码|账号|帐号|邮箱|手机号码|电话|住址|身份证|病历|工号|合同|客户|公司|内部|私有|项目|",
        r"家里|我家|同事|姓名|学号|订单号|手机号|凭据|机密|隐私|",
        r"\b(?:password|secret|token|bearer|private|sk-|account|internal|localhost|user|my|api[ -]?key)\b|",
        r"[@:=/\\_]|[0-9]{5,})"
    )).unwrap());
    if sensitive.is_match(question) {
        return None;
    }
    let form = FORM.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:(?:请问|请|能不能|帮我|我想了解|我想学)\s*)?",
        r"(?:(?:解释|介绍|图解|讲解|讲讲|什么是|为什么会有|为什么需要|为什么会出现)(?:一下)?\s*|(?:what (?:is|are)|explain)\s+)?",
        r"(?P<terms>[^？?。！!\n]+?)(?:分别|各自|都)?",
        r"(?:是什么(?:意思)?|的含义|有什么区别|的区别|怎么理解|的原理|的成因|是怎么产生的|是如何形成的|为什么会出现|是怎么来的)?[？?。！!]*",
        r"(?:\s*请?(?:用|以)(?:同一个|同一|一个|共同的)?(?:日常|生活|具体)?(?:场景|例子)[，, ]*(?:分别)?(?:画图|举例|图解)?(?:讲解|说明|解释)?[。！!？?]*)?$"
    )).unwrap());
    let matched = form.captures(question)?;
    let names = matched.name("terms")?.as_str().trim();
    let sep =
        SEP.get_or_init(|| Regex::new(r"(?i)(?:以及|和|与|、|，|,|\s+(?:and|vs)\s+)").unwrap());
    let mut terms = Vec::<String>::new();
    for name in sep.split(names) {
        let name = search::public_term(name.trim()).ok()?;
        if !is_subject(name) {
            return None;
        }
        if !terms.iter().any(|other| other.eq_ignore_ascii_case(name)) {
            terms.push(name.to_owned());
        }
    }
    (1..=3).contains(&terms.len()).then_some(terms)
}

pub(super) fn shared_setting(question: &str, names: &[String]) -> Option<String> {
    if names.len() < 2 || !(question.contains("同一") || question.contains("共同")) {
        return None;
    }
    // 共同场景还没返回时，让各段从相同的应用目标出发，避免各自挑选互不相干的例子。
    let anchor = names.last()?;
    Some(format!(
        "以「{anchor}」的常见应用或观察地点为例，在图中用同一组对象讲清{}。第一句仍然直接回答问题。",
        names.join("、")
    ))
}

fn is_subject(name: &str) -> bool {
    static FRAGMENT: OnceLock<Regex> = OnceLock::new();
    let fragment = FRAGMENT.get_or_init(|| Regex::new(concat!(
        r"(?i)(?:我|你|他|它|她|他们|这个|那个|这些|那些|那种|以上|下面|前面|另一个|这段|这个词|几个|",
        r"怎么|为什么|什么|如何|能否|一下|讲解|解释|介绍|帮忙|举例|讲讲|具体|请|是不是|入门|是什么意思|",
        r"刚才|上一个|之前|接着|继续|不了解|不懂|不明白|想知道|看不懂|分别|",
        r"^(?:用|从|把|当|在|给|比如|关于|能不能|再|小测|复习|谁)|(?:吗|呢|吧|呀|的时候|有关|之间|里面)$|",
        r"\b(?:you|they|them|it|this|that|why|how|what|please|explain)\b|",
        r"^[李王张刘陈赵黄周杨吴孙徐朱林何高马郭罗郑][\p{Han}]$)"
    )).unwrap());
    let len = name.chars().count();
    (2..=if name.is_ascii() { 48 } else { 20 }).contains(&len)
        && name.split_whitespace().count() <= 5
        && !fragment.is_match(name)
        && !name.split_whitespace().any(|part| {
            part.len() >= 20 && part.is_ascii() && part.chars().any(|c| c.is_ascii_digit())
        })
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
#[test]
fn short_questions_use_literal_topics_without_a_dictionary_or_surrounding_prose() {
    for (q, words) in [
        (
            "月相和潮汐分别是什么？请用同一个日常场景，分别画图讲解。",
            vec!["月相", "潮汐"],
        ),
        ("什么是Transformer架构？", vec!["Transformer架构"]),
        ("内网穿透", vec!["内网穿透"]),
        ("我想了解内网穿透", vec!["内网穿透"]),
        (
            "请讲解一下星际消光、页表和地衣",
            vec!["星际消光", "页表", "地衣"],
        ),
        ("What is aperiodic tiling?", vec!["aperiodic tiling"]),
        ("月相与潮汐", vec!["月相", "潮汐"]),
        ("光合作用和光合作用", vec!["光合作用"]),
        (
            "矩阵乘法和 Softmax 分别是什么？",
            vec!["矩阵乘法", "Softmax"],
        ),
    ] {
        assert_eq!(direct(q).unwrap_or_else(|| panic!("{q}")), words, "{q}");
    }
    let names = direct("链表和浏览器历史记录").unwrap();
    let scene = shared_setting("用同一个场景讲解", &names).unwrap();
    assert!(scene.contains("浏览器历史记录") && scene.contains("链表"));
    assert!(shared_setting("分别是什么", &names).is_none());
    for q in [
        "李明和蒸发是什么",
        "项目 ABC 是什么",
        "光合作用？再讲我家的植物",
        "Softmax 和另一个词",
        "账号 example@site.com",
        "请解释以上三个名词",
        "请从这段话解释海风的成因",
        "我的账号是12345678",
        "光合作用、降水、蒸发、水循环",
        "上一个是什么意思",
        "什么是 sk-live-secret",
        r"C:\notes\私密",
        "用户 123456 的工号",
        "Transformer 入门",
        "二极管和我们的订单号",
        "a@b.com",
        "private TOKEN",
    ] {
        assert!(direct(q).is_none(), "{q}");
    }
}
