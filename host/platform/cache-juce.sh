#!/bin/bash
# AppleClang launcher for JUCE implementation units only. Preprocess with the
# real command line so conditional includes, definitions and the .d file are
# always current. Wrapper identities never share an object by assumption.
set -eu -o pipefail
root=$1 modules=$2 compiler=$3
shift 3
case " $* " in
    *" $modules"/juce_*/*) ;;
    *) exec "$compiler" "$@" ;;
esac
pre=() flags=()
out=
while_args=("$@")
while (($#)); do
    case $1 in
        -o) out=$2; shift 2 ;;
        -MT|-MF|-MQ) pre+=("$1" "$2"); shift 2 ;;
        -MD|-MMD|-MP|-D*|-I*) pre+=("$1"); shift ;;
        -c) shift ;;
        *) pre+=("$1"); flags+=("$1"); shift ;;
    esac
done
if [[ -z $out || ! -x /usr/bin/shasum ]] || ! mkdir -p "$root"; then
    exec "$compiler" "${while_args[@]}"
fi
# -E expands macros including __FILE__. Preserve compiler, target, SDK, ABI,
# optimisation and warning options even when preprocessed tokens coincide.
key=$({
    "$compiler" --version
    printf '%s\0' "$compiler" "${flags[@]}"
    "$compiler" -E "${pre[@]}" -o -
} | /usr/bin/shasum -a 256)
object="$root/${key%% *}.o"
if [[ -s $object ]] && cp "$object" "$out"; then exit 0; fi
"$compiler" "${while_args[@]}"
tmp="$object.$$"
trap 'rm -f "$tmp"' EXIT
if cp "$out" "$tmp"; then mv -f "$tmp" "$object" || true; fi
