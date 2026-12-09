<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/sharky-mark-inverse.svg">
  <img src="assets/brand/sharky-mark.svg" width="135" alt="">
</picture>

<h1>sharky</h1>

<p>A Rust shell for your terminal. The same binary can also serve shell sessions to an MCP client.</p>

<p>
  <a href="https://github.com/mafuzyk/sharky-shell/releases"><img src="https://img.shields.io/github/v/release/mafuzyk/sharky-shell?style=flat-square&color=35B8C5&labelColor=09202d" alt="Latest release"></a>
  <a href="https://github.com/mafuzyk/sharky-shell/actions/workflows/rust.yml"><img src="https://img.shields.io/github/actions/workflow/status/mafuzyk/sharky-shell/rust.yml?style=flat-square&color=8CCFA8&labelColor=09202d&label=CI" alt="Rust CI status"></a>
  <a href="https://aur.archlinux.org/packages/sharky-shell-bin"><img src="https://img.shields.io/aur/version/sharky-shell-bin?style=flat-square&color=35B8C5&labelColor=09202d&label=AUR" alt="AUR package version"></a>
</p>

<p><a href="#try-sharky">Try the shell</a> · <a href="#connect-an-mcp-client">Connect an MCP client</a> · <a href="#make-it-yours">Configure the prompt</a></p>

<img src="assets/screenshots/hero-sharky.png" width="860" alt="Sharky highlighting a command at the prompt, checking shell syntax and returning JSON from Code Mode.">

</div>

## Try Sharky

Sharky is in alpha. Open it inside your current terminal first; `exit` gets you back to your usual shell. There’s no need to change your login shell.

**Arch Linux:** if you use paru, install the [prebuilt AUR package](https://aur.archlinux.org/packages/sharky-shell-bin) and start Sharky:

```sh
paru -S sharky-shell-bin
sharky
```

Prefer a source build? [sharky-shell-git](https://aur.archlinux.org/packages/sharky-shell-git) follows the Git repository.

**Nix on x86-64 Linux:** with flakes enabled, run `nix run github:mafuzyk/sharky-shell`. The flake also exports [NixOS](nix/nixos.nix) and [Home Manager](nix/home-manager.nix) modules.

<details>
<summary>Other x86-64 Linux systems: try the binary without installing it</summary>

Run this in a fresh directory. The [v0.1.3 release](https://github.com/mafuzyk/sharky-shell/releases/tag/v0.1.3) includes a static musl binary and a SHA-256 checksum.

```sh
base=https://github.com/mafuzyk/sharky-shell/releases/download/v0.1.3
file=sharky-x86_64-unknown-linux-musl.tar.gz
curl -fsSLO "$base/$file" &&
  curl -fsSLO "$base/$file.sha256" &&
  sha256sum -c "$file.sha256" &&
  tar -xzf "$file" sharky &&
  ./sharky --version
```

Run `./sharky` for an interactive session. The examples below use `sharky` on your PATH; use `./sharky` instead if you kept the binary here.

</details>

### At the prompt

Run this once, then start typing it again. At the end of the line, **Right** accepts the rest of the suggestion. Sharky shares history across terminals and skips path-based suggestions when the file is gone.

```sh
printf '%s\n' skate ray shark | wc -l
```

The count is `3`. **Tab** offers completions; after `cd` it offers directories. **Ctrl-R** searches history and **Ctrl-T** finds a file in the current tree. For commands you haven’t run yet, Sharky highlights an unknown command and warns in color when `>` points at an existing file.

To check syntax without running a command, call Sharky from any shell:

```sh
sharky --check -c 'for fish in ray skate; do echo "$fish"; done'
```

A successful check prints nothing. A parse error exits with status `2`. Sharky supports a subset of POSIX and Bash syntax: loops and pipelines work; `coproc` and `declare -n` are partial, and `select` loops are unsupported. See the [compatibility contract](compatibility/CONTRACT.md) before relying on it for an existing script.

## Connect an MCP client

This part is optional. Set your client’s local **stdio** server command to `sharky` (or the absolute path to the binary) and its arguments to `["agent", "--mcp"]`. The client starts Sharky itself. Ask it to call `sharky_capabilities` first to see what the installed version supports.

If you want to see the shape of a result before wiring up a client, try:

```sh
sharky --no-config --json -c 'printf "shoal\n"'
```

The result includes `stdout` with `shoal\n`, empty `stderr`, and a `status` of `0`. Run `sharky capabilities --json` for the supported syntax and tool names, or `sharky agent guide --json` for the protocol guide.

A client can keep a working directory and variables across calls with `sharky_session_open` and `sharky_session_exec`. For a long build log, `sharky_read_capture` retrieves the saved output in pages. In v0.1.3, single-command and session calls can request `output.preview: "diagnostic"` to surface a failed Rust or pytest diagnostic with its original line numbers. [Limits and example request →](rust/README.md#mcp-diagnostic-previews)

**Isolation:** an isolated call gets its own interpreter state, including variables and the current directory. It still shares the filesystem by default. Connect an MCP client only where you intend it to have shell access.

For multi-step work, see [parallel execution](docs/parallel-executor-design.md), [workflows with dependencies](docs/workflow-executor-design.md) and [Code Mode](docs/code-mode-design.md).

## Make it yours

Settings live in `~/.config/sharky/` by default (or under `$XDG_CONFIG_HOME/sharky`; `$SHARKY_CONFIG` overrides the directory). Edit the file you need:

| File | Example | Effect |
| --- | --- | --- |
| `config.sharky` | `set vi on` | Use vi editing in the line editor. |
| `config.sharky` | `alias gs "git status"` | Type `gs` for a Git status check. |
| `theme.sharky` | `style preset catppuccin` | Start from a built-in prompt palette. |

See the annotated [config](rust/examples/config.sharky) and [theme](rust/examples/theme.sharky). If something doesn’t look right, `sharky status` shows the paths it resolved and `sharky doctor` checks the setup.

<details>
<summary>See completion, theming and the agent tools in a terminal</summary>

![A ghost suggestion in the prompt and syntax preflight on the next command.](assets/screenshots/autosuggest-safety.png)

![The config and theme files alongside checks from sharky doctor.](assets/screenshots/declarative-config.png)

![JSON-RPC tools exposed by the native MCP server.](assets/screenshots/native-mcp.png)

![A Code Mode workflow running tasks with dependencies.](assets/screenshots/code-mode-dag.png)

</details>

## Build and test

From the repository root, with Rust 1.85 or newer and a C linker:

```sh
cd rust
cargo build --release --locked
./target/release/sharky --version
cargo test --locked
```

The differential tests use the frozen Ruby version when it’s available. The [contributor guide](CONTRIBUTING.md) explains the oracle and how to run the frozen compatibility fixtures separately. For a deeper look, see the [Rust reference](rust/README.md), [man page](rust/man/sharky.1) and [release history](CHANGELOG.md).

<details>
<summary>Historical startup measurement</summary>

For `0.1.1-alpha`, the project measured a median cold start of **0.75 ms** for Sharky and **0.89 ms** for Bash on the same x86-64 Linux machine. The test ran an empty command 15 times after one warmup with startup configuration disabled. These are figures for that build, not a benchmark of v0.1.3.

</details>

Licensed under [GPL-3.0-only](LICENSE).
