# Configuration and settings

## Command-line options

```sh
rex-rune --new work
rex-rune --session work
rex-rune --endpoint https://my-host.example.ts.net --session work
rex-rune --endpoint ssh://me@my-host.example.ts.net --session work
rex-rune --session work --font 'JetBrainsMono Nerd Font' --font-size 15
```

| Option | Meaning |
| --- | --- |
| `--endpoint <URL>` | Override the active host with `unix:///absolute/path.sock`, `https://…`, `http://…`, `wss://…`, `ws://…` or `ssh://[user@]host[:port][/socket]` (see [Hosts](hosts.md)). This flag takes precedence over `REX_SERVER`. Without either override, Rex Rune uses the last active saved host, even with `--session` or `--new`. |
| `--session <LABEL\|ID>` | Select a session by exact label or ID. Missing or ambiguous names never pick an arbitrary session. |
| `--new <LABEL>` | Explicitly create a persistent session (conflicts with `--session`). Ordinary attachment never creates or destroys sessions. |
| `--block <ID>` | Initially focus this terminal block. |
| `-e, --exec <COMMAND> [ARGS]…` | Create a session on the active host whose terminal runs `COMMAND` with `ARGS` instead of an interactive shell, in the login environment of the host's shell. `-eCOMMAND`, `-e=COMMAND` and `--exec=COMMAND` work too. It must come last: every argument after it, `--` and words starting with `-` included, belongs to the command, so `--exec` cannot be combined with Rune's own flags (after `--`). The arguments must be valid UTF-8. Without `--hold`, Rex closes the terminal and its tab when the command exits, except a command that fails within about 250 ms, which Rex keeps open so its error can be read; the session stays on the server, empty, and the Rex Rune window stays open. Checked against Rex 1.0.2-snapshot.3043 (API 37) and an older snapshot that negotiates API 21. |
| `--dir <DIR>` | Create a session whose terminal starts in `DIR`. `DIR` names a folder on the server's machine; a relative `DIR` is taken from the folder Rex Rune was started in, and Rex starts in the home folder when `DIR` does not exist there. |
| `--title <TITLE>` | Create a session labelled `TITLE`, with `TITLE` as its first tab's name. With `--new`, `--new` names the session and `--title` the tab. Control characters become spaces and a title longer than 128 characters is cut short. Without `--title` the tab is named Shell, so it shows its program's terminal title. |
| `--hold` | With `--exec`, keep the terminal open after the command exits. Without `--exec` it does nothing, since a shell stays open anyway. |
| `--app-id <APP>` | The app id (Wayland) or window class (X11) the window carries, instead of `dev.shuv.rex-rune`. One that is empty, has control characters or is longer than 255 bytes is ignored with a warning on stderr. macOS and Windows ignore it. |
| `--font <FAMILY>` | Override the saved terminal family for this launch. Fonts are resolved through the system's font list (fontconfig on Linux, Core Text on macOS, DirectWrite on Windows); an unavailable primary family uses the platform's monospaced font (SF Mono, else Menlo, on macOS; Cascadia Mono, else Consolas, on Windows) or else bundled IBM Plex Mono, and reports it on stderr. |
| `--font-fallback <FAMILY>` | Override the saved fallback list for this launch. Repeat for an ordered list. System script/symbol fallbacks remain available. |
| `--font-size <PT>` | Override the saved terminal size (8–48 pt; default 11 pt off macOS, 15 pt on macOS, about 15 logical px either way). |
| `--config <PATH>` | Use a separate workspace preferences file. |
| `--window-size <WxH>` | Override the saved startup size (default: the last non-maximized size, else `1440x900`); tiling compositors may override it. |
| `--check-update` | Verify the latest signed release manifest, print channel-specific upgrade guidance, and exit without starting the UI. |

On first run, the default host uses a nonblank `REX_SERVER` if set, otherwise
`unix://$XDG_RUNTIME_DIR/rex/server.sock` (or `unix:///run/user/<uid>/rex/server.sock`
when `XDG_RUNTIME_DIR` is unset). On macOS the socket is at
`unix://$HOME/Library/Application Support/rex/server.sock`. On Windows, set
`REX_SERVER` or pass a network endpoint; the local placeholder reports that Unix
sockets are unavailable and can be removed once another host is saved.

`--exec`, `--dir`, `--title` and `--hold` conflict with `--session` and `--block`.
Any of `--new`, `--exec`, `--dir` or `--title` creates exactly one session on
first connect, never again on a reconnect or a restart after an update, and
opens it instead of the saved session or multi-server workspace. A session made
by `--exec`, `--dir` or `--title` without `--new` is not remembered as the
host's session, so the next plain launch, and other windows, keep reopening the
one they would have.

Without an endpoint override, a plain launch also restores the active host's
saved session. If there is no saved session, it selects the first listed session.
Rune's own developer flags go after `--` (for example `-- --snap out.png`).
`REX_FRAME_STATS=1` prints per-frame CPU percentiles.

## Files and preferences

Preferences are stored as JSON in `$XDG_CONFIG_HOME/rex-rune/workspace.json`
(default `~/.config/rex-rune/workspace.json`; on macOS
`~/Library/Application Support/rex-rune/workspace.json`). The file holds:

- saved hosts (label, endpoint, collapsed state, optional default shell), the last
  host and session per host, whether the sidebar is open and its width, what it
  lists (`sidebar_mode`: `"sessions"` or `"activity"`), how it lists sessions
  (`sidebar_sessions`: `"by_host"` or `"flat"`), how the Activity view groups rows
  (`activity_grouping`: `"priority"` or `"session"`), whether it lists idle agents
  (`activity_show_idle`), and the last non-maximized window size in points (`window_size`, saved after resizing
  settles for one second);
