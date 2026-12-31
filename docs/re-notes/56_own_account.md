# The signed-in account: QR code, profile, picture, devices, invites and suggestions

Read from the source of the public library `zca-js` 2.4.0 (MIT, npm), one file of `dist/apis` for each
request. No traffic was captured, and nothing here changes how requests are encoded or signed. Unless a
row says otherwise, `params={encodeAES(body)}`, in the address for GET and in the form for POST.

| What | Request | Body |
| :--- | :--- | :--- |
| QR code of the account | POST `{friend}/api/friend/mget-qr` | `fids: [own id]`; answers id → address of a picture |
| Read the profile | GET `{profile}/api/social/profile/me-v2` | `avatar_size, imei` |
| Name, birthday, gender | POST `{profile}/api/social/profile/update` | `profile: "{name, dob: YYYY-MM-DD, gender: 0 male \| 1 female}", biz: "{}", language` |
| Introduction | POST `{profile}/api/social/profile/status`, `params` in the address | `status` |
| Pictures used before | GET `{profile}/api/social/avatar-list` | `page: 1, albumId: "0", count, imei` |
| Use one of them again | GET `{profile}/api/social/reuse-avatar` | `photoId, isPostSocial: 0, imei` |
| New picture | POST multipart `{file}/api/profile/upavatar`, part `fileContent` | `avatarSize: 120, clientId` (own id and the time)`, language, metaData: "{origin, processed}"` |
| Linked devices | GET `{aext}/api/devices/linked` | `imei` |
| Invites and suggestions | GET `{friend}/api/friend/recommendsv2/list` | `imei` |

- `isPostSocial: 0` keeps a change of the picture out of the timeline.
- The picture is cut to a square of 640 points and sent as JPEG.
- The last list is `recommItems[].dataInfo`; `recommType` is `1` for a suggestion and `2` for someone who
  asked to be a friend. `recommInfo` holds their `message`, or in `customText` where Zalo knows them from.
- `221` for the devices means "try again later".
- A business account can only change its introduction here: `biz` would have to carry its whole business
  profile, and an empty one could wipe it.
- The QR picture is loaded only from hosts of Zalo (`endpoints::is_zalo_media_url`).
- After a change the name and picture are read again, so the whole app shows them.

Still to be confirmed on a real account:

- Every request above: none was sent to Zalo.
- What the list of devices holds. The library only counts them, so a device without a name is shown as
  "1 máy tính đã liên kết". There is no known request that signs another device out.
- No request is known that hides a suggestion, so hiding one stays on this computer.

**Verification:** `tests/own_account.rs`, `tests/gpui_chat_tools.rs` (synthetic payloads).
