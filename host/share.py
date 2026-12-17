"""Wave's private JUCE package and AppleClang object cache.

The product and every wrapper still have independent CMake/Ninja builds.
Only unmodified JUCE module sources may pass through this launcher.
"""
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


@contextmanager
def locked(path):
    with path.open("a") as fd:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield


def tree_digest(root):
    """Hash paths and contents even when a checkout preserves timestamps."""
    digest = hashlib.sha256()

    def visit(directory):
        with os.scandir(directory) as entries:
            for entry in sorted(entries, key=lambda e: e.name):
                if entry.name == ".git":
                    continue
                digest.update(os.fsencode(entry.name) + b"\0")
                if entry.is_dir():
                    if entry.is_symlink():
                        raise ValueError(f"Cannot snapshot linked JUCE directory {entry.path}")
                    digest.update(b"D")
                    visit(entry.path)
                    digest.update(b"\0")
                else:
                    with open(entry.path, "rb") as source:
                        digest.update(b"F" + hashlib.sha256(source.read()).digest())

    visit(root)
    return digest.hexdigest()


def tool(binary):
    path = Path(binary).resolve(strict=True)
    info = path.stat()
    return str(path), info.st_size, info.st_ino, info.st_ctime_ns


def signature(source):
    settings = ("CC CXX OBJC OBJCXX CFLAGS CXXFLAGS OBJCFLAGS OBJCXXFLAGS CPPFLAGS LDFLAGS "
                "SDKROOT DEVELOPER_DIR CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH "
                "MACOSX_DEPLOYMENT_TARGET CMAKE_TOOLCHAIN_FILE CMAKE_OSX_ARCHITECTURES ARCHFLAGS")
    environment = {name: os.environ.get(name) for name in settings.split()}
    binaries = [tool(shutil.which(name)) for name in ("cmake", "ninja")]
    try:
        sdk = subprocess.check_output(["xcrun", "--sdk", "macosx", "--show-sdk-build-version"], text=True)
        clang = subprocess.check_output(["xcrun", "--sdk", "macosx", "--find", "clang"], text=True).strip()
    except subprocess.CalledProcessError as error:
        raise ValueError("Cannot identify Apple's C++ compiler and macOS SDK") from error
    key = [2, tree_digest(source), environment, binaries, tool(clang), sdk, platform.machine(), platform.release()]
    return hashlib.sha256(json.dumps(key).encode()).hexdigest()


def sdk(source, native, run):
    """Create a relocatable JUCE package once. Install only inside Wave's cache."""
    root = native / "shared-v1"
    root.mkdir(exist_ok=True)
    key = signature(source)
    dest = root / key
    package = dest / "sdk"
    record = dest / "sha256"
    with locked(root / (key + ".lock")):
        if not dest.exists():
            with tempfile.TemporaryDirectory(dir=root, prefix="prepare-") as temp:
                build = Path(temp) / "helper"
                stage = Path(temp) / "export"
                private = stage / "sdk"
                run("cmake", "-S", source, "-B", build, "-G", "Ninja",
                    "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0",
                    f"-DCMAKE_INSTALL_PREFIX={private}")
                # The upstream JUCEConfig imports this helper on every platform.
                run("cmake", "--build", build, "--target", "juce_lv2_helper")
                run("cmake", "--install", build, "--prefix", private)
                if signature(source) != key:
                    raise ValueError("JUCE changed during configuration. Retry the build.")
                (stage / "sha256").write_text(tree_digest(private))
                os.rename(stage, dest)
        elif (not record.is_file() or not package.is_dir()
              or tree_digest(package).encode() != record.read_bytes()):
            # Other products may still be reading this SDK. Never replace a
            # published package underneath a running CMake or Ninja command.
            raise ValueError(f"Damaged JUCE cache. After builds finish, remove {dest} and retry.")
        configs = list(package.glob("lib/cmake/JUCE-*/JUCEConfig.cmake"))
        if len(configs) != 1:
            raise ValueError(f"Expected one private JUCE package in {package}")
    return configs[0].parent, root / "objects"