- tab position (`vertical_tabs` and `tabs_by_state`), pane density (`pane_density`: `"compact"` or
  `"comfortable"`, the default), pane headers (`pane_header`: `"auto"`, the
  default, `"always"`, `"on_hover"` or `"hidden"`; an unknown value is Auto),
  horizontal pane padding (`pane_padding`: 0–32 pt, default 8 pt) and optional
  vertical padding (`interface.pane_padding_vertical`; absent follows the legacy
  horizontal value on all four sides);
- terminal font family (`font_family`), ordered fallback families
  (`font_fallbacks`), font size (`font_size`, in points; `font_size_unit` is
  `"pt"` once it is, and a size without it, saved off macOS by an older
  version in logical pixels, is converted once at launch by 72/96 to the
  nearest half point), the manual chrome palette (`chrome_theme`:
  a [built-in, custom or Ghostty palette ID](#themes), with `"midnight"` as the
  default and fallback), and the optional system appearance switch
  (`match_system_appearance`) and `light_chrome_theme` and `dark_chrome_theme`
  slots. The terminal theme
  (`terminal_theme`: `"follow_server"`,
  `"builtin_default"` for Rex's own colours, `"follow_chrome"`, or
  `"named:rex/<id>"` for a paired terminal theme, or `"named:<name>"` for a
  Ghostty theme's file name), whether you have picked a
  terminal theme yourself (`terminal_theme_chosen`) and whether this client has
  ever declared one (`terminal_theme_declared`);
- interface zoom (`ui_scale`), the corner notices appear in (`notice_position`),
  and the prompt cool-down (`prompt_cancel_cooldown`, on by default and omitted
  when on). Set it to `false` or turn off **Prompt cool-down** in Settings →
  Interface → Prompts to skip the 10-second per-host wait after cancelling a
  script prompt;
- the activity and notification choices (`notifications`), the Activity popup's
  last view (`activity_view`: `"session"` or `"priority"`, the default, omitted
  when saved), the tabs muted on this client (`muted_tabs`), automatic update
  checks (`updates.check`, default `true`), automatic installation for eligible
  install.sh installs (`updates.install_automatically`, default `false`), the
  optional SSH agent socket (`ssh.agent`, omitted when System default), and
  whether agents may name sessions (`agent_session_naming`).

Update check state and dismissed versions are stored in
`$XDG_STATE_HOME/rex-rune/update.json` (on macOS,
`~/Library/Application Support/rex-rune/update.json`). Use `--config <path>` to
keep a separate workspace. Shortcut overrides live in `shortcuts.json` and are
described in [Configuring shortcuts](shortcuts.md#configuring-shortcuts).

## Settings

Settings (the gear button in the toolbar, `Ctrl ,`, or Settings… in Commands) has
these pages:

- **Server**: facts last reported by the active host, running duration while
  connected, confirmed **Stop server…** and credential-free address copy; [scope and
  evidence](parity-2026-11/M3.3-server-settings.md).
- **Interface**: chrome theme, zoom, toolbar visibility, pane density, pane
  headers, active-pane outline, header fading, sidebar, session list, tab position, tab icon
  count, tab fill, close confirmation, download folder and notice corner.
- **Terminal**: font picker, style, size, Advanced font settings and ordered
  fallbacks, pane padding, theme, cursor, selection, sequence hints, each host's
  default shell and generated titles.
- **Shortcuts**, **Integrations** (Rex's skill and hooks for coding agents on this
  machine), **Notifications** (a table of where each program state shows: tabs,
  desktop notifications, the unread count and sound), **Remote Hosts** (client
  label, SSH agent picker on Linux/macOS, add, edit or remove saved hosts, and a
  local host's Tailscale controls), **Updates** and **About**.

A host's name, endpoint and default shell can also be edited from its sidebar
header's right-click menu, from Edit host… in Commands, or from an offline
session's menu. Removing a host only stops this client connecting to it; its
sessions keep running on the server. A changed endpoint connects to that server as
a new host. How hosts are added is described in [Hosts and connections](hosts.md).

**About** shows the app icon, version, installation method, build commit and date,
and the selectable settings file path. For a connected host it also shows the
Rex server's version, the negotiated API revision and the range of revisions
the server supports. The server's version comes from one read-only
`server.version` request on each connection (its status arrives with the
session list). Nothing is attached,
created or changed, and a server that doesn't answer is shown as not reported
rather than guessed. **Copy version info** copies the client version, commit,
build date, build channel (`official`, `nix` or `source`), OS and architecture,
and the server version and API revisions. **Copy debug info** adds the install
channel, display server, desktop, interface theme and zoom, terminal font, and for
each saved host its kind (Unix socket, HTTPS, SSH), connection state, API revision
and server version. Both are in Commands too, and neither contains a host name,
address, session name, client id or credential. Open the repository, this
version’s release notes, the MIT license or the issue tracker from the same page.
Source archives without Git show `unknown` for build metadata.

**Stop server…** in Settings → Server and Commands (`host.stop_server`, unbound
and local-only) is offered only over `unix://` or `ssh://`. **Stop server ends
every program in the server’s sessions**, disconnects other clients, and Rex Rune
will not start it again. The confirmation names the host and the last reported
session count, with **Cancel** as the default. It sends one `server.stop` without
`if_idle`; failures are shown and never retried, and ordinary reconnect only
attaches. **Running for** uses the reported start time and this client’s clock
(`now`, whole `m`, `h`, `d`), refreshes locally once a minute on this page only,
and disappears while disconnected or when the time is unusable. [Checks and
limits](parity-2026-11/M3.3-server-controls.md).

**Search Settings** finds pages and labelled settings by name, helper or section
(for example `padding` or `download folder`). Up/Down selects a result; Enter or a
click opens it, scrolling to and briefly marking a matching row. Typing on the
section list starts a search too. Back/Forward, `Alt Left/Right` and mouse
Back/Forward revisit Settings pages at their previous scroll positions; they do
not navigate the workspace behind the dialog. `Alt Left/Right` are fixed Settings
navigation keys while the dialog has focus, not remappable workspace actions.
Escape clears the active search before closing. The separate Shortcuts filter
still searches actions and key chords; Search Settings links to that page rather
than filtering its actions. Search and history start fresh each time Settings
opens.

**Prefer generated titles** (Settings → Terminal → Titles, local
`generated_titles`, default off including files written before the setting
existed) shows the foreground program and directory (`vim - ~/rex`) on unnamed
tabs and panes instead of shell-set titles. A program-set title still wins, and
user renames always win. It changes display only: no label, title, output,
ownership or layout change, and no server request. See [generated
titles](parity-2026-11/generated-titles.md).

## Interface

**Ask before closing** in Interface → Closing (`interface.close_confirm`) applies
to panes, tabs, sessions and floating layers, including Close other panes/tabs.
**Always** is the default: it keeps the existing confirmations and still closes
a verified-empty session without asking. **Never** (`"never"`) closes the
captured target without asking. **If a program is running** (`"if_program"`) is
a best-effort check: a pane, tab or session closes without asking only when the
host is connected on API 33 or later and every pane the close ends is known from
the session's opened view, shows its own shell in the foreground, has had its
program status read and reports nothing working or waiting for you. Anything else,
a floating layer included, asks as **Always** does. Rex reports what runs in a pane
after the fact and has no close-only-if-idle request, so a program started just
before the close can still end with it; a close that skipped its question asks Rex
to hold it for 600 seconds (`undoable_for_secs`, the server's maximum) instead of
60, so **Undo close** in Commands brings it back for up to 10 minutes (leaving the
session frees held closes sooner). It is also bound to the connection it was checked
on, and asks for a session this connection has not attached. Uncached tabs and
close actions returned by a server still require confirmation when offered. Closes without undo are
permanent. Closing the app leaves server programs running. The default is
omitted from the settings file, and unknown values fall back to **Always**.

**Toolbar visibility** in Interface settings (`interface.toolbar`) offers **Always
show** (`"always"`, the default and fallback for unknown values), **Show on
hover** (`"on_hover"`) and **Hidden** (`"hidden"`). The latter two give the
toolbar's 52 pt row to the terminal area. Show on hover floats it after resting on
the top 8 pt for 80 ms and hides it 320 ms after leaving; floating never moves or
resizes terminal content. **Reveal toolbar** (`Ctrl Alt Shift T`,
`client.toolbar.toggle`, also in Commands and searchable Shortcuts) pins it over
the terminals until run again, without saving or changing server layout. It cannot
be invoked remotely. Downloads and pending-sequence chips float when the toolbar
is absent, with the same narrow-window priority as before. Settings (`Ctrl ,`) and
Commands (`Ctrl Shift P`, including Close app) remain keyboard recovery paths;
close a panel with Escape first. Your window manager's configured Move and Close
keys still work with no titlebar visible. Bindings remain removable/rebindable.
[M2.7 scope and checks](plans/m2.7-toolbar-visibility.md).

**Hide toolbar buttons** in Interface → Toolbar removes the sidebar toggle,
session selector, Commands, New tab and Settings buttons. Tabs, their scroll
arrows, status chips, drag space and the window's own buttons stay available.
The experimental workspace menu keeps its own button when available. Use
Commands or your shortcuts to run the same actions. This applies whenever the
toolbar is visible, including on hover and in the macOS title row. The switch
is off by default and is saved locally as `interface.hide_toolbar_buttons: true`
only when on.

**Window buttons** on Linux follow the desktop's button layout; there is no setting
in Rex. The toolbar ends in Close alone by default. Where the desktop's Settings
portal answers GNOME's `org.gnome.desktop.wm.preferences` `button-layout` (GNOME
Tweaks' Titlebar Buttons, or `gsettings set org.gnome.desktop.wm.preferences
button-layout 'appmenu:minimize,maximize,close'`), the toolbar draws the buttons it
names at the end it names, on X11 and Wayland, and follows a change without a
restart. A button the window system rules out is left out, so a tiling compositor
keeps Close alone. KDE Plasma's own layout is not read. The buttons belong to the
toolbar: with the toolbar hidden they are hidden too, and Close app stays in
Commands. A double click on the toolbar's empty space maximizes or restores the
window. [Decision, checks and limits](window-buttons.md).

In Interface settings, **Pane density → Compact** removes borders, shadows,
rounded corners, gaps and outer margins from tiled panes and hides headers
unless Pane headers says otherwise. Floating panes keep a rim and shadow.
Drag a separator to resize a split or double-click it to request equal halves.
Reconnect controls float over a
pane that has no header. Pane actions remain on right-click or `Ctrl Shift Space`;
per-pane activity words and progress bars sit in the header, so they show only
where there is one, and tab activity remains. **Comfortable** is the default and
keeps pane cards. A single, unzoomed pane stays edge to edge in either mode, unless
Pane headers is Always; in Comfortable it has its header row across the top (8 pt
down while the toolbar is hidden or shown on hover, clear of the edge that reveals
it).

**Active pane outline** in Interface offers Auto (the existing density-following
default), On and Off. Auto outlines Comfortable cards and keeps an outline on
floating panes in both densities. On also outlines the focused Compact pane
in a split. A single edge-to-edge tiled pane has no outline. This changes only chrome, never terminal colours or opacity. Saved as
`interface.highlight_active_pane`: absent/null for Auto, `true` for On, `false`
for Off. Padding controls in Terminal edit one axis without changing the other;
their first use pins vertical padding so subsequent horizontal edits are
independent. Old files keep their uniform-padding semantics until then. Only
already-owned panes report changed sizes; preferences never claim ownership or
change the server's splits. See [partial M2.7 scope and
evidence](parity-2026-11/M2.7-panes.md).

**Fade inactive pane headers** and **Fade headers in inactive windows** in
Interface → Panes are both off by default. The first fades names and available
buttons on panes without the keyboard; the second fades them on every pane while
the native window is unfocused. They combine without extra dimming and apply only
where a header is already visible. Losing window focus always quiets the
buttons and removes the focus outline. With fading off, the name and program
icon keep their usual colours. Hover restores the name and available icons.
Disabled icons keep their existing cue. Activity words, progress, exceptions, the
Zoomed chip and terminal content are unchanged. Saved as
`interface.fade_inactive_pane_headers` and
`interface.fade_pane_headers_in_inactive_window`; no server request is sent by
either preference. Native focus-in still has the existing visible-pane ownership
behavior. See [header-fading checks and
limits](parity-2026-11/M2.7-header-fading.md).

**Fade inactive panes** and **Focus follows mouse**, in the same card, are off by
default too. Fade inactive panes dims the terminal of every pane except the
focused pane of the tab on screen, with a veil of the terminal's own background
colour (40% on a dark background, 8% on a light one), and fades that pane's
header name and available buttons the way header fading does. It is drawn over
the terminal, never into it: no colour the terminal draws changes, nothing is
resized, and the veil appears and leaves at once. Activity words, progress and
exceptions stay at full strength. A tab's only pane and a pane zoomed over the
whole tab never fade. Focus follows mouse focuses a pane once the pointer has
moved into it and stayed there for 120 ms, with the same request as a click on
it. It does nothing while a mouse button is held, while a popup, dialog or
script prompt is open, in copy mode, while the find bar is open, in a window
without focus, for touch, or for a pane that only appeared under a resting
pointer (after a tab switch, a split or a close): keyboard focus moves stay
where they were put until the pointer crosses into another pane. Saved as
`interface.fade_inactive_panes` and `interface.focus_follows_mouse`, each
written only when on. See [pane fading and focus follows mouse decisions and
limits](parity-2026-11/M2.7-pane-fade-focus.md).

A pane header shows its program icon, name and activity. Click **Zoomed** to
restore the other panes. The focused pane shows Split right, Split down,
Zoom or Restore, and Close. Hover another header to show its buttons without
moving the name or terminal. Below 200 pt the header keeps Zoom and Close.
Split actions remain in the pane menu. Zoom is dimmed when there is only one
pane, as is Close in a dedicated header on the last pane of a session.
The pane menu and Commands still offer Close. The usual **Ask before closing**
preference applies.

**Pane headers** (`pane_header`) has four choices.

- **Auto** (`"auto"`, default) shows headers in Comfortable density and omits
  them in Compact. A lone tiled pane in a connected workspace slot at least
  480 pt wide shares the slot header. Its split buttons, activity, progress
  and Retry remain available. **Close pane** ends the pane, while **Close slot**
  leaves the server's panes running. Narrower slots keep the separate row.
- **Always** (`"always"`) gives each pane a header in either density.
- **On hover** (`"on_hover"`) floats a header over the top edge without
  moving the grid. A tap near the top reaches the terminal first, then
  reveals the headers. Tap a visible header's name to hide them. Dragging to
  select text does not reveal a header.
- **Hidden** (`"hidden"`) hides headers.

**Reveal pane headers** in Commands (`client.pane_headers.toggle`) temporarily
shows all the buttons and floats any missing headers. Run it again to undo it.
On hover and Hidden also offer this in the pane menu. A narrow pane keeps
Zoom and Close in place by moving Retry below the header while input is paused.
During copy mode, the header also shows **Copy** when space allows. A narrow toolbar uses **Copy V**, **Copy L**
and **Copy B** for character, line and block selections.

The program icon uses the same mapping and cached metadata as the tab. It
appears before the name at 13 pt in a 15 pt slot with an 8 pt gap. It follows
Show tab icons (`interface.tab_icon_count`, where 0 hides it) and Use colour for
tab icons, and fades with the name where header fading is on, coming back under
the pointer. A header too narrow to hold it beside its name and the buttons, the
activity word, the `Zoomed` chip and the reconnecting strip it draws keeps its name
and buttons instead, so the glyph never pushes Close out of its pane or Retry over
the buttons. Header rows are 26 pt on workspace tiles and 28 pt on single-server
and floating panes. Showing or hiding the icon leaves the grid unchanged. See [checks and captures](parity-2026-11/pane-header-icon.md).

In Interface settings, **Tab position → Sidebar** lists each session's tabs under
it in the sidebar, with their program icon, label and activity word, and takes the
tab strip out of the toolbar while the sidebar is open; closing the sidebar brings
the strip back without changing the setting. Choosing Sidebar opens the sidebar.
Clicking a tab selects its session and window, and Commands and the keyboard
shortcuts then act on it as usual. To show activity for sessions this client
hasn't attached, it reads their layouts with read-only `session.view` requests,
one at a time with a short pause between them: every connected host's sessions
while anything shows activity (see [Activity](#activity)), and otherwise the
sessions of expanded hosts (every connected host with the flat session list) while
the sidebar lists tabs. It never attaches them or opens their terminals, and a
failed read is retried after 1, 5 and then every 30 seconds. Whatever the sidebar
shows, it reads each terminal's status, title, directory and (only for terminals it
isn't already streaming, which report their own) process once per connection, for
every terminal in a layout it knows, one request at a time with a short pause
between them: every terminal's status first, then the rest, selected session first
each time. A failed read waits for the next connection. A status answer that a
live change overtook is read again; a title, directory or process change already
carries the whole value, so that answer is simply dropped. **Top** keeps tabs in
the toolbar.

**Session list → Flat** lists every connected host's sessions in one list, in host
order, without host headers; offline hosts are left out of the sidebar but stay in
the switcher and the identity menu. While two or more hosts are connected, each
session's row starts with its host's name, which shortens before the session name
does. **By host** (the default) keeps a header per host with its collapse arrow and +
button.

**Tab position → By state** opens the sidebar and groups tabs across connected
machines. Each tab appears once, even with several panes. Look under **Needs you**
for questions, errors or a bell you missed. **Idle**, **Running**, **Paused** and
**Done** follow. The newest known state comes first in each group. Running shows
three rows plus the current tab if it falls outside those three. **Show all** lasts
for this window. A brief gap between jobs keeps a tab in Running for two seconds.
Muting a tab or switching off Activity in tabs puts it in Idle without its report.

The host filter applies to the list and to **Machines** below it. The current
machine always stays visible. **Find a terminal** searches all connected machines,
including hidden ones. It matches a tab's name, machine or displayed message,
never the terminal's contents. The list fills in as the usual activity sweep
reads layouts. A tab without a chosen name or cached title keeps its session
name and tab number. When available, the focused pane's chosen label or the
app reporting the visible activity comes first, as in **DB checks · Atlas tab 4**.
Finding these names takes no extra requests.

Closing the sidebar brings back the toolbar tabs and session search. Commands
offers **List tabs by state** and **List tabs by session** to switch between the
two sidebar layouts. By state saves `vertical_tabs: true` and `tabs_by_state: true`,
so older clients show Sidebar. The second key is absent for Top and Sidebar.
See [behavior and checks](parity-2026-11/terminals-by-state.md).

**Number tabs** in Interface → Sidebar and tabs is off by default
(`interface.tab_numbers`; the key is written only while it is `true`). When on,
each tab shows its position before its icons, in the toolbar and in sidebar tab
rows. It is the number `client.tab.goto` takes, counting from 1 in the session's
tab order, so a tab that moves takes the number of its new place. Sidebar rows
keep one column for the session's widest number, so icons and names stay in line
past nine tabs; with **Tabs fill available space** a pill's floor includes the
number. Local chrome only: no terminal is resized and nothing is sent.

**Show tab icons** in Interface → Sidebar and tabs saves a count from 0 to 5
(`interface.tab_icon_count`, default 1), with a small live preview. Zero removes
icons and their spacing; additional icons show distinct existing program glyphs
from cached pane metadata, focused pane first, then server pane order. Toolbar and
sidebar tabs share the choice, and a pane header draws its own pane's one glyph
while the count is above zero. **Use colour for tab icons** chooses Always, Active
pane (only its first representative glyph in the tab on screen), Active tab, or
Never. The local `interface.tab_icon_color` defaults to `"never"`, including
absent and unknown values; other stored values are `"always"`, `"active_pane"` and
`"active_tab"`. Only existing glyphs are tinted; labels, status and terminal
output stay unchanged. Always tints every header's glyph; Active pane and Active
tab tint it only while its pane has the keyboard. The inert active/inactive
preview uses the same renderer. Shell-theme styling remains deferred. See [count
checks](parity-2026-11/M2.8-tab-icons.md) and [colour checks and
limits](parity-2026-11/M2.8-tab-icon-colours.md).

**Tabs fill available space** in Interface → Sidebar and tabs is off by default
(`interface.tabs_fill_available_space`). When enabled, toolbar tabs share the
available track width, retaining overflow scrolling and at least 48 pt of window
drag space. Sidebar rows keep their layout; the saved choice applies whenever tabs
return to the toolbar. See [partial M2.8 checks and
limits](parity-2026-11/M2.8-tab-fill.md).

## Themes

Settings → Interface → Appearance offers **35 dark and 15 light** built-in chrome palettes:
**S2Code Dark** (`s2-dark`), the four classics (Midnight, Rosé Pine, Rosé Pine Moon
and Gruvbox Dark), all four Catppuccin flavours and 41 Rex macOS palettes. Search
by name, ID, appearance (`dark` or `light`), or source (`custom` or `ghostty`).
The swatches show the canvas and accent. The
[built-in catalogue](../src/chrome_theme/catalog.rs) lists each chrome ID,
terminal ID and display name in that order. Midnight is the default.
Choosing a palette applies it immediately. Each built-in pairs with a terminal
theme whose background is the chrome's ground. Until you pick a terminal theme yourself,
choosing a palette for the active appearance moves the terminal theme from Follow server to **Follow
chrome**, which declares the palette's paired theme to the server as below; a
terminal theme you picked is left alone.

**Match system appearance** is off by default. Turn it on to choose separate
**Light theme** and **Dark theme** palettes. The first time, your current theme
is copied into the matching slot; the defaults are Merino Light and Midnight.
The app switches to the corresponding slot when the operating system changes
appearance, including the paired terminal colours if you use **Follow chrome**.
Turning the switch off returns to your manual **Theme** without forgetting either slot.

**Custom themes.** Put files in `themes/` beside your `workspace.json`, usually
`~/.config/rex-rune/themes/` on Linux. `REX_CONFIG_DIR` changes the default
configuration folder; `--config <path>` uses the `themes/` folder beside that
specific settings file. Reopen the picker after adding or editing files. It
shows custom files first and installed Ghostty themes last. Ghostty files
listed in the **Ghostty** group do not need to be copied to the custom folder.

For example, save `after-hours.toml`:

```toml
name = "After Hours"
appearance = "dark"
ground = "#161d28"
ink = "#e6ebf2"
accent = "#97baff"

[terminal]
cursor = "#97baff"
palette.4 = "#97baff"
```

- `.toml` supports quoted strings, `#` comments, and optional `[terminal]`
  colours. Set `ansi = ["#000000", "#ff8080"]` (which can span several lines)
  or use indexed `palette.0 = "#000000"` entries.
- `.json` uses the same chrome keys and an optional `"terminal"` object. That
  object can contain `"ansi": ["#000000", "#ff8080"]` or
  `"palette": {"4": "#97baff"}`. Indexed entries take precedence over the array.
- Ghostty `key = value` files, including extensionless files, `.ghostty` and
  `.conf`, derive chrome from their existing terminal colours.
- `.itermcolors` reads iTerm2 XML plists with RGB background, foreground, cursor,
  selection and ANSI colours.

The chrome keys are optional. `appearance` is `light` or `dark`; without it,
the background determines the appearance. In addition to `ground`, `ink` and
`accent`, you can set `card`, `sidebar`, `popover`, `muted`, `accent2`, `live`,
`warning`, `danger`, `on_accent`, `terminal_selection`, `border_subtle`,
`border_strong` and `surface_raised`. Unset colours are derived in OKLab,
and chrome colours are adjusted as needed for contrast. The optional terminal
keys are `background`, `foreground`, `cursor`, `cursor_text`,
`selection_background`, `selection_foreground`, `ansi` and `palette`. The
paired terminal keeps its supplied colours; a custom file without terminal
background or foreground uses the derived `ground` and `ink`.

A custom file is saved as `custom:<filename-stem>` (for example,
`custom:after-hours`) and uses `name` as its label if supplied. If two readable
themes have the same stem, the first filename in sort order wins. Invalid
files and files over 256 KiB are skipped; symlinks to readable regular files
are allowed. A direct Ghostty choice is saved as `ghostty:<filename>`.
Missing imports fall back to Midnight without erasing the saved ID.

Terminal themes (Settings → Terminal → Theme). **Follow server**, the default,
declares nothing and shows whatever colours the server has, as long as this client
has never declared a theme. **Rex default colours**, **Follow chrome** (the chrome
palette's paired theme), any of the 50 built-ins, or a Ghostty theme file can
be declared. To pin a built-in independently of the chrome, use `named:rex/<id>`,
for example `named:rex/catppuccin_latte` or `named:rex/merino-light`. The ID is
the chrome ID except for `rose_pine`, `rose_pine_moon` and `gruvbox_dark`, whose
terminal IDs use hyphens instead of underscores. Themes are sent to the server
with Rex's `set_theme`, which the server applies to panes this client owns or
nobody owns; while another client owns a pane, the server keeps that client's
colours and applies ours when this client takes the pane. New tabs and splits are
created with the theme. Both pickers read Ghostty themes from
`$XDG_CONFIG_HOME/ghostty/themes` (default `~/.config/ghostty/themes`), then
`$GHOSTTY_RESOURCES_DIR/themes`, then `ghostty/themes` under each
`$XDG_DATA_DIRS` entry, and on macOS also from `/Applications/Ghostty.app`.
The first readable theme with a name wins. Selection and cursor-text
colours from a theme are drawn by this client. Rex keeps this client's last theme
for each pane across launches and applies it whenever this client owns the pane,
so once this client has declared any theme (remembered as
`terminal_theme_declared`, never cleared automatically), Follow server sends one
empty `set_theme`, Rex's own colours, to each pane this client owns or nobody owns:
once per pane per connection, when its stream starts, when this client takes it,
and again after a reconnect. A server without `set_theme` is reported once and the
choice is kept for other hosts. Under the same **Colours** card, **Keep program
backgrounds** (`terminal.keep_program_background`, off by default) keeps a
pane's own OSC 11 default background instead of substituting the chrome or
declared theme's background.

## Terminal display, selection and fonts

Headed cards include steady typography, cursor and selection previews. Cursor
style chooses Block, Bar or Underline as the local default; explicit program
requests win unless **Force style** is on. **Copy on selection** and **Primary
selection** work as described in [Terminal, search, selection and
clipboard](terminal.md#selection-and-local-history); both default off. Selection
foreground/background each offer Theme, Cell foreground and Cell background; equal
cell-derived colours use the cell's other colour for legibility. Rounded corners
are opt-in, preserving existing square selections. **Show key sequence hints**
controls both toolbar and floating chips without changing key dispatch. On macOS,
**Option key** chooses whether Option, or only the left or right one, acts as Alt
or types characters ([Shortcuts on
macOS](shortcuts.md#shortcuts-on-macos)). These preferences are saved under
`terminal`; existing top-level font keys and the default-off `generated_titles`
preference are unchanged.
Nothing changes ordinary output colours, server layout or ownership. The
settings-file path is in About. See [M2.5 evidence and
limits](parity-2026-11/M2.5.md).

**Fonts:** in Terminal settings, **Terminal font → Choose…** opens an anchored
searchable picker, with **Monospaced | All fonts**, a current check and a sample of
the highlighted requested face (missing glyphs can fall back). List rows keep the
UI font; the selected-family sample requests that family's face, so opening the
picker does not load every installed font. The catalog of installed families
(fontconfig's on Linux, Core Text's on macOS) is read once per launch, on a thread
of its own; without fontconfig on Linux the bundled families remain available.
Monospaced excludes proportional and mixed-spacing families; installed dual-width
CJK families count as fixed-pitch. **Font style** chooses the face of ordinary
text. **Advanced font settings** has line height (−20% to +100%), character
spacing (−3 to +12 points, or −30% to +100%), program bold/italic rendering, and an
ordered fallback list with Add, Move up/down and Remove. Switch between **pt**
and **%** beside the spacing value. Tab switches between monospaced and all
families while the picker is open. The subpage participates in Settings search
and Back/Forward history. Family changes take effect when you reopen the
client. The server and its sessions keep running.
The initial family is `JetBrainsMono Nerd Font`. An unavailable family uses SF
Mono, else Menlo, on macOS; Cascadia Mono, else Consolas, on Windows; and bundled
IBM Plex Mono on Linux, keeping the saved choice for when it is installed. Missing
glyphs come from the named fallbacks in order, then bundled IBM Plex Mono, then the
bundled Symbols Nerd Font, then automatic system fallbacks for other scripts and
symbols (on Linux and the BSDs, fontconfig's match for the character's script and
language); an empty fallback list uses only the latter three. The symbols font draws Powerline and Nerd Font icons in a prompt
when the terminal font has none; its wide icons (a folder, say) extend into the
next cell, as in a Nerd Font, so prompts leave a space after them, and Powerline
separators are a little shorter than the row. The launch font stack resolves only
the families you name. Font files are memory-mapped rather than
copied. Linux discovery of the automatic fallbacks includes fontconfig's fonts,
including fonts installed through Nix. Fallback faces supply missing glyphs
without changing the primary font's grid metrics; install a suitable CJK font,
such as Noto Sans CJK, for Chinese, Japanese and Korean. `--font` and
`--font-fallback` take precedence over saved family choices without replacing
them, so remove those flags from launchers when you want Settings to control the
family. Saved-versus-active help explains pending changes and launch overrides.
Style and metric preferences apply live to the grid, previews, sprites, cursor,
selection, find and mouse coordinates; only owned panes send new sizes, with no
ownership claim or split-layout change. Defaults preserve the existing metrics and
output. New values live under `terminal.font`; `font_family`, `font_size` and
`font_fallbacks` stay top-level. See [M2.6 checks and
limits](parity-2026-11/M2.6.md).

A host's default shell (empty means the server user's login shell) is used for
every new session, tab and split this client creates on that host. New tabs and
splits start in the source pane's shell directory on that server: a new tab or
split uses the focused pane; a pane-menu split uses the pane it names. The client
asks the server for the shell's process directory, so no OSC 7 or local path
lookup is needed; a foreground editor's directory is not used. If the read is
unavailable or takes over one second, creation uses the server's default
directory. Rex falls back to its home directory if the inherited directory no
longer exists. New sessions keep their existing default.

## Integrations, notifications and sounds

Settings → Integrations installs, updates or removes Rex's skill and session hooks
for Claude Code, Codex, OpenCode, Pi and OMP on this machine with the local `rex
skill` command. OMP reads the shared `~/.agents/skills/rex` skill used by Codex,
OpenCode and Pi; it does not have a Rex session hook. `rex skill` has no OMP agent
yet, so until it does, OMP's row changes Pi's skill: installing or removing it for
one does the same for the other. Each agent's row shows its state as a chip
(Installed, Update available, Not installed, Not found, Conflict or Unreadable)
beside the actions that state allows, and a skill several agents share is noted
once under the list. **Check again** refreshes the list. Every change is
previewed with a dry run first, showing the operations, paths and agents
affected by that shared skill. "Let agents name sessions" is passed to
every setup explicitly.

Desktop notifications through the freedesktop notification service when a program
in a pane you aren't looking at needs you, fails or finishes, and for
notifications programs send themselves (OSC 9 and OSC 777). Changes are tracked
per pane: a pane seen for the first time (at startup, after a reconnect, or when
it closes and comes back) is a baseline and never replays an old completion, and a
repeated report or a completion already announced is not announced again. Clicking
a notification raises the window and focuses the pane it came from, found again by
its host, session and block IDs; if that pane has closed, its tab is shown if it
still exists, with a notice, and no other pane is focused. Activity notifications
replace the previous one for their tab, whichever of its panes sent it, and Needs
you and Error use critical urgency. Seeing the tab closes its notifications,
including program messages sent from that tab (which remain separate, unreplaced
notes). Failed sends are dropped, but later notes can reconnect and send. Settings
→ Notifications shows the last service check and offers **Send test
notification**, even when desktop notifications are off; “sent” means the service
accepted it, not that the desktop displayed it. See [checks and
limits](parity-2026-11/M3.4-notification-quality.md). **Mute tab** in a tab's menu
keeps one tab quiet on this client only, until it is unmuted or closed: no
activity word, working dots or progress bar on it, no desktop notification from
it, and its panes leave the unread count.

An unread count: panes that need you or failed, and panes that finished while you
weren't looking. It shows after Activity in the sidebar's Sessions / Activity
switch, and goes to the desktop's launcher icon as a
`com.canonical.Unity.LauncherEntry` badge for `dev.shuv.rex-rune.desktop`, so the
launcher has to come from that desktop file (`scripts/install-desktop.sh` installs
it). Only the signal itself has been checked, on a private session bus; no dock
has been tested. Expected to show it: Dash to Dock (its source subscribes to the
signal and keeps `count` and `count-visible`), Ubuntu Dock (a Dash to Dock fork),
Plank (its source subscribes and forwards the entry to its dock items) and KDE
Plasma's task manager (not checked). GNOME Shell without such an extension isn't
known to show a badge. A dock that starts after the count last changed shows it
only at the next change.

Sound with notifications, off by default. With a state's Sound on, its
notification names a sound from your sound theme (`sound-name`:
`message-new-instant` when a program needs you, `dialog-error` when it fails,
`complete` when it finishes, `message` otherwise); with it off, the notification
asks the server for silence (`suppress-sound`). Rex Rune plays nothing itself, so
a sound needs that state's desktop notification on (Settings offers Sound only
beside it), and whether you hear it is up to the notification server: by their
source, GNOME Shell's plays `sound-name` and doesn't read `suppress-sound` (it
plays nothing without a sound hint anyway), and KDE Plasma's advertises sound
support while the parts of its server that were read don't use either hint; dunst,
mako and swaync weren't checked. The hints were checked against a stand-in server
on a private session bus, not on those desktops.

Settings → Notifications is a table of where each state shows: Tabs (the word or,
for Working, the dots and progress bar), Desktop, Count and Sound, for Needs you,
Fails, Finishes and Works, plus Desktop and Sound for messages from programs.
Settings saved by earlier versions keep their behaviour: Show activity in tabs
becomes every state's Tabs (and Count, which is new), and each state's
notification switch its Desktop, off wherever Desktop notifications was off. On
macOS the service row reports the bundle and permission state in macOS's own
words, and there is no launcher badge; see [the M11
record](parity-2026-11/M11-macos-notifications.md).

## Activity

Program activity on tabs. Programs that report their status with OSC 7501 (coding
agents, for example) mark their tab with a word when they need you ("Needs
approval", "Question", "Needs sign-in", "Needs input") or fail ("Error"), and with
"Done" when they finish in a tab you weren't looking at. A terminal bell that
rings out of sight marks its tab "Bell" until you see it. Progress that programs
report with OSC 9;4 draws as a thin bar under the tab's label (and under a split
pane's name) until they clear it or leave the foreground, with "Paused" (and its
percentage, if it gave one) or "Error" as a word when the report says so; a
working program's OSC 7501 percentage draws the same way when it sends no OSC 9;4.
A tab whose program is working shows three softly pulsing dots after its label, in
the toolbar and in the sidebar's tab rows, unless a word has its place. In a
split, each pane's header carries its own word, so you can see which pane needs
you. Each tab shows its focused pane's program icon, and a tab or pane you haven't
renamed takes the title its program sets (OSC 0 or 2), as a terminal window would,
without changing its name on the server. Needs a server with API revision 10.

Activity view. The sidebar's Sessions / Activity switch (or View Activity in
Commands, or the actions below) lists every pane that reports activity, across all
connected hosts, one row per pane: its name, its activity word, and a second line
with its program (only beside a name you chose), message, tab (and, in the
priority view, its session and host), and the last folders of its working
directory as the server reports it. Rows are grouped by priority (Needs you, Done,
Working, Finished, then Idle) or by session; the bar at the bottom of the list
switches grouping and shows or hides idle agents, which are off by default.
A pane's detail shows the pane's own message; a subtask's words stay on the
subtask's line, so nothing is listed twice.
Subtasks that a program reports as extra OSC 7501 records appear inside its row,
which grows by a line for each (Claude Code reports its background shells and
agents this way).
Panes of the same tab that sit next to each other in the list share one entry,
named after the tab, with a thin line between them; each pane is still pressed on
its own. By priority that joins a tab's panes within one section (a blocked pane
and a working one stay in their own sections); by session a tab is always whole.
Pressing a row, anywhere on it, selects its session and focuses that exact pane by its block ID; if
the pane has closed, or its host has gone offline, it says so and focuses nothing.
A session row, and the switcher's session rows, show the session's activity word
(when its programs have something to report and its state shows in tabs) and, when
two or more of its panes need you, their count. A session row in the sidebar also
draws a session's progress as the same thin bar its tab shows. The switcher, which
has no bar, names that progress instead, as a percentage or "Working". While
Activity is shown, the tab strip returns to the toolbar even with Tab position set
to Sidebar. Plain shells without a status report never get a row.

While anything shows activity (a state's Tabs, Desktop or Count channel, or the
Activity view), every connected session's panes are probed for their status,
title, process and working directory on one paced queue, so the view and session words cover sessions
this client never opened; a probe never replaces a live report, and an outdated
status read is asked again. Upstream's Activity popup, its toolbar chip and its
elapsed times are not part of this fork.
