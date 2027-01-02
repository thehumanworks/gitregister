"""Build and test the native flake output without copying it out of the Nix store."""

def _nix_package(ctx):
    package = ctx.actions.declare_symlink(ctx.label.name)
    # The status command evaluates the real Git checkout, not Bazel's symlink tree.
    # The .drv includes all source, toolchain and test inputs selected by flake.nix.
    ctx.actions.run(
        executable = ctx.file.builder,
        arguments = [ctx.info_file.path, package.path],
        inputs = [ctx.info_file],
        outputs = [package],
        mnemonic = "NixBuild",
        progress_message = "Building and checking %{label} in Nix",
        use_default_shell_env = True,
        execution_requirements = {"local": "1"},
    )
    return [DefaultInfo(files = depset([package]))]

nix_package = rule(
    implementation = _nix_package,
    attrs = {"builder": attr.label(allow_single_file = True, mandatory = True)},
)

def _installed_test(ctx):
    runner = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = runner, target_file = ctx.file.runner, is_executable = True)
    return [DefaultInfo(
        executable = runner,
        runfiles = ctx.runfiles(
            files = [ctx.file.package],
            symlinks = {"status": ctx.info_file},
        ),
    )]

installed_test = rule(
    implementation = _installed_test,
    test = True,
    attrs = {
        "package": attr.label(allow_single_file = True, mandatory = True),
        "runner": attr.label(allow_single_file = True, mandatory = True),
    },
)