# These definitions vary with the product. Their values stay in the actual
# preprocessor command and in its digest whenever they affect this source.
IDENTITY = frozenset("AAXIdentifier ARADocumentArchiveID ARAFactoryID AUExportPrefix "
                     "AUExportPrefixQuoted CFBundleIdentifier Desc Manufacturer Name PluginCode".split())


def eligible(modules, cmd):
    """Accept only plain single-architecture AppleClang/Ninja release commands."""
    source = Path(cmd[-1])
    if (source.parent.parent != modules or not source.parent.name.startswith("juce_")
            or source.parent.name == "juce_audio_plugin_client" or source.name in
            ("juce_gui_basics.mm", "juce_audio_devices.mm", "juce_core_CompilationTime.cpp")):
        return False  # product, wrapper, name-dependent and timestamped sources
    if (len(cmd) < 10 or cmd[-9] != "-MD"
            or cmd[-8::2] != ["-MT", "-MF", "-o", "-c"]
            or not cmd[-3].endswith(".o") or cmd[-7] != cmd[-3] or cmd[-5] != cmd[-3] + ".d"):
        return False
    # Unknown flags (PCH, modules, debug info, response files, custom plugins,
    # etc.) can affect codegen or request side outputs. Compile them normally.
    flags = iter(cmd[1:-9])
    for flag in flags:
        if flag in ("-arch", "-isysroot", "-x"):
            if not next(flags, None):
                return False
        elif flag not in ("-O3", "-fPIC", "-fvisibility=hidden", "-fvisibility-inlines-hidden",
                          "-std=gnu++17", "-mmacosx-version-min=12.0") and not flag.startswith(("-D", "-I")):
            return False
    return cmd.count("-arch") <= 1


def normalize(arg):
    if arg.startswith("-DJucePlugin_") and arg[len("-DJucePlugin_"):].partition("=")[0] in IDENTITY:
        return arg.partition("=")[0]
    if arg.startswith("-I") and Path(arg[2:]).name in ("JuceLibraryCode", "generated"):
        return "-I" + Path(arg[2:]).name
    return arg


def launch(cache, modules, cmd):
    if not eligible(modules, cmd):
        os.execv(cmd[0], cmd)
    output = Path(cmd[-3])
    digest = hashlib.sha256(json.dumps([1, tool(cmd[0]), list(map(normalize, cmd))]).encode())
    # Keep -MD/-MF/-MT so even cache hits regenerate the actual Ninja depfile.
    # Never scrub paths or product identity from the expanded translation unit.
    pp = cmd[:-3] + ["-", "-E", cmd[-1]]
    with subprocess.Popen(pp, stdout=subprocess.PIPE) as child:
        while chunk := child.stdout.read(262144):
            digest.update(chunk)
        if child.wait():
            return child.returncode
    key = digest.hexdigest()
    cache.mkdir(parents=True, exist_ok=True)
    dest = cache / key
    obj = dest / "unit.o"
    record = dest / "sha256"
    with locked(cache / (key + ".lock")):
        if (obj.is_file() and record.is_file()
                and hashlib.sha256(obj.read_bytes()).hexdigest().encode() == record.read_bytes()):
            print("Wave reused", Path(cmd[-1]).name, flush=True)
            with tempfile.TemporaryDirectory(dir=output.parent) as temp:
                copy = Path(temp) / output.name
                shutil.copyfile(obj, copy)
                os.replace(copy, output)
            return 0
        if dest.exists():
            shutil.rmtree(dest)
        result = subprocess.run(cmd)
        if result.returncode == 0:
            with tempfile.TemporaryDirectory(dir=cache, prefix="compile-") as temp:
                stage = Path(temp)
                shutil.copyfile(output, stage / "unit.o")
                (stage / "sha256").write_text(hashlib.sha256(output.read_bytes()).hexdigest())
                os.rename(stage, dest)
        return result.returncode


if __name__ == "__main__":
    sys.exit(launch(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3:]))
