# Portable installation checks

On macOS, use Python 3.9+, Command Line Tools and an existing release executable at `target/release/mud`. Run from the project root.

```sh
python3 verification/install/test_install.py
```

The tests run `mud self-install` and `mud self-install --prefix DIR` with temporary prefixes, home directories and workspaces. The child processes have no inherited `MUD_*` settings. The suite needs no network, JUCE, native plugin build or user installation. It compiles one tiny offline render kernel using the system C++ compiler.

Checks cover the exact executable and skill file inventory, release checksums, reinstall, upgrades alongside unrelated commands and documents, relocation, command output and checkout path leaks. They start the embedded language server and render 1,200 audio frames. Collision cases cover modified or untracked files, malformed receipts and redirected paths. The Rust installer unit test simulates a failed self-check after publication. Both a fresh prefix and a prior installation are tested.

The tests leave the user's real home directory and shell configuration alone. They verify the shared user directory, legacy migration and portable prefixes. The guide and command catalog also run from a standalone binary. SDK installation and full plugin builds use separate checks.
