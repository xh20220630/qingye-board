fn main() -> anyhow::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    println!("{}", qingye_activity_core::files::command(&args)?);
    Ok(())
}
