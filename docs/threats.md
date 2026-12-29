# What could go wrong, and what stops it

The worst thing Lever can do is tell you a contract is safe from change when it is not. This list starts there. Each row names the test that stops the problem, or says that nothing does. A test (`threats_name_real_tests`) fails if a row names a test that does not exist.

## Lever gives a wrong answer

| What could go wrong | What stops it | Test |
| --- | --- | --- |
| A contract can replace its code, and Lever says it cannot | Both network calls that replace code are looked for in the compiled code, not in the docs or the function names | `update_current_contract_wasm_means_replaceable`, `executable_ref_update_also_means_replaceable` |
| A function called `upgrade` is reported as an upgrade although the contract cannot replace its code | Lever checks that the compiled code can do it | `upgrade_named_functions_only_replace_code_where_the_wasm_can` |
| A failed read is shown as "no wait" | It is an error | `an_unread_clock_is_an_error_not_a_missing_wait` |
| A wait is shown, and a switch can skip it | The upgrade is simulated with each switch and delay setting that might remove the wait | `an_emergency_switch_that_removes_the_wait_is_found_with_everyone_who_signs`, `a_delay_that_can_be_set_to_zero_is_found` |
| The skip test could not run, and Lever says the wait holds | It is shown as not tested | `a_batch_that_cannot_run_is_not_an_answer` |
| A failed read is shown as "nothing is frozen" | It is shown as not read | `an_unread_freeze_setting_is_not_reported_as_no_freeze` |
| A failed lookup is shown as "no declaration" | It is shown as not read | `a_failed_registry_lookup_is_not_reported_as_no_declaration` |
| Lever names one role although others can also make the call | Every role is tried, and also an outsider with no role | `every_role_that_can_call_is_found_not_just_the_first`, `who_is_never_one_role_when_several_or_anyone_can_call` |
| Anyone can make the call, and Lever names an admin | The outsider's success is reported | `a_function_open_to_any_signer_is_marked_so` |
| The admin is another contract, and the real keys stay hidden | The path is followed to the owner's keys | `min_keys_counts_the_keys_behind_an_owner_contract` |
| The keys behind an admin cannot be read, and Lever counts them anyway | The answer is "cannot check" | `min_keys_cannot_judge_an_unresolved_holder_and_pending_roles_hold_no_power` |

## Someone tries to fool Lever

| What could go wrong | What stops it | Test |
| --- | --- | --- |
| A new build hides an upgrade in a function with a harmless name | `lever compare` follows what the function does | `a_harmless_name_that_replaces_the_code_is_caught` |
| A new build quietly drops a signature check | `lever compare` reports it | `a_dropped_signature_is_caught_even_when_nothing_else_moves` |
| A protocol's list of powers leaves out or misstates one | Each claim is checked against the chain | `false_claims_are_caught` |
| A signed list of powers is edited afterwards | Its hash no longer matches the one on chain | `edited_manifest_no_longer_matches_its_declaration` |
| A file name in the Wasm list writes outside its folder | The name is refused | `fetch_wasm_refuses_labels_that_leave_the_folder` |

## The watcher stays quiet when it should not

| What could go wrong | What stops it | Test |
| --- | --- | --- |
| The network answers in parts, and an upgrade in a later part is missed | It reads on until the latest ledger | `keeps_paging_past_a_short_page_until_the_latest_ledger` |
| Events are gone before Lever reads them | The gap is recorded, not hidden | `event_scans_start_inside_the_retention_edge` |
| A run that compared nothing looks like a clean run | The log says so | `run_log_says_when_nothing_was_compared` |

## What nothing stops

- **A dishonest RPC server.** Lever believes the network server it reads from. `scripts/validate.py` rechecks the reports without Lever's code, but it can only be as honest as the server you give it.
- **An unusual way to skip a wait.** Lever tries switches and delay settings, one at a time. A contract that needs two of them together, or a real value Lever cannot guess, is reported as refused. The answer says another way may exist.
- **A role under an unusual name.** Roles are found by name in the contract's storage. One under a name Lever does not know is listed as a dependency, and one in persistent storage is not seen.
- **A stolen Lever key.** Someone with the key that records the fingerprints on testnet, and access to the site, could publish wrong data with a valid fingerprint. The fingerprint proves when data was published, not that it is right.
- **Code that is dangerous from the start.** Lever says who can change a contract, not whether its code is safe.

The guard's and the exit's own risks, each with its test, are in [lever-contracts/SECURITY.md](https://github.com/leverwatch/lever-contracts/blob/main/SECURITY.md).
