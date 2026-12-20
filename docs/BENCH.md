# Benchmarking MUD

Use Python 3.9 or later and an existing **release** MUD executable from this
checkout. The harness uses the Python standard library. Native rendering needs
the C++ compiler used by MUD, normally `clang++`. The script uses a temporary
kernel cache and writes one JSON document to stdout. It leaves the regular
cache, plugin directories and system settings alone.

From the repository root, check the setup with a short smoke run.

```sh
python3 verification/bench.py --mud target/release/mud --smoke
```

This checks the two processing modes on Parallax and Trim at 48 kHz with
128-frame buffers. Its 64 timed callbacks per case and one pass are for testing
the harness. For publishable numbers, close other CPU-intensive jobs, let the
machine settle, keep power settings consistent and run the complete matrix.

```sh
python3 verification/bench.py --mud target/release/mud \
  --iterations 20000 --repeat 3 > mud-bench.json
```

Pass the built binary directly. The repository launcher can trigger a build.
Keep the executable and example files unchanged until the run completes.
`--mud` defaults to the checkout's `target/release/mud`. The script runs
subprocesses sequentially. It does not install or package plugins.

For one plugin use `mud bench Sound.mud --rate 48000 --block 128 --automate`.
At these settings a block has 2.67 ms. Check the 99.9th percentile and
deadline misses alongside the mean. These timings cover the stereo kernel.
Measure the packaged plugin with its editor open to include host and display
costs. Reproduce a multi-instance load with the [host harness](../verification/host/CHAIN.md).
