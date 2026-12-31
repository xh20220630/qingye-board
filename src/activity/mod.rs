mod app;
mod capture;
mod checkpoint;
mod classify;
mod controls;
mod evidence;
mod ocr;
#[cfg(all(debug_assertions, feature = "workspace-tests"))]
mod preview;
mod projects;
mod screen;
mod storage;
use qingye_activity_core::{model, report, timeline};
mod view;
mod worker;

#[cfg(test)]
mod tests;

pub(crate) fn run() {
    if let Err(error) = execute() {
        eprintln!("{error:#}");
        drop(error);
        std::process::exit(1);
    }
}

fn execute() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args = match args.as_slice() {
        [mode, tail @ ..] if mode == "--activity" => tail,
        args => args,
    };
    #[cfg(all(debug_assertions, feature = "workspace-tests"))]
    if matches!(args, [command] if command=="preview") {
        return preview::show();
    }
    if !args.is_empty() {
        println!("{}", qingye_activity_core::files::command(args)?);
        return Ok(());
    }
    app::launch().map_err(|error| error.context("青野足迹启动失败"))
}
