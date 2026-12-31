use crate::{
    day::Day,
    learning,
    model::{Session, Status},
    report,
};
use anyhow::{Context as _, Result, bail, ensure};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
    sync::Arc,
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub fn read_session(input: &Path) -> Result<Session> {
    let file = File::open(input).context("无法打开记录文件")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "请选择不超过 64 MB 的记录文件"
    );
    let mut json = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut json)?;
    ensure!(json.len() as u64 <= MAX_BYTES, "输入文件超过 64 MB");
    Session::from_json(&json)
}

fn write_new<T>(path: &Path, write: impl FnOnce(&mut dyn Write) -> Result<T>) -> Result<T> {
    ensure!(!path.try_exists()?, "请选择一个新的文件名，原文件已保留");
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("无效的导出目录")?)?;
    let value = {
        let mut writer = BufWriter::new(&mut temp);
        let value = write(&mut writer)?;
        writer.flush()?;
        value
    };
    temp.as_file().sync_all()?;
    // 目标可能在写入期间出现。PersistError 持有临时明文，传播错误前先释放文件。
    temp.persist_noclobber(path)
        .map_err(std::io::Error::from)
        .context("请选择一个新的文件名，原文件已保留")?;
    Ok(value)
}

pub fn export(path: &Path, bytes: &[u8]) -> Result<()> {
    write_new(path, |out| Ok(out.write_all(bytes)?))
}

fn check_history(sessions: &[Arc<Session>]) -> Result<()> {
    let mut ids = BTreeSet::new();
    for s in sessions {
        s.validate()?;
        ensure!(s.status != Status::Recording, "请先结束记录");
        ensure!(ids.insert(&s.id), "请移除重复的会话");
    }
    Ok(())
}

pub fn export_dataset(output: &Path, sessions: &[Arc<Session>]) -> Result<usize> {
    check_history(sessions)?;
    write_dataset(output, sessions)
}

fn write_dataset(output: &Path, sessions: &[Arc<Session>]) -> Result<usize> {
    write_new(output, |out| {
        let count = learning::write_dataset(sessions, out)?;
        ensure!(count > 0, "没有可以训练的行为样本");
        Ok(count)
    })
}

pub fn compress_file(input: &Path, output: &Path) -> Result<()> {
    export(output, report::markdown(&read_session(input)?).as_bytes())
}

fn history(inputs: &[OsString]) -> Result<Vec<Arc<Session>>> {
    let mut sessions = inputs
        .iter()
        .map(|path| read_session(path.as_ref()).map(Arc::new))
        .collect::<Result<Vec<_>>>()?;
    check_history(&sessions)?;
    report::sort_history(&mut sessions);
    Ok(sessions)
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    write_new(path, |out| Ok(serde_json::to_writer_pretty(out, value)?))
}

const USAGE: &str = "用法
  validate <记录.json>
  compress <记录.json> <摘要.md>
  review <YYYY-MM-DD> <回顾.md> <记录1.json> [记录2.json ...]
  profile <画像.json> <记录1.json> [记录2.json ...]
  predict <预测.json> <记录1.json> [记录2.json ...]
  dataset <训练.jsonl> <记录1.json> [记录2.json ...]";

pub fn command(args: &[OsString]) -> Result<String> {
    match args {
        [cmd] if cmd == "--help" || cmd == "-h" => Ok(USAGE.to_string()),
        [cmd, input] if cmd == "validate" => {
            let s = read_session(input.as_ref())?;
            Ok(format!(
                "协议 v{} · {} · {} 个节点 · {}",
                s.schema_version,
                s.device.label(),
                s.nodes.len(),
                s.id
            ))
        }
        [cmd, input, output] if cmd == "compress" => {
            compress_file(input.as_ref(), output.as_ref())?;
            Ok("已生成 Markdown 摘要".into())
        }
        [cmd, date, output, inputs @ ..] if cmd == "review" && !inputs.is_empty() => {
            let date = date
                .to_str()
                .context("日期格式无效")?
                .parse::<chrono::NaiveDate>()
                .context("请使用 YYYY-MM-DD 日期")?;
            let sessions = history(inputs)?;
            let day = Day::build(&sessions, date);
            ensure!(!day.entries.is_empty(), "当天没有记录");
            export(output.as_ref(), day.markdown(&sessions).as_bytes())?;
            Ok(format!(
                "已生成 {date} 的回顾，共 {} 个节点",
                day.entries.len()
            ))
        }
        [cmd, output, inputs @ ..] if cmd == "profile" && !inputs.is_empty() => {
            let sessions = history(inputs)?;
            let profile = report::Profile::build(&sessions);
            write_json(output.as_ref(), &profile)?;
            Ok(format!("已汇总 {} 个标签", profile.tag_index.len()))
        }
        [cmd, output, inputs @ ..] if cmd == "predict" && !inputs.is_empty() => {
            let sessions = history(inputs)?;
            let model = learning::BehaviorModel::train(&sessions);
            let predictions = model.predictions(chrono::Local::now().date_naive());
            write_json(output.as_ref(), &predictions)?;
            Ok(format!(
                "已生成 {} 个下一步候选和 {} 个今日候选",
                predictions.next_activity.items.len(),
                predictions.daily_activities.items.len()
            ))
        }
        [cmd, output, inputs @ ..] if cmd == "dataset" && !inputs.is_empty() => {
            let sessions = history(inputs)?;
            let count = write_dataset(output.as_ref(), &sessions)?;
            Ok(format!("已写入 {count} 条 JSONL 训练样本"))
        }
        _ => bail!(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_racing_destination_never_leaves_plaintext_even_while_the_error_is_alive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("导出.md");
        let error = write_new(&path, |writer| {
            writer.write_all(b"private sample")?;
            std::fs::write(&path, b"other owner")?;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(std::fs::read(&path).unwrap(), b"other owner");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(error.to_string().contains("原文件已保留"));
    }

    #[test]
    fn existing_outputs_are_rejected_before_any_sensitive_bytes_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        std::fs::write(&path, b"unchanged").unwrap();
        let result: Result<()> = write_new(&path, |_| panic!("export must not start"));
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"unchanged");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_partial_write_is_discarded_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dataset.jsonl");
        let result: Result<()> = write_new(&path, |out| {
            out.write_all(&[9; 16_384])?;
            bail!("模拟写入失败")
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
