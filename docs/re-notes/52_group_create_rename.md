# Create a group and rename it for everybody

Read from the source of the public library `zca-js` 2.4.0 (MIT, npm), files
`dist/apis/createGroup.js` and `dist/apis/changeGroupName.js`. No traffic was captured, and nothing
here changes how requests are encoded or signed.

```
POST {group}/api/group/create/v2?{common}&params={encodeAES(body)}      (empty form)
body = {clientId: <ms>, gname, gdesc: null, members: [id], membersTypes: [-1, …], nameChanged: 0|1,
        createLink: 1, clientLang, imei, zsource: 601}
answer = {groupId, groupType, sucessMembers: [id], errorMembers: [id], error_data: {code: [id]}}

POST {group}/api/group/updateinfo?{common}       form: params={encodeAES(body)}
body = {grid, gname, imei}
answer = {status}
```

- `params` of the first request goes in the URL although it is a `POST`; the other one uses the form,
  as `/api/group/invite/v2` does (`46_group_invite.md`).
- After a rename the server tells every device with a group control event
  (`48_group_member_events.md`), which also gives the notice line in the conversation.

Still to be confirmed on a real group:

- The error code when only admins may change the name. The client shows the server's own words.
- Whether the server takes a group of two. The client asks for at least two other people, as Zalo does.

**Verification:** `tests/group_create.rs` (synthetic payloads).
