# End-to-end encryption: threats, for the independent audit

What Pulse's OpenPGP encryption has to withstand, where that is done and which
test shows it. It goes with the [threat model](threat-model.md) of the whole
app. The audit (AC-04) has not happened: until then the feature is
experimental and off until the user turns it on.

## Where to begin

1. `crates/openpgp/src/policy.rs`: which keys, algorithms, dates and signatures
   count. rPGP leaves all of that to its caller.
2. `crates/openpgp/src/{packets,decrypt}.rs`: taking a hostile message apart.
3. `crates/openpgp/src/{public_key,unsigned}.rs`: reading and merging other people's keys.
4. `crates/core/src/services/{mail_reader,mail_writer}.rs` and
   `crates/core/src/model/protected.rs`: what is trusted from inside and from
   outside of a message.
5. `crates/core/src/{model/peer_key,rules/lock}.rs`: trust in keys, the lock.

The decisions are in ADR 0024, 0025, 0027, 0028 and 0029. The cryptography is
rPGP (`pgp` 0.23), audited apart from Pulse.

## Who attacks

| Who | Can |
|---|---|
| **The mail provider**, or whoever took over the mailbox | Read, keep, delay, drop, repeat, reorder and rewrite everything outside of the encrypted part; write mail in anybody's name |
| **A stranger** | Send any mail, with any `From`, any key and anything encrypted for the user's public key |
| **A person the user writes with** | All of that, and pass on what the user or others wrote to them |
| **The thief of a key** | Read what was encrypted for it, and sign with it until the owner revokes it |

Trusted: the Mac, its keychain and the logged-in user; the software of the other
side. Letsoft gets nothing: there is no server of ours in this.

## What must hold

1. What was encrypted for the user is not shown to anybody else, and Pulse sends
   none of it out in the clear unless the user agreed to that.
2. With a closed lock nothing goes out in the clear, and Pulse does not open it.
3. "Signed" means: made with the key known for the sender shown, for this
   message. "Compared" means: the user said the numbers match.
4. No mail makes Pulse encrypt to a key the user did not accept, but for the very
   first.
5. Nothing of a message that was changed is shown as its text.

## Attacks

Tests are named by file and function; `core` is `crates/core/src`, `openpgp` is
`crates/openpgp/tests`, `e2e` is `crates/e2e-tests/tests`.

### Reading what was encrypted

| Attack | Answer | Test |
|---|---|---|
| Changing the encrypted text so that it sends itself out through HTML (EFAIL) | The whole message is checked before a byte is used; what is inside is parsed by itself, sanitized, remote images off | `openpgp/messages.rs` `a_changed_or_cut_message_shows_nothing`, `e2e/hostile_envelope.rs` `a_damaged_message_never_says_something_else` |
| Wrapping the encrypted part into HTML or text of one's own | Only a message that is encrypted as a whole is decrypted | `e2e/hostile_envelope.rs` `nothing_from_outside_joins_the_text` |
| Sending a caught message on as one's own, to get it back in the answer | An answer quotes only what has a right signature | `core/services/mail_writer_tests.rs` `an_encrypted_answer_does_not_decrypt_for_its_reader` |
| Waiting for a quote in an answer in the clear, a forward or a notice | No quote, subject from the new text; forwarding asks; notices show the name only | `core/services/compose_tests.rs`, `core/services/notices.rs` |
| Adding a reader outside, so that the answer goes to them too | The readers inside must be those outside, or the signature is bad (red). If none are inside, the message is only quoted to its sender alone. The user still can answer | `e2e/hostile_envelope.rs` `a_signed_text_cannot_be_put_into_another_message`, `core/services/mail_reader_tests.rs` `it_is_quoted_only_to_those_it_was_written_to` |

### Writing in somebody's name

| Attack | Answer | Test |
|---|---|---|
| Signing with one's own key and writing another `From`, in any way two parsers may read differently | The signature is checked with the key of the sender that is shown | `e2e/hostile_envelope.rs` `a_signature_counts_only_for_the_sender_shown` |
| Repeating an old signed message, or passing one on, in its author's name, or moving it into another thread | Date, sender, readers and thread must fit, as far as the sender's program wrote them inside | the same file, `a_signed_text_cannot_be_put_into_another_message`, `a_signed_text_stays_in_its_thread`; `openpgp/port.rs` `a_signature_counts_only_near_the_date_of_the_message` |
| A message in the clear in an encrypted chat, in the other's name or the user's | It says "Not encrypted" as long as the lock is closed, and its subject is not shown as what the chat is about | `apps/ui/src/view/encryption_tests.rs`, `apps/ui/src/app/encryption_tests.rs` `a_message_in_the_clear_says_so_while_the_lock_is_closed`; `apps/ui/src/view/subjects.rs` `behind_a_closed_lock_only_encrypted_mail_has_a_say` |
| Showing a forged header first, and sending the real message when the user clicks *Decrypt* | The signature must fit the header that is shown | `core/services/decrypt_tests.rs` `a_signature_must_fit_the_message_that_is_shown` |
| Swapping the message or a file later, after it was read | Files only from content with the stored SHA-256; *Decrypt* only for the same sender and Message-ID | `core/services/decrypt_tests.rs` `another_message_in_its_place_is_refused` |
| Broken hashes, unknown critical notes, a stranger's subkey, a key that may not sign | Closed lists; a subkey that signs must agree to belong to the key | `openpgp/{rules,hostile,forged_keys}.rs` |

### Keys

