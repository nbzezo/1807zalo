# Manage a group and find shared groups

Read from the source of the public library `zca-js` 2.4.0 (MIT, npm), one file of `dist/apis` for each
request. No traffic was captured, and nothing here changes how requests are encoded or signed.
All paths are on `{group}`, with `params={encodeAES(body)}`; `grid` is the bare group id.

| What | Request | Body beside `grid` |
| :--- | :--- | :--- |
| Add or remove a deputy | GET `/api/group/admins/add`, `/admins/remove` | `members: [id], imei` |
| Give the group away | GET `/api/group/change-owner` | `newAdminId, imei, language` |
| Remove a member | POST `/api/group/kickout` | `members: [id], imei` |
| Keep out, let back in | GET `/api/group/blockedmems/add`, `/blockedmems/remove` | `members: [id]` |
| Who is kept out | GET `/api/group/blockedmems/list` | `page, count, imei` |
| Who waits, answer them | GET `/api/group/pending-mems/list`, `/pending-mems/review` | `imei`; `members: [id], isApprove: 0\|1` |
| Link: read, new, off | GET `/api/group/link/detail`, `/link/new`, `/link/disable` | `imei` for the first two |
| Settings | GET `/api/group/setting/update` | every setting, `imei` |
| Disband | POST `/api/group/disperse` | `imei` |
| Picture | POST multipart `{file}/api/group/upavatar`, part `fileContent` | `avatarSize, clientId, imei, originWidth, originHeight` |

- `setting/update` takes all settings at once, so the client sends back what `getmg-v2` gave it with one
  value changed. It never sends a change before the present settings were read.
- An answer without an error can still name people it refused: `errorMembers`, `error_data`, and for a
  review a code for each person (`0` done, `178` in the group already).
- Leaders, settings and members come from `/api/group/getmg-v2`, which the client already used. Shared
  groups are found in its `memVerList` for the groups in the list of conversations; no other request.
- After a change the server tells every device with a group control event (`48_group_member_events.md`).

Still to be confirmed on a real group:

- Every request above: none was sent to a real group.
- `lockViewMember` is said to work in communities only. After a change of a setting the group is read
  again, and the user is told when Zalo did not keep it.
- Whether `memVerList` is complete for very large groups. If not, a shared group could be missing.

**Verification:** `tests/group_admin.rs` and the group tests in `tests/gpui_live.rs` (synthetic payloads).
