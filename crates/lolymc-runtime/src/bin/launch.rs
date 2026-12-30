fn main() -> lolymc_runtime::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, id, root, java, name, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: launch check|dry-run|play VERSION ROOT JAVA NAME [--loader KIND:VERSION]"
                .into(),
        );
    };
    let loader = match rest {
        [] => None,
        [flag, value] if flag == "--loader" => Some(value.parse()?),
        _ => return Err("expected --loader KIND:VERSION".into()),
    };
    lolymc_runtime::launch::launch_with_loader(mode, id, root, java, name, loader)
}
