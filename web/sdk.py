"""Install the pinned WebAssembly compiler in Wave's private development cache."""

from hashlib import sha256
from pathlib import Path
import platform
import subprocess
import sys
import tempfile


CACHE = (Path(__file__).resolve().parents[1] / ".tools" / "web").resolve()
# Digests of the official wasi-sdk-27 release archives.
DIGESTS = {
    "arm64-macos": "055c3dc2766772c38e71a05d353e35c322c7b2c6458a36a26a836f9808a550f8",
    "x86_64-macos": "163dfd47f989b1a682744c1ae1f0e09a83ff5c4bbac9dcd8546909ab54cda5a1",
    "arm64-linux": "4cf4c553c4640e63e780442146f87d83fdff5737f988c06a6e3b2f0228e37665",
    "x86_64-linux": "b7d4d944c88503e4f21d84af07ac293e3440b1b6210bfd7fe78e0afd92c23bc2",
}


def archive_tool(name, executable, url, expected):
    destination = CACHE / name
    tool = destination / executable
    if tool.is_file():
        return tool
    print(f"Wave preview: downloading {name} into {CACHE}", file=sys.stderr)
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="download-") as temp:
        archive = Path(temp) / "sdk.tar.gz"
        subprocess.run(["curl", "-q", "-fsSL", "--proto", "=https", "--retry", "3",
                        "--connect-timeout", "30", "-o", archive, url], check=True)
        digest = sha256()
        with archive.open("rb") as data:
            for chunk in iter(lambda: data.read(1024 * 1024), b""):
                digest.update(chunk)
        if digest.hexdigest() != expected:
            raise RuntimeError(f"SHA-256 mismatch for {name}. Refusing to install.")
        stage = Path(temp) / "unpacked"
        stage.mkdir()
        subprocess.run(["tar", "-xzf", archive, "--strip-components=1", "-C", stage], check=True)
        if not (stage / executable).is_file():
            raise RuntimeError(f"missing {executable} in {name}")
        try:
            stage.rename(destination)
        except OSError:
            if not tool.is_file():  # Another build may have finished first.
                raise
    return tool


def compiler():
    machine = platform.machine().replace("aarch64", "arm64")
    system = platform.system().lower().replace("darwin", "macos")
    host = f"{machine}-{system}"
    if host not in DIGESTS:
        raise RuntimeError(f"no pinned WASI SDK for {host}")
    name = f"wasi-sdk-27.0-{host}"
    url = f"https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-27/{name}.tar.gz"
    return archive_tool(name, "bin/clang++", url, DIGESTS[host])


if __name__ == "__main__":
    print(compiler())
