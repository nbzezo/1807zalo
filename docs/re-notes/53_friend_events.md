# 53 — Friendship changes (`act_type: "fr"`)

## Symptom

Nothing was shown when somebody accepted a friend request or sent one. A friend made after signing in
could not be added to a group until the next "Đồng bộ", because the list of friends was read only then.

## Data

Control events, in the same `controls[]` list as `group`, `mute` and `typing` (WebSocket `cmd`
601/602/603 and `lp_control`).

| `act` | `data` | Meaning |
| :--- | :--- | :--- |
| `add` | user id | the two are friends now |
| `remove` | user id | no longer friends |
| `req_v2` | `{fromUid, toUid, src, message}` | `fromUid` asks `toUid`; `req` repeats it and is ignored |
| `reject`, `undo_req` | `{fromUid, toUid}` | the request was turned down or taken back |

`data` is an object or a JSON string. Other acts (`block`, `seen_fr_req`, `pin_*`) are ignored.

**Evidence status:** taken from the event model of the public `zca-js` client (`friend_event`). Not yet
checked against a capture from a real account. The parser only reads, and ignores what does not match.

## Change

- `src/friend_events.rs` parses the events. The worker looks up the name, sends the conversation with a
  system line (`sys_fr_<user>_<actionId>`), then `FriendshipChanged`.
- The window keeps its list of friends in step and tells the user once per new status, so the copy of an
  event from the second channel stays silent.
- The events carry no time, so a line is stamped on receipt. The worker asks the database whether the
  line was told (`FriendEvent::was_told`) before it sends the conversation: an event repeated after a
  restart or reconnection must not lift the conversation again.
- An initial-cursor `lp_control` poll gives no friend events.
- Group membership events also send `GroupMembersChanged`: known members are read again. While a name is
  tagged, members read more than a minute ago are read again too.

No request, signing or frame behaviour changes. Tests: `tests/friend_events.rs`, `tests/gpui_live.rs`,
`tests/gpui_workspace.rs`.
