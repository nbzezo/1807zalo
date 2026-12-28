# Group membership notices (`act_type: "group"`)

## Symptom

A group showed no line when a member joined, left, was added or was removed.

## Cause

These changes are not chat messages. They arrive as control events, in the same
`controls[]` list as `mute`, `typing` and `file_done` (WebSocket `cmd` 601/602/603 and
`lp_control`). No code read `act_type: "group"`, so the events were dropped.

## Data

```json
{
  "actionId": "…",
  "content": {
    "act_type": "group",
    "act": "join",
    "data": "{\"groupId\":\"<group>\",\"groupName\":\"…\",\"sourceId\":\"<uid>\",\"updateMembers\":[{\"id\":\"<uid>\",\"dName\":\"<member>\",\"avatar\":\"…\",\"type\":0}],\"time\":\"<ms>\",…}"
  }
}
```

- `act`: `join`, `leave`, `remove_member`, `block_member` are handled. Other group acts
  (`update_setting`, `update`, `new_link`, `add_admin`, `remove_admin`, pin/board acts,
  `join_request`) give no membership notice. Every group act that carries a `groupName`
  updates the group's name (see "Group rename").
- `data` is a JSON string or an object.
- `sourceId` is the member who caused the change. For a join by link and for a leave it
  equals the member in `updateMembers`; for an add or a removal it is another member.

**Evidence status:** the shape above follows the event model of the public `zca-js`
client (`group_event` listener). It has not yet been checked against a capture from a real
account in this repository. The parser is read-only and ignores anything that does not
match, so a mismatch shows as "no notice", not as a wrong one. Replace this paragraph with
a capture reference once one exists.

## Change

- `src/group_events.rs` parses the four membership acts and builds one
  `MessageKind::System` row per event, sent to the UI as a `LiveThreadsUpdated` batch for
  the group thread. System rows render as a centred notice and do not count as unread.
- Row id is `sys_grp_<act>_<group>_<time>_<first member>_<count>`, so the same event
  from the WebSocket and from `lp_control`, or replayed after a reconnect, merges into one
  row. An event with neither `time` nor `actionId` is dropped.
- The acting member's name is looked up in the known 1-1 conversations. When it is not
  known the notice uses the passive form ("… đã được thêm vào nhóm", "… đã bị xóa khỏi
  nhóm").
- An initial-cursor `lp_control` poll does not produce notices, like the other control
  events replayed from history.

No request, signing or frame behaviour changes.

## Verification

- `tests/group_member_events_regressions.rs` (synthetic payloads, no network).
- Not yet tested against a live group.

## Group rename

**Symptom:** a group renamed on the phone kept its old name in the app, also after a restart.

**Cause:** `adopt_thread_name` and the `threads` upsert only let a non-contact name replace a
placeholder, so the new name from `getlg/v4` + `getmg-v2` was dropped once a real name was
stored. The `update` control event was ignored.

**Change:**

- After each successful `get_groups` the worker sends `GroupNamesSynced`; the GUI applies the
  names (`chat::apply_server_group_name`) and stores them (`MessageStore::sync_group_names`).
- Any `act_type: "group"` event with a non-empty `groupName` does the same right away.
- `act: "update"` whose name differs from the last known server name adds the line
  "… đã đổi tên nhóm thành “…”" (id `sys_grp_rename_<group>_<time>`). An update with the same
  name (avatar change) or for a group whose name is not known yet adds none.
- An event older than the last applied event or than the last group list is ignored.
- A group with a local alias ("tên gợi nhớ") keeps the alias and still gets the line.

**Evidence status:** that act `update` means "group details changed" and carries `groupName`,
`sourceId` and `time` follows the public `zca-js` model. It is **not verified** against a real
capture. If the shape differs, the name still changes at the next group list refresh; only the
immediate update and the line are missing.

**Verification:** `tests/group_rename_regressions.rs` (synthetic payloads, `:memory:` SQLite).
