#!/usr/bin/env python3
"""Replay the pinned Ship experiment in disposable Linux/amd64 containers."""

import argparse
import hashlib
import json
import platform
import secrets
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SCRATCH = ROOT / ".tools" / "ship"
BASE = "debian@sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc"
SITE = "https://ship-lang.dev"
RELEASE = {
    "build_id": "c22fa7bb3bd2043d531ec18d87b5b1bd",
    "published_utc": "2026-12-15T15:29:01Z",
    "file": "ship-source-acc85d57de4f7fd5359e54c8af2909c8.tar.gz",
    "bytes": 13826866,
    "sha256": "a1982691be991ade62f107800eb9bd8c89b6c8fb98b4f1d3ba29b232903f2720",
    "download": SITE + "/download/",
    "manifest": SITE + "/releases.json",
    "archive": SITE + "/downloads/ship-nightly.tar.gz",
    "checksum": SITE + "/downloads/ship-nightly.tar.gz.sha256",
}


def fetch(url, path):
    subprocess.run(["curl", "-qfsSL", "--proto", "=https", "--proto-redir", "=https",
                    "--retry", "2", "--max-time", "180", "-o", path, url], check=True)


def verified_archive(tmp, saved):
    if saved:
        path = SCRATCH / saved
        if path.resolve().parent != SCRATCH.resolve():
            raise ValueError("Use an archive file directly under .tools/ship")
    else:
        for key in ("manifest", "checksum", "download"):
            fetch(RELEASE[key], tmp / key)
        manifest = json.loads((tmp / "manifest").read_text())
        if manifest["build"] != RELEASE["build_id"]:
            raise SystemExit("Nightly rotated. Supply the recorded archive with --archive NAME "
                             "from .tools/ship. Refusing to run a different build.")
        source, = [a for a in manifest["artifacts"] if a["target"] == "source"]
        checksum = (tmp / "checksum").read_text().split()
        page = (tmp / "download").read_text()
        if (any(source[k] != RELEASE[k] for k in ("file", "bytes", "sha256"))
                or checksum != [RELEASE["sha256"], "ship-nightly.tar.gz"]
                or not all(RELEASE[k] in page for k in ("build_id", "published_utc", "sha256"))):
            raise ValueError("The pinned release, download page, manifest or sidecar disagree")
        path = tmp / "ship-nightly.tar.gz"
        fetch(RELEASE["archive"], path)
    if (path.stat().st_size != RELEASE["bytes"]
            or hashlib.sha256(path.read_bytes()).hexdigest() != RELEASE["sha256"]):
        raise ValueError("Archive size or SHA-256 mismatch")
    return path


def docker(*args, **kwargs):
    return subprocess.run(["docker", *args], check=True, **kwargs)


def output(*args):
    return docker(*args, stdout=subprocess.PIPE).stdout.decode().strip()


def run(archive):
    tag = "wave-ship-" + secrets.token_hex(8)
    deps, runtime, image = tag + "-deps", tag + "-run", tag + ":deps"
    ncpu = min(4, int(output("info", "--format", "{{.NCPU}}")))
    limits = ["--platform", "linux/amd64", "--cpus", str(ncpu), "--memory", "6g",
              "--memory-swap", "6g", "--pids-limit", "384", "--security-opt", "no-new-privileges"]
    # Only package setup gets a network. The build and all measurements run in
    # a new unprivileged container. No bind mounts, Docker socket, or project tree.
    try:
        docker("run", "-d", "--name", deps, *limits, BASE, "sleep", "infinity")
        docker("exec", "-i", deps, "/bin/sh", input=(HERE / "dependencies.sh").read_bytes())
        docker("commit", deps, image)
        docker("rm", "-f", deps)
        docker("run", "-d", "--init", "--name", runtime, *limits, "--pull", "never",
               "--network", "none", "--cap-drop", "ALL", "--user", "10001:10001",
               "--cpuset-cpus", f"0-{ncpu - 1}" if ncpu > 1 else "0", "--ulimit", "core=0",
               "--env", "HOME=/tmp/home", "--env", "XDG_RUNTIME_DIR=/tmp/run",
               "--env", "PATH=/tmp/home/.local/bin:/usr/bin:/bin",
               "--env", "LC_ALL=C.UTF-8", "--env", "TZ=UTC", "--workdir", "/tmp",
               image, "sleep", "infinity")
        config, = json.loads(output("inspect", runtime))
        host = config["HostConfig"]
        if (config["Mounts"] or host["NetworkMode"] != "none"
                or config["Config"]["User"] != "10001:10001" or "ALL" not in host["CapDrop"]):
            raise RuntimeError("Unexpected container isolation")
        with archive.open("rb") as stream:
            docker("exec", "-i", runtime, "sh", "-ec", (HERE / "bootstrap.sh").read_text(),
                   "/tmp/bootstrap.sh", RELEASE["sha256"], stdin=stream, timeout=5400)
        measured = docker("exec", "-i", runtime, "python3", "-",
                          input=(HERE / "measure.py").read_bytes(),
                          stdout=subprocess.PIPE, timeout=2400)
        result = json.loads(measured.stdout)
        result["environment"].update({
            "base_image": BASE, "host_arch": platform.machine(), "platform": "linux/amd64",
            "cpu_limit": host["NanoCpus"] // 10**9, "memory_limit_bytes": host["Memory"],
            "pid_limit": host["PidsLimit"], "network": host["NetworkMode"],
            "host_mounts": len(config["Mounts"]), "user": config["Config"]["User"],
        })
        return {"release": RELEASE, **result}
    finally:
        for name in (runtime, deps):
            subprocess.run(["docker", "rm", "-f", name], stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL)
        if subprocess.run(["docker", "image", "inspect", image], stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL).returncode == 0:
            docker("image", "rm", image)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", metavar="NAME", help="pinned .tar.gz already in .tools/ship/")
    parser.add_argument("--record", action="store_true", help="replace reports/ship.json on success")
    args = parser.parse_args()
    SCRATCH.mkdir(parents=True, exist_ok=True)
    destination = ROOT / "reports" / "ship.json" if args.record else SCRATCH / "replay.json"
    with tempfile.TemporaryDirectory(dir=SCRATCH) as work:
        result = run(verified_archive(Path(work), args.archive))
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(destination)


if __name__ == "__main__":
    main()
