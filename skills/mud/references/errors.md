# MUD Diagnostics Reference

Start with the code and message. Source locations, stage, caret and hints appear when available. Use `--format=compact` for short diagnostics and `--json` for automation. Read `error.code` and `error.message`. CLI usage errors may include `error.usage`. A failed test report carries `cases` and `failed`. The stage column below describes when to investigate each error. Some diagnostics have an empty stage field.

## Compiler codes

| Code | Stage | Raised when | Fix |
|---|---|---|---|
| `BLOCK_COMMENT` | lex | `/* ... */` encountered | Replace with `//` line comments |
| `UNTERMINATED_STRING` | lex | String literal hits newline or EOF without `"` | Close string with `"` on the same line |
| `LEX` | lex | Unexpected character or invalid number literal | Remove unsupported punctuation or fix number |
| `UNIT` | lex / parse / check | Unknown unit suffix, mismatched param literal unit, incompatible arithmetic/comparison/builtin/return/annotation unit | Use case-sensitive `Hz`, `kHz`, `ms`, `s`, `dB`; convert dB with `gain()`, match operand units |
| `PARSE` | parse | Unexpected token, legacy top-level `process {`, plugin header key, param option, `@spectral` key, or state constructor | Check key spelling (hints list valid keys) |
| `UNCLOSED_DELIMITER` | parse | Missing `}`, `)`, or `]` (caret points to opener line) | Add the matching closing delimiter |
| `SYNTAX` | parse | `for`/`while`/`loop`/`const`/`var`, `if` without `else`, or `buffer` inside a body | Use `if cond { a } else { b }`, helper `fn`s, `state line = delay(1s)`, `fn process(x)` |
| `PLUGIN_CODE` | parse / cli | Code is not 4 alnum chars starting with `A-Z` | Use e.g. `code: "Orbt"`, `code: "Mdrv"` |
| `TYPE` | parse / check | Unknown type annotation, stereo/scalar return mismatch, or using an object handle (`ctx`/`bin`/delay) as a scalar | Match return shape (`Float` vs `(l, r)`) or access `.field`/`.method()` |
| `CHOICE` | parse | Choice param has `<2` or `>64` options, or default isn't listed | Declare 2..64 options (`{ Off: 0, On: 1 }`) and match the default name |
| `RANGE` | parse | Param `min >= max`, default outside `min..max`, or negative `smooth` | Fix bounds and default value |
| `BUFFER` | parse | Non-positive or non-ms `delay(...)` capacity | Declare `state line = delay(1s)` with positive `ms`/`s` |
| `INCLUDE` / `INCLUDE_CYCLE` | parse | `use` used in memory-only compile or a resolved file appears twice | Include each file once from disk |
| `UNKNOWN_FN` | check | Call to undeclared function / non-existent built-in | Check `mud guide lang list` or declare `fn name(...) { ... }` |
| `ARITY` | check | Wrong argument count for built-in, method, `fn`, or spectral stage | Match the signature printed in the hint |
| `UNBOUND` | check | Unknown identifier or legacy global (`input`, `samplerate`, `magnitude`, ...) | Fix spelling, add `ctx`/`midi`/`bin` param, or follow migration hint |
| `FIELD` / `METHOD` | check | Unknown field on `ctx`/`bin` or unknown method on `delay`/`phasor`/`model`/`impulse`/`midi`/`bin` | Use the closest match or valid field/method listed in the hint |
| `BRANCH_EFFECT` | check | Mutating `state`, `delay.push`, `phasor.step`, `model.run`, `impulse.run` or a named spectral stage inside branchless `if`/`else` | Compute the new value with `if`/`else` and assign/push outside |
| `READONLY` | check | Assigning to a `param` | Parameters are host-controlled read-only inputs; bind `let x = param` |
| `MODE` | check | Sample-only op/state in `@spectral` or spectral-only op (`bell`, `complex`, `ctx.hop`) in `fn process` | Move logic to the matching function or compose via `x \|> stage` |
| `DUPLICATE` | check | Duplicate `param`, `state`, or `fn` name | Rename or remove duplicate |
| `PARAM` | check | Invalid parameter signature on `fn process` (>2 audio inputs) or `@spectral fn` (not `bin`/`ctx`) | Use `fn process(x)`, `fn process(l, r)`, `side`/`side_l`/`side_r`, `midi`, `ctx`, or `(bin, ctx)` |
| `NO_RETURN` / `NO_OUTPUT` | check | Function body ends without a value, or `fn process` / `@spectral fn` returns wrong kind | End the function with the output expression (`y`, `(ol, or)`, `bell(...)`, `complex(...)`) |
| `RECURSION` | check | Inline `fn` call depth exceeds 64 | Remove recursion |
| `ENTRY` | check | Plugin does not declare `fn process(...)` | Add `fn process(x) { x }` (or `fn process(l, r) { (l, r) }`) |
| `QUALITY` | parse | A numeric quality setting has units or is fractional | Use a positive unitless integer |
| `OVERSAMPLE` / `FFT_SIZE` / `FFT_OVERLAP` | check | Value not a power of 2 in valid range (`1..32`, `64..8192`, `4..16`) or selector isn't a Choice | Use valid power-of-two values |
| `PLUGIN_CONFLICT` | check | Two files in `mud check A.mud B.mud` share a case-insensitive 4-char code | Change one plugin's 4-char code |
| `LIMIT` | check | More than 256 parameters declared | Reduce parameter count to `<= 256` |
| `MODEL_JSON` / `MODEL_VERSION` / `MODEL_SHAPE` | check | Invalid neural model JSON, `version != 1`, ragged/mismatched layer shapes, or final output width `!= 1` | Fix model export to match schema |

## CLI & runtime codes

| Code | Exit | Raised when |
|---|---|---|
| `CLI_USAGE`, `ARGS`, `MISSING_VALUE`, `BAD_VALUE`, `BAD_TOPIC`, `UNKNOWN_BUILTIN`, `NO_MATCH` | `2` | CLI typo, unknown flag, bad numeric arg, no matching test case, or unknown name in `mud show` |
| `PLUGIN_CODE` | `2` for `new`, `1` for source | Invalid code in CLI arguments or a plugin header |
| `SUITE` | `1` | Invalid suite structure detected by lint |
| `HARMONICS`, `CHANNEL`, `COMPARE` | `1` | Unsuitable tone, invalid analysis channel or sample-rate mismatch |
| `IO`, `WAV`, `SIGNAL`, `PARAM`, `EVENT`, `TAP`, `COMPARE`, `KERNEL_BUILD`, `DLOPEN`, `VIEW`, `WGSL`, `BUILD`, `HOST`, `CMAKE`, `VALIDATE` | `1` | Missing file, bad WAV, invalid `--set`/`--at`/`--tap`, kernel/host build failure |
