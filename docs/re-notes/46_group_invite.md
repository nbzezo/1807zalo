# Add members to a group

Read from the `app.asar` of an installed Zalo PC (static client code, no traffic captured):

```js
static inviteMemberV2({grid, members, memberTypes}) {
  // grid = getGroupIdFromConversationId(grid)
  body = {grid, members, memberTypes, imei: getZaloClientID(), clientLang: getCurrentLanguageName()}
  POST getGroupDomain() + "/api/group/invite/v2?" + commonParams
  "params=" + encodeURIComponent(encodeAES(JSON.stringify(body)))   // commandId 12444
}
```

- Same host, encoding and common parameters as `/api/group/leave` (11189).
- The older `/api/group/invite` (11186) sends only `{grid, members}`. `/api/group/invite/multi`
  (12605) adds one member to several groups and defaults its `memberType` to `-1`.

Not shown by that code, so still to be confirmed on a real group:

- `memberTypes` is sent as one `-1` per member, taken from the default of `invite/multi`.
- The answer is read as `errorMembers: [id]` and `error_data: {code: [id]}`. Because this shape is
  unconfirmed, the client reads the member list back and only reports people found there as added.
