//! Windows 单条命令长度有限。Cargo 会把包含数百个 -L 的 rustc 调用整体写入
//! 临时响应文件，但 dx 0.7.10 只从命令行捕获 --crate-name，且补丁编译会重放
//! 这条命令。将纯搜索路径保存在构建目录，保留其余参数及顺序供 dx 读取。
use anyhow::{Context, Result};
use std::{env, fs, path::Path, process::Command};

pub fn forward() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if let Some(dir) = env::var_os("DX_RUSTC")
        && args.first().is_some_and(|arg| {
            arg.starts_with('@')
                || Path::new(arg)
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("dx.exe"))
        })
    {
        for index in 0..args.len() {
            let Some(path) = args[index].strip_prefix('@') else {
                continue;
            };
            let raw = fs::read_to_string(path).context("读取 Cargo 响应文件")?;
            let lines: Vec<_> = raw.lines().collect();
            // 只处理工作区内由 dx 包装的编译，不改变普通依赖或探测命令。
            if let Some(name) = lines
                .windows(2)
                .find(|pair| pair[0] == "--crate-name")
                .map(|pair| pair[1])
            {
                if name != "___" && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    let file = Path::new(&dir).join(format!("{name}.search-paths"));
                    let (expanded, paths) = separate_paths(&lines, &file);
                    fs::create_dir_all(&dir)?;
                    fs::write(file, paths)?;
                    args.splice(index..=index, expanded);
                }
            }
            break;
        }
    }
    let (program, rest) = args.split_first().context("缺少编译器命令")?;
    let result = Command::new(program).args(rest).status()?;
    std::process::exit(result.code().unwrap_or(1));
}

fn separate_paths(lines: &[&str], file: &Path) -> (Vec<String>, String) {
    let mut paths = String::new();
    let mut args = Vec::new();
    let mut lines = lines.iter().copied();
    while let Some(arg) = lines.next() {
        if arg == "-L" {
            if paths.is_empty() {
                args.push(format!("@{}", file.display()));
            }
            paths.push_str("-L\n");
            paths.push_str(lines.next().unwrap_or_default());
            paths.push('\n');
        } else {
            args.push(arg.to_owned());
        }
    }
    (args, paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx_can_read_the_crate_name_and_reuse_search_paths() {
        let (args, paths) = separate_paths(
            &[
                "--crate-name",
                "gxboard_studio",
                "-L",
                "dependency=a b",
                "-L",
                "native=c",
                "--extern",
                "a=x",
            ],
            Path::new("persistent.args"),
        );
        assert_eq!(
            args,
            [
                "--crate-name",
                "gxboard_studio",
                "@persistent.args",
                "--extern",
                "a=x"
            ]
        );
        assert_eq!(paths, "-L\ndependency=a b\n-L\nnative=c\n");
    }
}
