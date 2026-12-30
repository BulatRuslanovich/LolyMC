fn main() -> lolymc_runtime::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, id, root, java, name] = args.as_slice() else {
        return Err("usage: launch check|dry-run|play VERSION ROOT JAVA NAME".into());
    };
    lolymc_runtime::launch::launch(mode, id, root, java, name)
}
