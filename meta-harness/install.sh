#!/bin/sh
set -eu

fail() {
    printf '%s\n' "meta-install: $1" >&2
    exit 1
}

usage() {
    printf '%s\n' \
        'Usage: install.sh [--prefix <absolute-prefix>] [--no-service]' \
        '' \
        'Install Meta-Harness from this unpacked download on macOS arm64 or Linux x86_64.' \
        '' \
        'Options:' \
        '  --prefix <absolute-prefix>  Install into this prefix (default: $HOME/.local/meta-harness).' \
        '  --no-service                Install the files without starting the login service.' \
        '  -h, --help                  Show this help.'
}

prefix=
service=1
while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --prefix)
            [ "$#" -ge 2 ] && [ -n "$2" ] || fail 'missing value for --prefix'
            [ -z "$prefix" ] || fail '--prefix may be supplied only once'
            prefix=$2
            shift 2
            ;;
        --no-service)
            service=0
            shift
            ;;
        *) fail "unknown argument: $1" ;;
    esac
done

if [ -z "$prefix" ]; then
    [ -n "${HOME-}" ] || fail 'HOME is unset; pass --prefix'
    prefix=$HOME/.local/meta-harness
fi
case "$prefix" in
    /*) ;;
    *) fail '--prefix must be absolute' ;;
esac
newline=$(printf '\n_')
newline=${newline%_}
case "$prefix" in
    *"$newline"*) fail '--prefix must not contain a newline' ;;
esac

case "$(uname -s):$(uname -m)" in
    Darwin:arm64) platform=darwin-arm64 ;;
    Linux:x86_64) platform=linux-x64 ;;
    *) fail "no Meta-Harness build for $(uname -s) $(uname -m)" ;;
esac

case "$0" in
    */*) directory=${0%/*} ;;
    *) directory=. ;;
esac
bundle=$(CDPATH= cd "${directory:-/}" && pwd) || fail 'cannot open the download folder'
[ -f "$bundle/bundle-info" ] || fail 'missing bundle-info; run install.sh from an unpacked download'
{
    IFS= read -r version && IFS= read -r target && ! IFS= read -r extra
} < "$bundle/bundle-info" || fail 'invalid bundle-info'
printf '%s\n' "$version" | grep -Eq '^[0-9]+[.][0-9]+[.][0-9]+([-][0-9A-Za-z.-]+)?([+][0-9A-Za-z.-]+)?$' \
    || fail 'invalid bundle version'
[ "$target" = "$platform" ] || fail "download is for $target, not $platform"

set -- "$bundle"/lib/meta-harness/t3-*-"$platform"
[ "$#" -eq 1 ] && [ -d "$1" ] || fail "download lacks one T3 Code folder for $platform"
t3_source=$1
t3_name=${t3_source##*/}
for relative in bin/liq bin/meta "lib/meta-harness/$t3_name/t3" LICENSE LICENSE-t3code THIRD_PARTY_NOTICES.md; do
    [ -f "$bundle/$relative" ] || fail "download lacks $relative"
done

lib=$prefix/lib/meta-harness
bin=$prefix/bin
share=$prefix/share/meta-harness
data=${META_HARNESS_HOME:-${HOME-}/.meta-harness}
case "$data/" in
    "$prefix/" | "$lib/"* | "$share/"*)
        fail "the data folder $data lies in the installation, so nothing was installed"
        ;;
esac
t3=$lib/$t3_name
liq_copy=$lib/liq
liq_next=$lib/liq.next
refuse() {
    fail "Meta-Harness did not install $1, so nothing was changed. Move it elsewhere or pass another --prefix"
}
for file in "$bin/liq" "$bin/meta" "$liq_copy" "$liq_next"; do
    if [ -L "$file" ] || { [ -e "$file" ] && [ ! -f "$file" ]; }; then refuse "$file"; fi
done
if [ -L "$t3" ] || { [ -e "$t3" ] && [ ! -d "$t3" ]; }; then refuse "$t3"; fi
if [ -e "$bin/liq" ] && ! cmp -s "$bin/liq" "$liq_copy" && ! cmp -s "$bin/liq" "$liq_next"; then
    refuse "$bin/liq"
fi

staged() { printf '%s/.%s.install.%s' "${1%/*}" "${1##*/}" "$$"; }
aside() { printf '%s/.%s.old.%s' "${1%/*}" "${1##*/}" "$$"; }
replacing=0
put_back() {
    if [ ! -e "$(staged "$1")" ] && ! rm -rf -- "$1"; then
        printf '%s\n' "meta-install: the new $1 stays there" >&2
    elif [ -e "$(aside "$1")" ] && ! mv -- "$(aside "$1")" "$1"; then
        printf '%s\n' "meta-install: the earlier $1 is now $(aside "$1")" >&2
    fi
}
note_liq() {
    if cmp -s "$bin/liq" "$liq_next"; then
        mv -f -- "$liq_next" "$liq_copy"
    else
        rm -f -- "$liq_next"
    fi
}
cleanup() {
    status=$?
    trap '' HUP INT TERM
    set +e
    for target in "$bin/meta" "$bin/liq" "$t3"; do
        [ "$replacing" -eq 0 ] || put_back "$target"
        rm -rf -- "$(staged "$target")"
    done
    rm -f -- "$(staged "$liq_next")"
    note_liq
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

mkdir -p -- "$lib" "$bin" "$share"
cp -R "$t3_source" "$(staged "$t3")"
cp "$bundle/bin/liq" "$(staged "$liq_next")"
cp "$bundle/bin/liq" "$(staged "$bin/liq")"
cp "$bundle/bin/meta" "$(staged "$bin/meta")"
chmod 755 "$(staged "$bin/liq")" "$(staged "$bin/meta")"
cp -f "$bundle/LICENSE" "$bundle/LICENSE-t3code" "$bundle/THIRD_PARTY_NOTICES.md" "$share/"

note_liq
mv -f -- "$(staged "$liq_next")" "$liq_next"
replacing=1
for target in "$t3" "$bin/liq" "$bin/meta"; do
    [ ! -e "$target" ] || mv -- "$target" "$(aside "$target")"
    mv -- "$(staged "$target")" "$target"
done
replacing=0
note_liq
for target in "$t3" "$bin/liq" "$bin/meta"; do
    rm -rf -- "$(aside "$target")"
done
for old in "$lib"/t3-*-"$platform"; do
    if [ -d "$old" ] && [ ! -L "$old" ] && [ "$old" != "$t3" ]; then
        rm -rf -- "$old"
    fi
done

if [ "$service" -eq 1 ] && ! "$bin/meta" service install; then
    fail "the files are installed in $prefix, but the login service did not start; \
--no-service installs without it"
fi
printf 'Installed Meta-Harness %s in %s\n' "$version" "$prefix"
case ":${PATH-}:" in
    *":$bin:"*) ;;
    *) printf 'Add it to PATH: export PATH="%s:$PATH"\n' "$bin" ;;
esac
