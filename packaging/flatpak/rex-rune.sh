#!/bin/sh
# The Flatpak's command. Settings and themes are the ones a native Rex Rune uses, so either
# can be started; window state and download records stay the Flatpak's own, begun from a copy.
export XDG_CONFIG_HOME="${HOST_XDG_CONFIG_HOME:-$HOME/.config}"
state="${XDG_STATE_HOME:-$HOME/.local/state}/rex-rune"
native="${HOST_XDG_STATE_HOME:-$HOME/.local/state}/rex-rune/state.json"
if [ ! -e "$state/state.json" ] && [ -f "$native" ] && [ "${native%/state.json}" != "$state" ]; then
    mkdir -p "$state" && cp "$native" "$state/state.json"
fi
exec /app/libexec/rex-rune "$@"
