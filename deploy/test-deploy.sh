#!/usr/bin/env bash
# Tests for eninotes-deploy, with systemctl, curl and sleep replaced by fakes.
set -u

here=$(cd "$(dirname "$0")" && pwd)
failures=0

# The fake service answers unless the installed "binary" contains the word broken.
setup() {
    work=$(mktemp -d)
    mkdir -p "$work/fakes" "$work/usr/local/bin"
    bin="$work/usr/local/bin/eninotes-server"
    calls="$work/systemctl.log"
    : > "$calls"
    cat > "$work/fakes/systemctl" <<FAKE
#!/usr/bin/env bash
echo "\$*" >> "$calls"
FAKE
    cat > "$work/fakes/curl" <<FAKE
#!/usr/bin/env bash
! grep -q broken "$bin"
FAKE
    printf '#!/usr/bin/env bash\n' > "$work/fakes/sleep"
    chmod +x "$work/fakes/"*
}

# Feeds $1 to the script as the new binary.
deploy() {
    printf '%s' "$1" | PATH="$work/fakes:$PATH" bash "$here/eninotes-deploy" "$work" > "$work/out" 2>&1
}

check() {
    if ! eval "$1"; then
        echo "    failed: $1"
        ok=false
    fi
}

installs_and_restarts() {
    printf '#!old' > "$bin"
    deploy '#!new'
    check '[ $? -eq 0 ]'
    check '[ "$(cat "$bin")" = "#!new" ]'
    check '[ -x "$bin" ]'
    check 'grep -qx "restart eninotes-server" "$calls"'
}

does_nothing_when_the_binary_is_unchanged() {
    printf '#!same' > "$bin"
    deploy '#!same'
    check '[ $? -eq 0 ]'
    check '[ ! -s "$calls" ]'
}

restores_the_previous_binary_when_health_fails() {
    printf '#!old' > "$bin"
    deploy '#!broken'
    check '[ $? -ne 0 ]'
    check '[ "$(cat "$bin")" = "#!old" ]'
    check '[ "$(grep -cx "restart eninotes-server" "$calls")" -eq 2 ]'
    check 'grep -qx "reset-failed eninotes-server" "$calls"'
}

does_not_go_back_to_an_older_binary_when_the_new_one_is_the_installed_one() {
    printf '#!broken' > "$bin"
    printf '#!older' > "$bin.previous"
    deploy '#!broken'
    check '[ $? -ne 0 ]'
    check '[ "$(cat "$bin")" = "#!broken" ]'
}

rejects_an_empty_binary() {
    printf '#!old' > "$bin"
    deploy ''
    check '[ $? -ne 0 ]'
    check '[ "$(cat "$bin")" = "#!old" ]'
    check '[ ! -s "$calls" ]'
    check 'grep -q "empty" "$work/out"'
}

for test in \
    installs_and_restarts \
    does_nothing_when_the_binary_is_unchanged \
    restores_the_previous_binary_when_health_fails \
    does_not_go_back_to_an_older_binary_when_the_new_one_is_the_installed_one \
    rejects_an_empty_binary; do
    setup
    ok=true
    "$test"
    if $ok; then
        echo "ok      $test"
    else
        echo "FAILED  $test"
        failures=$((failures + 1))
    fi
    rm -rf "$work"
done

[ "$failures" -eq 0 ]
