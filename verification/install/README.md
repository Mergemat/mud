# Portable installation checks

On macOS, use Python 3.9+, Command Line Tools and an existing release executable at `target/release/wave`. Run from the project root.

```sh
python3 verification/install/test_install.py
```

The tests run `scripts/install.py --built --portable` with temporary prefixes, home directories and workspaces. The child processes have no inherited `WAVE_*` settings. The suite needs no network, JUCE, native plugin build or user installation. It compiles one tiny offline render kernel using the system C++ compiler.

Checks cover the exact executable and guide file inventory, release checksums, reinstall, upgrades alongside unrelated commands and documents, relocation, command output and checkout path leaks. They start the embedded MCP and LSP services and render 1,200 audio frames. Collision cases cover modified or untracked files, malformed receipts, legacy runtimes and redirected paths. For rollback, a copy of the production installer stages a simulated release whose doctor returns failure after the new guide is in place. Both a fresh prefix and a prior installation are tested.

The tests leave the user's real home directory and shell configuration alone. They cover the portable installer only. SDK installation and full plugin builds use separate checks.
