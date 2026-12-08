# Activity from programs (#11)

A program can show entries in Rex Rune's Activity list without having a pane, and receive the click when someone picks one. Axel uses this for threads whose conversation tab is closed ([axel#21](https://github.com/kitten-lily/axel/issues/21)). It uses Rex's client actions, so it needs no change to the Rex server.

## Consent

Each saved host has an **Activity from programs** switch in Settings → Remote Hosts. It is off for every host, this machine's included, until the person turns it on, and it is separate from Remote control. While it's off:

- puts and withdraws are answered `refused`;
- Rex Rune says once per host and launch which client asked.

Turning it off drops that host's entries at once. The switch is saved by endpoint (`activity_from_programs` in workspace.json), so a host whose endpoint changes starts off again.

## Finding Rex Rune

Rex Rune declares two client actions with `client.keymap`: `client.activity.put` and `client.activity.withdraw`, each with a strict argument schema. Rex checks arguments against that schema before a request reaches Rex Rune, and Rex Rune checks them again.

A publisher finds Rex Rune clients by listing clients (`client.list`) and keeping those whose `client.inspect` actions include `client.activity.put`. It then calls `client.perform` on each one. Several Rex Rune windows on one server each get their own entries.

## Publishing

`client.activity.put` arguments:

| Field | | |
| --- | --- | --- |
| `provider` | required | The program's name for itself, 1–128 printable ASCII characters, no spaces. |
| `id` | required | The entry's ID within the provider, with the same limits. |
| `title` | required | The row's name. Control and formatting characters are removed; up to 80 characters are kept. |
| `state` | required | `working`, `blocked`, `error`, `done` or `idle`. Rows rank like pane rows: Blocked and Error under **Needs you**, and so on. Idle shows only with idle rows turned on. |
| `detail` | | One line under the name, up to 200 characters. |
| `session_id` | | Groups the row with that session when Activity is grouped by session. Ignored if the session isn't on that host. |
| `block_id` | | The pane the entry is about. While that pane has a row of its own in the list, the entry is hidden, so an item shows once. If the pane has no row (not open, or hidden by the filters), the entry stays. |
| `activatable` | | `true` if the program takes clicks. Without it, the row is information only. |
| `ttl_s` | | How long the entry lasts, 30–900 seconds, default 300. |

Putting the same entry again updates it in place. Its position in the list and whether it was seen don't change. A change to `done` shows as an unseen Done until clicked; renewing `done` doesn't make it unseen again.

`client.activity.withdraw` takes `provider` and an optional `id`. Without `id`, it removes all of that provider's entries from that publisher. Withdrawing an entry that isn't there succeeds.

A host holds at most 64 entries. A new put beyond that is refused, but updates to existing entries still work.

## Who an entry belongs to

An entry is keyed by host, publisher, provider and ID. The publisher is the client ID that Rex attaches to the request (`requester.client_id`), not anything in the arguments. A second program that uses the same `provider` and `id` gets an entry of its own, and can't change or withdraw the first one's.

Each row's help text names the client as Rex identified it ("Shown by …"), so a program's own name for itself is never the only clue to where a row comes from.

## Leases and reconnects

Entries live only in memory and expire `ttl_s` after the last put. A publisher puts its entries again well before they expire; every `ttl_s / 2` works. That covers both directions:

- A publisher that dies stops refreshing, and its rows are gone within `ttl_s`.
- A restarted Rex Rune starts empty and fills at the next refresh. The publisher should also find clients again on each refresh, so it reaches a Rex Rune with a new client ID.

A publisher keeps its client ID across a dropped connection if it was attached to something (for example `session.attach_all`) and reconnects with its reconnect token within about a minute. A publisher that reconnects without the token, or after a clean close, is a new client. Its old entries stay until they expire, alongside the new ones, unless it withdraws them before closing.

Rex Rune keeps entries across its own short reconnects, because its client ID doesn't change either.

## Clicks

Clicking an activatable row sends `client.perform` with `client.activity.activate` to the publisher that put the entry:

- `args` is `{provider, id}`;
- `session_id` is the session Rex Rune shows on that host;
- `origin` is `click`;
- `timeout_ms` is 10000.

Before sending, Rex Rune checks again that the entry hasn't expired, that the host still allows it and is connected, and that no click on this row is still waiting. The request is detached, so Rex Rune keeps answering and reading layouts while the publisher works. The publisher's handler may call Rex, or Rex Rune, before it answers.

The publisher declares `client.activity.activate` and answers with `client.reply`:

- `{"target": {"session_id", "window_id", "block_id"?}}`: Rex Rune shows that tab itself. Each Rex Rune window keeps its own tab (#237), so a tab the publisher opens or focuses through Rex would not come forward on its own. A tab opened just before answering is waited for, like any navigation.
- `null`: done, and nothing to show.
- An error, or no answer in time: Rex Rune reports it.

If the answer is `not_found`, the publisher has gone for good, so all of that publisher's entries on the host are removed.

## Trying it

- `examples/activity_publisher.rs` is a publisher that runs against a live Rex Rune. It puts a demo entry, changes its state from stdin, and opens or returns a shell tab on click.
- `scripts/activity-transport-private.py` with `examples/activity_transport_probe.rs` checks the Rex side on a disposable server:
  - discovery;
  - sender IDs;
  - schema checks;
  - a returned target;
  - the deadlock a nested request causes when the caller waits inline;
  - resumed, dropped and closed publishers.

Desktop notifications and the unread count leave provided entries out for now.
