# Data-loss reports of other sync clients, as scenes of this engine

For developers: what went wrong in other sync programs, tried on this one.

Reports from the public trackers of nextcloud/desktop (NC),
opencloud-eu/desktop (OC) and opencloud-eu/opencloud (OCS), open or closed
from 2025-12-29 to 2026-12-29 (two older ones where named), in which files
were lost, overwritten, wrongly deleted, or came back. Only the order of
events is taken from them, no code. Collected on 2026-12-29.

"Ours" is what docs/sync.md of the Hearth repository says must happen. It is
a claim until the scene has run; the last column has the result. Scenes without a
file name are in `crates/core/src/tests/others_reports.rs`. They run on the
test kit's disk and Hearth, not on a real disk or server.

Run on 2026-12-29 on Linux (GitHub), with E140 and E141 in. OC 1375 has a test
on a real disk too: `a_folder_that_cannot_be_entered_is_refused_not_listed_empty`
in `crates/fs/src/linux/tests.rs`.

| Report | What happens there | Ours, by the plan | Scene | Result |
| --- | --- | --- | --- | --- |
| NC 10868 | Files renamed or moved, undone before the sync: gone on both sides | A rename is followed by file id; undone, nothing is deleted | `nextcloud_10868_renames_undone_at_once_lose_nothing` | passes |
| NC 11153 | A new folder renamed at once is deleted, with what is put in it | One folder under its new name, contents kept | `nextcloud_11153_a_new_folder_renamed_at_once_keeps_what_goes_into_it` | passes |
| NC 10137 (pulls 10134, 10135, 10136) | A folder renamed elsewhere while a program saves into it: the save is lost | The save stays, at the new place or in a folder made again under the old name | `nextcloud_10137_saves_into_a_folder_another_device_renames_stay` | passes |
| NC 9318 | A file will not download; its folder is copied; the original is deleted | A 404 is never a deletion (R22); both folders stay | `nextcloud_9318_a_folder_copied_beside_one_that_fails_to_download_stays` | passes |
| NC 10087 | Composed and decomposed forms of a name taken for two items: deleted on the server | One name in NFC; nothing is sent | `nextcloud_10087_the_other_unicode_form_of_a_name_is_the_same_name` | passes |
| NC 9721 | A file moved on the web vanishes on the device | Moved on the device | `cells.rs`: `file_none_move_moves_locally` | passes |
| OC 1375 | A folder loses its execute right: its files are deleted on the server | A folder that cannot be read is listed `denied`; nothing in it is deleted | `opencloud_1375_a_folder_that_cannot_be_entered_deletes_nothing` | passes since E140: nothing was deleted, but the folder was not listed at every rest |
| NC 11114, 9464 | A team folder or share leaves: the device's folder is deleted, ignored and unsent files too | The folder stays whole, listed `no_longer_shared` (R6); when it is shared again it comes from Hearth and the old folder is kept in `.hearthsync/recovered/` (E144) | `nextcloud_11114_a_team_folder_that_leaves_keeps_everything_on_the_device`; `rulings_r20_r41.rs`: `e6_a_share_that_leaves_and_returns_is_synced_again` | passes |
| OC 1373 | The opposite wish: files stay on the computer after access ends | They stay here too, by decision (R6) | as NC 11114 | passes |
| NC 11547 (pull) | A folder deleted on the server takes ignored, new and edited files with it; the change keeps them on the device, not sent | Ignored files stay on the device; new files and edits also go up again (rows B, F) | `nextcloud_11547_a_folder_deleted_there_keeps_what_was_never_sent` | passes |
| NC 5342 (2023), 8577 (2025-08), 10089, 11449; OC 1040 | A deleted folder comes back from a device that could not remove its copy, or stays as empty folders | The copy waits, listed `in_use`, is never sent up, and goes later | `nextcloud_5342_a_folder_deleted_there_with_an_open_file_here_never_returns` | passes |
| NC 10796 | Files deleted in a share come back, also after the client was off | They stay deleted | `nextcloud_10796_files_deleted_in_a_share_stay_deleted_over_a_stop` | passes |
| OCS 2765; OC 830; NC 11665 | The server fails or says "not found" for what is there: deleted on the devices | Only the feed, a mount that left or a finished listing removes; a failed request never does | `opencloud_2765_not_found_for_what_is_there_deletes_nothing` | passes |
| OCS 2971 | The same, and devices then delete on the server | Nothing is deleted on Hearth. A finished listing that wrongly leaves items out is believed: see below | `opencloud_2971_a_listing_that_leaves_a_folder_out_deletes_nothing_on_hearth` | passes |
| OC 1379 | An edit saved before the device removes its copy is deleted with it | Looked at under a temporary name first; the edit goes up again (row B) | `opencloud_1379_an_edit_before_the_removal_is_kept`; `r52.rs`: `r52_an_edit_that_lands_during_a_delete_goes_back_and_up` | passes |
| NC 11744 | An edit of a file just deleted on the server is refused for ever | It goes up as a new file (row B) | `nextcloud_11744_an_edit_sent_to_a_file_just_deleted_goes_up_as_new` | passes |
| NC 11699 | A delete is sent without a condition and takes a newer content | Every delete names the version seen (I3); the newer content stays (row E) | `nextcloud_11699_a_delete_never_takes_a_content_the_device_has_not_seen`, `nextcloud_11699_a_save_made_while_the_question_stands_is_not_deleted` | passes |
| OC 1377 | A file made where a new one is about to land is overwritten (virtual files) | Both contents stay, one as a conflict copy | `opencloud_1377_a_file_made_where_a_download_will_land_is_kept` | passes |
| NC 9858 | Lock files come and go; the folders above are deleted on the server | Only the lock files go | `nextcloud_9858_lock_files_that_come_and_go_take_no_folder_with_them` | passes |
| NC 10645 | A save that renames the old file to an ignored name never reaches the server | The new file goes up; the backup stays on the device | `nextcloud_10645_saving_over_a_backup_with_an_ignored_name_goes_up` | passes |
| NC 9641, 11044 | A file moved in from outside is deleted instead of sent | No base, so it is new and goes up | `nextcloud_9641_a_file_moved_in_from_outside_goes_up` | passes |
| NC 10099 | A file put into a read-only share is deleted | It stays, listed `read_only` | `nextcloud_10099_a_file_put_into_a_read_only_share_stays` | passes |
| NC 11185 | Two names of one file break the journal; one is found lost at each sync | Two files on Hearth, quiet at rest | `nextcloud_11185_two_names_of_one_file_are_two_files_at_rest` | passes |
| NC 10537 | After a burst of writes and deletes a deleted file is back | It stays deleted | `nextcloud_10537_a_burst_of_writes_and_deletes_brings_nothing_back` | passes |
| NC 11691 | A 503 right after an upload: recorded as synced, then deleted on the device (encrypted folders) | The file stays and is on Hearth in the end | `nextcloud_11691_an_upload_that_fails_at_any_request_keeps_the_file` | passes |
| NC 10547 | After a power cut, empty files replace the server's | Flushed before they are put in place; nothing is sent | `nextcloud_10547_a_power_cut_during_downloads_sends_no_empty_file` | passes |
| NC 10521 | What the client will not sync is deleted on the server (File Provider) | What a device does not sync it does not delete (R21) | `rulings_r20_r41.rs`: `r21_a_folder_is_not_deleted_on_hearth_over_what_the_device_does_not_sync` | passes |
| NC 11270 | Files deleted by sync skip the computer's trash | The same here, by decision (R55): they are in Hearth's trash. See below | `r52.rs`: `r52_a_delete_on_the_web_keeps_no_copy_on_the_device`; `mass_removal.rs`: `outside_storage_follows_hearth_with_no_copy_on_the_device` | passes |
| OC 1098 | Files cut short or padded with zeros on saving (Windows virtual files) | We have no virtual files | none | not covered |
| OC 1378 | "Move and rename" onto the same place deletes the file (their menu) | We have no such command | none | not covered |
| NC 11429 | An encrypted upload sends one of two chunks, and the file is deleted on the device | Encrypted folders are not synced yet | none | not covered |

## What these scenes do not show

- OCS 2971, a finished listing that leaves out what is there. The device asks
  for a whole listing only after its cursor has expired or was refused. It
  then believes the answer and removes the synced copies. More than 100
  files are asked about first; Hearth keeps its own.
- NC 11270 on outside storage without a trash: what is deleted there is kept
  nowhere, by the decision of 2026-12-06 (docs/decisions.md).
- Anything of Windows or macOS beyond the names and the open files the test
  disk plays.

## Left out

By their titles, not read further: reports on virtual files, on the macOS
File Provider, on their windows, menus, icons and sign-in, and on their
encrypted folders (NC 10983, 11036, 11213). Their faults lie in parts this
engine does not have.
