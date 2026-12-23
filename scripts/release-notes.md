Forgram is an independent Linux tool for Ford diagnostics and As-Built programming, built with respect for the FORScan team and their decades of work. It covers a smaller set of vehicles and includes 28 shortcuts, a desktop app, a CLI and an offline simulator.

### Install without Rust

Download **both** the Linux x86_64 `.tar.gz` archive and its `.sha256` file below. The automatic **Source code** downloads do not contain binaries. In the download directory, run the following commands.

```bash
sha256sum -c forgram-@TAG@-linux-x86_64.tar.gz.sha256 &&
tar -xzf forgram-@TAG@-linux-x86_64.tar.gz &&
cd forgram-@TAG@-linux-x86_64 &&
./install.sh
```

Open **Forgram** from your application menu or run `~/.local/bin/forgram`. Try an offline scan with `~/.local/bin/forgram-cli --sim bronco scan`.

Requires x86-64 Linux with glibc 2.35 or newer and libudev. The desktop app uses Wayland or X11 and OpenGL. The installer writes to your home directory and does not change USB permissions.

**Hardware and safety** — Built around the Vgate vLinker FS USB. Other adapters may need code changes. CAN-FD-only modules are out of reach with this adapter. Verify compatibility and back up your module configuration before writing. Simulator tests do not establish real vehicle compatibility.

[Vehicle profiles and USB setup](https://github.com/dsskaggs-ai/forgram#readme) · [MITNC-1.0 license with Anthropic exclusion](https://github.com/dsskaggs-ai/forgram/blob/@TAG@/LICENSE)
