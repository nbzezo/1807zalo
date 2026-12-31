# Polls, contact cards, shared reminders and bank accounts of a conversation

Read from the source of the public library `zca-js` 2.4.0 (MIT, npm), one file of `dist/apis` for each
request, and from payloads other public clients keep as examples. No traffic was captured, and nothing
here changes how requests are encoded or signed. Ids of groups and people are bare. Unless a row says
otherwise, `params={encodeAES(body)}`, in the address for GET and in the form for POST.

`{group_poll}`, `{file}`, `{friend}` and `{zimsg}` are hosts of the login answer. The board is
`endpoints::GROUP_BOARD`.

| What | Request | Body |
| :--- | :--- | :--- |
| Make a poll | POST `{group_poll}/api/poll/create` | `group_id, question, options: [text], expired_time` (ms, `0` never)`, pinAct: false, allow_multi_choices, allow_add_new_option, is_hide_vote_preview, is_anonymous, poll_type: 0, src: 1, imei` |
| End a poll | POST `{group_poll}/api/poll/end` | `poll_id, imei` |
| Address of a QR code | POST `{friend}/api/friend/mget-qr` | `fids: [id]` |
| Contact card to a person | POST `{file}/api/message/forward` | `ttl: 0, msgType: 6, clientId, msgInfo, toId, imei` |
| Contact card to a group | POST `{file}/api/group/forward` | `ttl: 0, msgType: 6, clientId, msgInfo, visibility: 0, grid` |
| Reminder of a group: new | POST board `/api/board/topic/createv2` | `grid, type: 0, color, emoji, startTime` (ms)`, duration: -1, params: "{title}", repeat, src: 1, imei, pinAct: 0` |
| … change | POST board `/api/board/topic/updatev2` | the same with `topicId`, without `src`, `pinAct: 2` |
| … remove | POST board `/api/board/topic/remove` | `grid, topicId, imei` |
| … list | GET board `/api/board/listReminder` | `objectData: "{group_id, board_type: 1, page: 1, count, last_id: 0, last_type: 0}", imei` |
| Reminder of two people: new | POST board `/api/board/oneone/create` | `objectData: "{toUid, type: 0, color, emoji, startTime, duration: -1, params: {title}, needPin: false, repeat, creatorUid, src: 1}", imei` |
| … change | POST board `/api/board/oneone/update` | `objectData` with `reminderId`, without `creatorUid` and `src` |
| … remove | POST board `/api/board/oneone/remove` | `uid, reminderId` |
| … list | GET board `/api/board/oneone/list` | `objectData: "{uid, board_type: 1, page: 1, count, last_id: 0, last_type: 0}"` |
| Accounts kept on Zalo | GET `{zimsg}/api/transfer/list` | `page: 0, limit` |
| Keep an account | POST `{zimsg}/api/transfer/create` | `bin, bank_number, holder_name, language` |
| Send an account | POST `{zimsg}/api/transfer/card` | `binBank, numAccBank, nameAccBank, cliMsgId, tsMsg, destUid, destType` (`1` for a group) |

- `msgInfo` is a JSON string `{contactUid, qrCodeUrl, phone?}`. `phone` is there only when the user turned
  "Gửi kèm số điện thoại" on.
- `repeat` is `0` never, `1` daily, `2` weekly, `3` monthly.
- An account without a name of its owner is sent with `---` in its place. `-263` means that the account is
  kept already, `810` that Zalo found something wrong with it.
- The answer to an account that is sent is empty: Zalo makes the message itself. So there is no echo; the
  conversation shows the message when it comes. The same is true for a poll and a reminder.

## What comes back in a conversation

- **Reminder:** `chat.ecard`. The entry of `params.actions` with `actionId: "action.open.reminder"` holds
  it in `data`: `reminderId` (or `topicId`), `startTime`, `repeat`, `creatorId`, and `title` in `params`.
- **Bank account:** `chat.webcontent` with `action: "zinstant.bankcard"`. When `params` does not name the
  bank, number and owner, they are read from the template on `zinst-stc.zadn.vn` (`bank_bin`,
  `number_text`, `pc_element` or `holder`). No other host is asked.
- **It is time:** a control event `remind_topic` (a group) or `remind_reminder11` (two people) with
  `remindType`: `0` thirty minutes before, `1` on time, `2` a day before.

## The code a banking app scans

It is made here, not by Zalo: the text of VietQR (Napas 247, EMV) with the BIN, the number, currency `704`
and country `VN`, without an amount, closed by a CRC-16/CCITT-FALSE. The example Napas gives ends with
`2E2E`, and so does what the client makes from the same values.

## Rules the client keeps

- Requests that make something go to one host and are never sent again by themselves. When the connection
  broke before the answer, the window says that Zalo may have done it and asks to look first.
- Only a contact card shows in the conversation before the answer; it can be sent again from there.

Still to be confirmed on a real account:

- Every request above: none was sent to Zalo.
- Whether someone who gets a card without `phone` can still find the number through the QR code.
- Whether every banking app reads the code.
- Whether a reminder of two people tells both of them that it is time.

**Verification:** `tests/shared_reminders.rs`, `tests/bank_accounts.rs`, `tests/chat_tools_model.rs`,
`tests/contact_card_regressions.rs`, `tests/gpui_chat_tools.rs` (synthetic payloads).
