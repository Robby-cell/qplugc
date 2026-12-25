# Q-SYS tools in Rust

**Unofficial project.** This independent project is not affiliated with, endorsed by, sponsored by, or supported by QSC, LLC, QSC Audio Products LLC, Q-SYS, or their affiliates. We use the QSC and Q-SYS names to identify the products these tools are designed to work with. All trademarks belong to their respective owners.

Use `qplugc` to compile Lua source into Q-SYS plugins, package them, and install them for Q-SYS Designer. The package also includes five compatibility commands for existing build scripts. All six binaries run without .NET.

## Try the example

The [demo](examples/demo/qsys.toml) runs without hardware and installs into `examples/demo/local-documents/`. Run these commands from the extracted Linux bundle. If you [build from source](#build-and-test), run them from the repository root with `QSYS=./target/release/qplugc`.

```sh
QSYS=${QSYS:-./target/release/qplugc}
PROJECT=examples/demo/qsys.toml
"$QSYS" -c "$PROJECT" compile --check
"$QSYS" -c "$PROJECT" prepare
"$QSYS" -c "$PROJECT" compile
"$QSYS" -c "$PROJECT" package
"$QSYS" -c "$PROJECT" deploy
```

All paths below are relative to `examples/demo/`.

| Command | Result |
|---|---|
| `compile --check` | Validates the project in memory without writing files. |
| `prepare` | Updates `info.lua` in place and increments the development version on each run. |
| `compile` | Writes the expanded Lua code to `dist/Demo.qplug`. |
| `package` | Encrypts the compiled plugin and writes `dist/Demo.qplugx2`. |
| `deploy` | Copies the plain `.qplug` into the demo's local Designer plugins folder. |

Use `--force` with `compile`, `package`, or `deploy` to replace an existing output.

## Build and test

Use a current Rust toolchain with edition 2024 support, Cargo, a C compiler and CMake for AWS-LC. Dependencies are pinned in Cargo.lock. Cargo needs registry access on first build unless the crates are cached.

```sh
cargo build --release --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
```

## Configuration

Use `qplugc compile examples/demo/qsys.toml` to build the example. Both `compile` and `build` accept a positional `.toml` project file. For any command, you can pass the project with `-c path/to/qsys.toml`. Flags override TOML. TOML paths resolve against the file's directory. Command-line paths resolve against the working directory. Unknown settings produce an error. See [the example](examples/demo/qsys.toml) and run `qplugc <command> --help` for flags.

| Section | Settings and defaults |
|---|---|
| compile | input is required unless supplied on the command line. output defaults to the input with a .qplug extension. root defaults to the input directory. comments defaults to false. max_depth defaults to 64, with range 1–128. line_endings accepts native, lf, crlf or preserve. |
| package | input defaults to the configured compile artifact. mode defaults to core-and-emulate. output defaults to .qplugx for legacy or .qplugx2 for other modes. |
| prepare | info defaults to info.lua. bump accepts none (default), major, minor, fix or dev. Uses line-based, double-quoted BuildVersion and Id assignments. Even with none, it replaces an Id placeholder and normalizes to CRLF. |
| deploy | input defaults to the configured compile artifact. documents selects the Documents root. Fallbacks are QSYS_DOCUMENTS, then Windows MyDocuments via PowerShell or $HOME/Documents. |

The five package modes are legacy, core-only, core-and-emulate, core-only-v3 and core-and-emulate-v3. The original PascalCase spellings work too. Modern modes require the literal runtime marker `if Controls then`. Each command runs one stage. Package and deploy read an existing artifact. If you override the compiler output on the command line, pass that path to subsequent commands too.

```sh
qplugc compile main.lua --comments --line-endings lf -o build/MyPlugin.qplug
qplugc package build/MyPlugin.qplug -m core-only-v3
qplugc deploy build/MyPlugin.qplug --documents ./staging
qplugc uuid
```

Compilation expands Lua include directives recursively and then encodes assets. Both resolve from the same root. It rejects missing or out-of-root files and recursive includes. The preserve option skips final line-ending normalization. Expanded include lines use platform endings. Use `--check` to expand in memory. Signing requires an explicit `--signing-key PATH` pointing to your own RSAKeyValue XML file. No private keys are included.

Writes use a temporary file beside the destination and a final rename. Existing symlink destinations are rejected. The compiler checks output aliases against the entry file, included files, assets and signing key. Treat project files and their destinations as trusted local inputs.

## Compatibility commands

| Command | Purpose |
|---|---|
| `PLUGCC` | Compile a plugin using legacy positional flags and include handling. |
| `plugin_tool` | Package a plugin using the legacy `encrypt` command. |
| `uuidgen` | Print a new UUID. |
| `compile_plugin` | Prepare `info.lua` in the current directory. |
| `copy_plugin` | Copy a compiled plugin to the Designer plugins folder. |

Compatibility commands can overwrite existing outputs. The `plugin_tool` help lists `sign`, `decrypt`, and `verify` for compatibility. For signing, use `qplugc compile --signing-key PATH`.

## License

The project's original code and documentation are available under the [MIT License](LICENSE). Third-party materials, including the public keys from the original plugin tool, remain subject to their respective owners' rights. The original assembly metadata credits QSC Audio Products LLC (2019) and QSC, LLC (2026). The project grants no rights to QSC or Q-SYS trademarks.
