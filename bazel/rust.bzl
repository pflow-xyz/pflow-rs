"""Shared shapes for the workspace crates' BUILD files (docs/bazel.md)."""

load("@pflow_rs_crates//:defs.bzl", "aliases", "all_crate_deps")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

# [workspace.package] version in Cargo.toml: rules_rust sets CARGO_PKG_VERSION
# from it, and the contract manifests carry it. //bazel:version_test holds the
# two equal.
WORKSPACE_VERSION = "0.12.1"

# Tests read their fixtures through env!("CARGO_MANIFEST_DIR"). rules_rust
# bakes the compile action's (sandboxed, since removed) directory into it, so
# point it at the package relative to the test's working directory, the
# workspace root of its runfiles, where the declared data is.
def _manifest_dir():
    return {"CARGO_MANIFEST_DIR": native.package_name()}

def workspace_crate(name, deps = [], compile_data = [], **kwargs):
    """The crate's library (src/lib.rs), its unit tests (:unit_test) and the
    target name the crate has in Cargo (pflow-core -> //crates/pflow-core).

    Args:
      name: the library's crate name (pflow_core).
      deps: workspace (path) deps; crates.io deps come from Cargo.lock.
      compile_data: files include_str!/include_bytes! read.
      **kwargs: passed to the unit-test target (data, ...).
    """
    rust_library(
        name = name,
        srcs = native.glob(["src/**/*.rs"]),
        aliases = aliases(),
        compile_data = compile_data,
        version = WORKSPACE_VERSION,
        deps = deps + all_crate_deps(normal = True),
        proc_macro_deps = all_crate_deps(proc_macro = True),
        visibility = ["//visibility:public"],
    )
    rust_test(
        name = "unit_test",
        crate = ":" + name,
        version = WORKSPACE_VERSION,
        aliases = aliases(normal_dev = True, proc_macro_dev = True),
        deps = all_crate_deps(normal_dev = True),
        proc_macro_deps = all_crate_deps(proc_macro_dev = True),
        rustc_env = _manifest_dir(),
        **kwargs
    )

def integration_test(name, crate, deps = [], data = [], **kwargs):
    """tests/<name>.rs as its own test binary, as cargo builds it, named
    :<name>_test.

    Args:
      name: the file's stem.
      crate: the crate under test (":pflow_cel").
      deps: other workspace crates it uses (dev-dependencies by path).
      data: the fixtures it reads.
      **kwargs: passed to rust_test.
    """
    rust_test(
        name = name + "_test",
        srcs = ["tests/%s.rs" % name] + native.glob(["tests/common/**/*.rs"]),
        crate_root = "tests/%s.rs" % name,
        version = WORKSPACE_VERSION,
        aliases = aliases(normal_dev = True, proc_macro_dev = True),
        data = data,
        deps = [crate] + deps + all_crate_deps(normal = True, normal_dev = True),
        proc_macro_deps = all_crate_deps(proc_macro = True, proc_macro_dev = True),
        rustc_env = _manifest_dir(),
        **kwargs
    )

def example_binary(name, crate, deps = [], **kwargs):
    """examples/<name>.rs as a binary (a Bazel tool), named :<name>."""
    rust_binary(
        name = name,
        srcs = ["examples/%s.rs" % name],
        version = WORKSPACE_VERSION,
        aliases = aliases(normal_dev = True, proc_macro_dev = True),
        deps = [crate] + deps + all_crate_deps(normal = True, normal_dev = True),
        proc_macro_deps = all_crate_deps(proc_macro = True, proc_macro_dev = True),
        visibility = ["//visibility:public"],
        **kwargs
    )