| Attack | Answer | Test |
|---|---|---|
| Sending a new key in somebody's name | It is only offered; nothing encrypted goes out until the user decides | `core/services/peer_keys_tests.rs` `another_key_is_only_offered` |
| Hiding the question with more mail, or a real new key behind forged ones | Only the user ends it; further keys wait in line, up to 8 | the same, `no_mail_takes_the_question_back`; `core/model/peer_key.rs` |
| Leaving a revocation out of a copy of the key, or writing its packets in another way so that it looks like another | Copies are put together; keys are told apart by fingerprint | `openpgp/merged_keys.rs` |
| Making a key grow until it is slow to read or a revocation has no room | 64 KB from mail, 256 KB merged; what nobody signed is dropped; the same signature counts once; a revoked copy wins | the same file, `openpgp/rules.rs` |
| A key for one of the user's own addresses | Never taken | `core/services/peer_keys_tests.rs` `nobody_can_bring_a_key_for_the_user` |
| A key changed while a message waits to be sent | Checked again before it leaves the outbox | `crates/sync-engine/tests/encrypted.rs` |

### Downgrade

| Attack | Answer | Test |
|---|---|---|
| Dropping or spoiling the key of one reader, so that the message goes out in the clear | A closed lock holds it back and says who has no key | `core/services/mail_writer_tests.rs` `nothing_is_encrypted_for_only_some_of_the_readers` |
| Letting the lock change between looking and sending | What was shown is what is sent, or nothing | the same, `a_lock_that_closed_meanwhile_stops_mail_in_the_clear` |
| Answering from a notification, where no lock is seen | The chat's lock decides: closed, the reply is encrypted or does not go out. An encrypted message has no *Reply* there (ADR 0032) | `core/services/reply_tests.rs` `a_closed_lock_encrypts_the_reply`, `a_lock_that_cannot_encrypt_holds_it_back_and_says_so` |
| Writing to another of the user's addresses, which has no key, so that the answer goes out in the clear | A closed lock holds back a message from another address, and choosing one opens no lock (ADR 0031) | `core/services/mail_writer_tests.rs` `nothing_goes_out_encrypted_from_another_address`, `another_address_does_not_open_a_lock_others_closed` |
| Deleting the encrypted messages, or revoking a key, to open the lock | It outlives both | `core/rules/lock.rs`, `core/services/peer_keys_tests.rs` `what_becomes_of_a_key_opens_no_lock` |

### Load

| Attack | Answer | Test |
|---|---|---|
| Millions of packets or signatures, a small message that unpacks to gigabytes, a crowd of readers | Counted and measured layer by layer before rPGP parses them | `openpgp/hostile.rs`, `packets.rs` |
| Bytes that make a parser panic | The work runs apart; the message counts as damaged and mail keeps coming | `crates/openpgp/src/port.rs` |

## What AC-04 asks for

| Demand | Where it is shown |
|---|---|
| Change of a key | *Keys* above, ADR 0028 |
| Missing key | `a_keychain_that_lost_the_key_stops_encrypted_mail`, `nothing_is_encrypted_for_only_some_of_the_readers` |
| Signatures | *Writing in somebody's name* above |
| Downgrade | *Downgrade* above |
| Attachments | `e2e/encrypted.rs` `encrypted_mail_is_read_with_its_files`, `core/services/decrypt_tests.rs` |
| Warnings | `apps/ui/src/view/{encryption_tests,lock,key_check}.rs` |
| Other programs | `openpgp/gnupg.rs`: GnuPG, both ways, three kinds of keys. **Thunderbird and Proton: not tried yet** |
| Independent audit | **Not done** |

## Known and left

- **The first key is taken on its word.** Whoever controls the mail from the first
  message on can put their own in between. Only comparing the numbers finds out.
- **No encryption is offered before a key came.** A provider that removes every
  `Autocrypt` header, or the wish for encryption in it, keeps a chat in the clear
  as long as nobody closed its lock.
- **A lock belongs to one chat.** Forged mail with one more reader opens another
  chat, whose lock is open.
- **No forward secrecy.** Who steals the key reads all old mail that was encrypted
  for it.
- **Providers see** who writes to whom, when, how much, and that it is encrypted.
- **Repeating within a day** is not noticed, nor are dropped messages. If the
  sender's program writes no header inside, readers and thread are not checked,
  and a subject that stands outside only is shown though nobody signed it. A
  header that does not say it is whole leaves open what it lacks.
- **A reaction can be moved** to another message of the chat, if the program that sent it
  writes no header inside: which message it is about is then only outside. Pulse writes one
  ([ADR 0038](adr/0038-reactions.md)).
- **Names are not checked,** only addresses: whoever carries a signed message can
  write another name beside the address.
- **A thief of a key can fill it up** with statements until a revoked subkey has no
  room any more. That the whole key is revoked always has. The same goes for a
  key from a file with more than 256 KB of its owner's own statements.
- **`Signed` is found out when a message is read** and not again: a key revoked
  later leaves the old marks.
- **A revocation is seen only if it arrives:** with a file, or with a message newer
  than the one that first brought the key. There is no key server.
- **Files opened in other apps** are plain files in a private folder until Pulse
  closes; what those apps keep is out of its hands.
- **Memory:** Pulse wipes its own buffers, rPGP leaves copies of keys and texts.
- **Anybody can hold encrypted mail to a person back** with a forged key: one click
  each.

## Questions for the auditor

1. Are the closed lists in `policy.rs` right, and is anything missing from what is
   checked of a key?
2. Is there a message that rPGP and `packets.rs` take apart differently?
3. Is there a mail whose sender, readers or date `mail-parser` reads one way for
   the chat and another way for the check?
4. Are the words the user reads right for what was checked?
