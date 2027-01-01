#!/bin/sh
# Runs the host's own copy of the tool this file is named after: a user install in
# ~/.local/bin first, then a system one. The Flatpak has no Rex of its own.
tool=$(basename "$0")
# An agent chosen in Settings is a path the host knows; Flatpak's stand-in is not.
case "${SSH_AUTH_SOCK:-}" in
    '' | /run/flatpak/*) agent= ;;
    *) agent=$SSH_AUTH_SOCK ;;
esac
exec flatpak-spawn --host --watch-bus ${agent:+"--env=SSH_AUTH_SOCK=$agent"} sh -c '
    PATH="$HOME/.local/bin:/usr/local/bin:$PATH"
    command -v "$0" >/dev/null || { echo "$0 is not installed on this machine" >&2; exit 127; }
    exec "$0" "$@"' "$tool" "$@"
