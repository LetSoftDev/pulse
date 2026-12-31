//! The [`Strings`] table type: one field per message.

/// Declares [`Strings`] and its [`Strings::texts`] list from one field
/// list, so the two cannot drift apart.
macro_rules! strings {
    (
        texts { $( $(#[$text_meta:meta])* $text:ident, )* }
        formats { $( $(#[$format_meta:meta])* $format:ident: $format_type:ty, )* }
    ) => {
        /// Every message the UI shows, in one language. Plain texts are
        /// `&'static str`; messages with a number or a name are functions.
        /// Field names are the i18n keys: add a field here and the
        /// compiler asks for it in `EN` and `RU`.
        pub struct Strings {
            $( $(#[$text_meta])* pub $text: &'static str, )*
            $( $(#[$format_meta])* pub $format: $format_type, )*
        }

        impl Strings {
            /// Every plain text with its key, for the table tests.
            #[must_use]
            pub fn texts(&self) -> Vec<(&'static str, &'static str)> {
                vec![ $( (stringify!($text), self.$text), )* ]
            }
        }
    };
}

strings! {
    texts {
        // Start errors.
        /// Title: another Pulse runs.
        start_already_running_title,
        /// Explanation: another Pulse runs.
        start_already_running_text,
        /// Title: keychain refused.
        start_keychain_title,
        /// Explanation: keychain refused.
        start_keychain_text,
        /// Title: the key of existing data is gone.
        start_key_missing_title,
        /// Explanation: the key of existing data is gone.
        start_key_missing_text,
        /// Title: the stored key is damaged.
        start_key_damaged_title,
        /// Explanation: the stored key is damaged.
        start_key_damaged_text,
        /// Title: the key does not open the data.
        start_wrong_key_title,
        /// Explanation: the key does not open the data.
        start_wrong_key_text,
        /// Title when the database is empty or gone.
        start_lost_title,
        /// Text when the database is empty or gone.
        start_lost_text,
        /// Title: any other start failure.
        start_other_title,
        /// Explanation: any other start failure.
        start_other_text,
        /// Button: quit the app.
        quit,

        // Welcome (P01).
        /// The app's name.
        app_name,
        /// The tagline under the name.
        welcome_tagline,
        /// Welcome: the headline.
        welcome_title,
        /// Welcome: what the picture of a chat is, for screen readers.
        welcome_example,
        /// The picture: the first message.
        welcome_example_photos,
        /// Who sent it.
        welcome_example_photos_from,
        /// The picture: the user's answer.
        welcome_example_friday,
        /// When it was sent.
        welcome_example_friday_sent,
        /// The picture: the new message.
        welcome_example_works,
        /// Who sent it.
        welcome_example_works_from,
        /// Primary button: add the first account.
        connect_email,
        /// Text button: what happens to the data.
        data_info_button,
        /// What happens to the data.
        data_info_text,

        // Connect email (P02–P04).
        /// Title of the provider and browser steps.
        connect_title,
        /// Under that title.
        connect_lead,
        /// Provider: Gmail.
        provider_gmail,
        /// Provider: Outlook.
        provider_outlook,
        /// Provider: any other server.
        provider_other,
        /// Under Gmail, signed in to in the browser.
        provider_gmail_hint,
        /// Under Outlook, signed in to in the browser.
        provider_outlook_hint,
        /// Under Outlook in a build that cannot sign in to it.
        provider_unavailable_hint,
        /// Under Gmail in a build without its browser sign-in.
        provider_app_password_hint,
        /// Under "Other mail".
        provider_other_hint,
        /// Under the providers: browser sign-in hides the password.
        browser_note,
        /// Under the providers, without browser sign-in: where passwords go.
        password_note,
        /// Under the password form's title.
        password_lead,
        /// The same for a provider that needs an app password.
        app_password_lead,
        /// Next to the label of a field that may stay empty.
        optional,
        /// Field: address.
        field_address,
        /// Field: the name on sent mail.
        field_name,
        /// Hint under the name field.
        field_name_hint,
        /// Field: password.
        field_password,
        /// Hint under the password field.
        field_password_hint,
        /// The same for a provider that needs an app password.
        field_app_password_hint,
        /// Field: another address of the user in this mailbox.
        field_other_addresses,
        /// Hint under it: what has to be done first, and what it changes.
        field_other_addresses_hint,
        /// Button: add the typed address to the list.
        add_address,
        /// Field: the signature; in the composer, its name.
        field_signature,
        /// Hint under it: when it is added.
        field_signature_hint,
        /// Field: how much history to download.
        field_history,
        /// Hint under it: what happens to the rest.
        field_history_hint,
        /// History: the last 30 days.
        history_month,
        /// History: the last 90 days.
        history_quarter,
        /// History: the last year.
        history_year,
        /// History: everything.
        history_all,
        /// Title of a connected account's form.
        edit_account_title,
        /// Field: a new password for a connected account.
        field_new_password,
        /// Hint under it: empty keeps the old one.
        field_new_password_hint,
        /// Field: login name.
        field_login,
        /// Hint under the login field.
        field_login_hint,
        /// Disclosure: the server fields.
        server_settings,
        /// Under it while the address does not tell the servers yet.
        servers_from_address,
        /// Group: IMAP.
        imap_server,
        /// Group: SMTP.
        smtp_server,
        /// Field: host name.
        field_host,
        /// Field: port.
        field_port,
        /// Field: connection security.
        field_security,
        /// Security: TLS from the start.
        security_tls,
        /// Security: STARTTLS.
        security_starttls,
        /// Button: OAuth in the browser.
        continue_in_browser,
        /// Title while the browser sign-in runs.
        finish_in_browser,
        /// Name of the spinner next to it.
        waiting_label,
        /// Text while signing in to Google.
        waiting_google,
        /// Text while signing in to Microsoft.
        waiting_microsoft,
        /// Button: start the browser sign-in once more.
        open_browser_again,
        /// Button: the password form instead of OAuth.
        use_password_instead,
        /// Button: add the account.
        connect,
        /// Text while adding the account.
        connecting,
        /// Button: back.
        back,
        /// Button: cancel.
        cancel,
        /// Field error: empty.
        error_required,
        /// Field error: not an address.
        error_address,
        /// Field error: not a host name.
        error_host,
        /// Field error: not a port.
        error_port,
        /// Field error: the server refused the password.
        error_password_refused,
        /// The browser sign-in was refused or not finished.
        error_browser_sign_in,
        /// The outgoing server could not be reached; the incoming one works.
        error_outgoing_network,
        /// The outgoing server refused the sign-in the incoming one took.
        error_outgoing_auth,
        /// The outgoing server cannot be used (certificate, STARTTLS).
        error_outgoing_protocol,

        // Chats (P09).
        /// The chat list's title and nav item.
        chats,
        /// Label of the category switch.
        categories_label,
        /// Category: chats.
        category_chats,
        /// Category: other mail.
        category_other,
        /// Category: newsletters.
        category_newsletters,
        /// Search field.
        search,
        /// Search found nothing.
        search_no_results,
        /// Under *Nothing found*: where Pulse looked.
        search_note,
        /// Notice: the chat loaded many pages, and the message chosen in a
        /// search is older still.
        message_further_back,
        /// Button: search without filters again.
        reset_filters,
        /// Spoken name of the filters under the search field.
        search_filters,
        /// Spoken name of the filter by author.
        filter_from,
        /// Filter: everyone's messages.
        from_anyone,
        /// Filter: the user's own messages.
        from_me,
        /// Spoken name of the filter by date.
        filter_period,
        /// Filter: from any time.
        period_any,
        /// Filter: from the last seven days.
        period_week,
        /// Filter: from the last month.
        period_month,
        /// Filter: from the last year.
        period_year,
        /// Filter: from the days the user picks.
        period_days,
        /// Field: the first day to search.
        first_day,
        /// Field: the last day to search.
        last_day,
        /// Filter: only messages with files.
        filter_files,
        /// An empty chat list.
        no_chats,
        /// Button under the chat list: open the archive.
        show_archive,
        /// For screen readers: the dot on the Chats tab.
        unread_chats,
        /// Button under a message's files: hide all but the first two.
        show_fewer_files,
        /// Button in the archive: back to the main list.
        back_to_chats,
        /// An empty archive.
        archive_empty,
        /// Prefix of an outgoing preview.
        you_prefix,
        /// For screen readers: the emoji under a message.
        reactions,
        /// For screen readers: the row of emoji over a message.
        react,
        /// The menu item of a message that opens all emoji.
        react_more,
        /// Under a message: the user's emoji did not go out.
        reaction_failed,
        /// Under a message: nobody knows whether the emoji went out.
        reaction_uncertain,
        /// About an emoji of the user's that went out.
        reaction_stays,
        /// For screen readers: the dialog with all emoji.
        emoji,
        /// Button: opens the dialog with all emoji.
        all_emoji,
        /// The search field among all emoji.
        emoji_search,
        /// Heading: the emoji a search found.
        emoji_found,
        /// Heading: the emoji used last.
        emoji_frequent,
        /// For screen readers: the groups of emoji.
        emoji_groups,
        /// The tab with the emoji used last.
        emoji_recent,
        /// A group of emoji.
        emoji_smileys,
        /// A group of emoji.
        emoji_people,
        /// A group of emoji.
        emoji_nature,
        /// A group of emoji.
        emoji_food,
        /// A group of emoji.
        emoji_activity,
        /// A group of emoji.
        emoji_travel,
        /// A group of emoji.
        emoji_objects,
        /// A group of emoji.
        emoji_symbols,
        /// A group of emoji.
        emoji_flags,
        /// Button: chooses the skin tone of emoji.
        skin_tone,
        /// A skin tone: the yellow of emoji.
        tone_none,
        /// A skin tone.
        tone_light,
        /// A skin tone.
        tone_medium_light,
        /// A skin tone.
        tone_medium,
        /// A skin tone.
        tone_medium_dark,
        /// A skin tone.
        tone_dark,
        /// Preview of a failed send.
        not_sent,
        /// Preview of an uncertain send.
        status_unknown,
        /// Preview of an empty conversation.
        no_messages,
        /// Title of a thread without a subject.
        no_subject,
        /// Label of the main navigation.
        nav_label,
        /// Nav item and screen: settings.
        settings,
        /// Button: sign in again.
        sign_in,
        /// Field: the new password of an account.
        new_password,
        /// Button: save.
        save,

        // New chat (P11) and People (plan U38).
        /// Button and screen: start a chat with someone new.
        new_chat,
        /// Field: who the new chat is with.
        new_chat_field,
        /// Under the field: the other person needs no Pulse.
        new_chat_hint,
        /// Nav item, screen and list: the people the user writes with.
        people,
        /// Button: start the chat with the typed address.
        start_chat,
        /// Heading in *New chat*, over the text of a link from a website: it
        /// goes into the chat's draft.
        link_text,
        /// The same link named people that are not filled in.
        link_others_left_out,
        /// Field: which of the user's addresses a message goes out from.
        from_address,
        /// Field: which of a person's addresses a message goes to.
        to_address,
        /// An empty people list.
        no_people,
        /// The *People* tab's search field.
        search_people,
        /// People tab: the programs that send mail.
        services,
        /// Under them: what they are and where their mail goes.
        services_note,
        /// Button on a person's card: write to them.
        write_to_person,
        /// Label of a person's address.
        email_label,
        /// Button: copy the address.
        copy_address,
        /// The address, or the code of a message, was copied.
        copied,
        /// The clipboard did not take it.
        copy_failed,
        /// An invitation without a title.
        meeting,
        /// Button on an invitation: gives the meeting to the calendar app.
        meeting_open,
        /// On an invitation: the meeting does not take place.
        meeting_cancelled,
        /// On an invitation: a newer message in the chat says otherwise.
        meeting_changed,
        /// Under the time of a meeting whose time zone Pulse cannot tell.
        meeting_unknown_zone,
        /// After the date of a meeting without a time.
        meeting_all_day,
        /// How a meeting is repeated: every day.
        meeting_daily,
        /// Every week.
        meeting_weekly,
        /// Every month.
        meeting_monthly,
        /// Every year.
        meeting_yearly,
        /// In another way.
        meeting_repeats,
        /// The files a person and the user sent each other; the *Files* tab.
        files,
        /// Field above the files.
        search_files,
        /// Spoken name of the choice of files.
        files_kind,
        /// Choice: files of every kind.
        files_all,
        /// Choice: photos.
        files_photos,
        /// Choice: every file but photos.
        files_documents,
        /// The empty *Files* tab.
        no_files,
        /// Button: open the file's chat at its message.
        show_in_chat,
        /// Button: more files.
        show_more,

        // Conversation (P10).
        /// The empty right pane.
        choose_chat,
        /// Day separator: today.
        today,
        /// Day separator: yesterday.
        yesterday,
        /// The unread marker.
        new_marker,
        /// The user, as an author.
        you,
        /// The author of a forwarded message whose sender is not given.
        unknown_sender,
        /// Status: queued or being sent.
        status_sending,
        /// Status: an attempt failed, the next one comes by itself.
        status_waiting,
        /// Status: accepted by the server.
        status_sent,
        /// Button: retry a failed send.
        try_again,
        /// Button: take a failed send back into the composer.
        edit,
        /// Above servers found for an address, when they are another
        /// company's.
        check_servers,
        /// Over the conversation while files are held over it.
        drop_files,
        /// Button: take back a message that is being sent.
        cancel_sending,
        /// Button under a message that has not left yet: take it back.
        undo,
        /// Notice: a message could not be taken back.
        too_late_to_cancel,
        /// Button: send an uncertain message again.
        send_again,
        /// Warning before sending an uncertain message again.
        may_arrive_twice,
        /// On an uncertain send: the user knows it got through.
        it_arrived,
        /// Button: the message's actions.
        message_actions,
        /// Action: reply.
        reply,
        /// Action: forward the message.
        forward,
        /// Title of the forward pane.
        forward_title,
        /// Field: what the user adds above the forwarded message.
        forward_text,
        /// Under the forwarded message: what of it is not sent.
        forward_plain,
        /// Under the forwarded message: its files are sent too.
        forward_files,
        /// Switch: forward an encrypted message in the clear.
        forward_reveal,
        /// Under it: what that means.
        forward_reveal_note,
        /// Under the forwarded message: it goes out encrypted.
        forward_sealed,
        /// Button: send the forward.
        forward_send,
        /// Button: a banner's message is not needed any more.
        dismiss,
        /// Action: save the original message.
        save_original,
        /// Action: puts a star on the message.
        star_add,
        /// Action: takes the star off.
        star_remove,
        /// That the message has a star.
        starred,
        /// In place of the text of a found message that has none.
        found_no_text,
        /// The switch next to a search field: only starred messages.
        only_starred,
        /// Action: print the message, or save it as a PDF; also in the menu bar.
        print,
        /// Printed: who got a copy.
        print_copies,
        /// Printed: when the message was sent.
        print_date,
        /// The message could not be printed.
        print_failed,
        /// Its key was pressed in a chat: where a message is printed.
        print_hint,
        /// Action: delete the message on the server (asks first).
        delete_from_server,
        /// Title of the question before deleting a message.
        delete_message_title,
        /// What deleting a message on the server does.
        delete_message_text,
        /// Opens the mail quoted under a message.
        quoted_text,
        /// Action: show the message as its sender wrote it.
        show_original,
        /// Title of the original's pane, and its frame's accessible name.
        original_title,
        /// Button: load the original's remote images, this time only.
        load_remote_images,
        /// The original's remote images are shown, this time only.
        remote_images_loaded,
        /// Button: ask again before loading this sender's remote images.
        stop_loading_images,
        /// The choice whose remote images load could not be saved.
        image_choice_not_saved,
        /// Settings group: the senders whose remote images load.
        image_senders_title,
        /// What the group is about.
        image_senders_note,
        /// The pictures inside the message are being fetched.
        pictures_loading,
        /// The pictures inside the message could not be fetched.
        pictures_failed,
        /// The original's HTML was too large to keep.
        original_too_large,
        /// The original's HTML was too complex to clean.
        original_too_complex,
        /// Button: delete.
        delete,
        /// Button: the chat's actions.
        chat_actions,
        /// Chat action: mark every message read.
        mark_read,
        /// Chat action: mark the newest incoming message unread and close
        /// the chat.
        mark_unread,
        /// Chat action: list it before the others.
        pin,
        /// Chat action: list it by its time again.
        unpin,
        /// Chat action: no notices about its new mail.
        mute,
        /// Chat action: notices again.
        unmute,
        /// In a chat row, for screen readers: the pin.
        pinned,
        /// In a chat row, for screen readers: the crossed bell.
        muted,
        /// Chat action: put the chat away until later (asks when).
        remind,
        /// Chat action: another time for a chat put away.
        remind_again,
        /// Chat action: take the mark of a reminder that came off the row.
        remind_clear,
        /// A dialog that asks for a time: today at 18:00.
        when_evening,
        /// The same: tomorrow at 9:00.
        when_tomorrow,
        /// The same: next Monday at 9:00.
        when_monday,
        /// The reminder dialog: in three days at 9:00.
        remind_in_3_days,
        /// The reminder dialog: in seven days at 9:00.
        remind_in_a_week,
        /// Label of its date field.
        when_pick_day,
        /// Label of its time field.
        when_pick_time,
        /// The button that takes the picked day.
        remind_set,
        /// Under the times: what else brings the chat back, and what the
        /// reminder needs.
        remind_note,
        /// The chosen time is not ahead.
        when_passed,
        /// Button of the composer, and the title of its dialog.
        send_later,
        /// The button that takes the picked day and time.
        send_later_set,
        /// Under the times: what sending later needs.
        send_later_note,
        /// Under a message that was not sent: its time passed.
        send_later_missed,
        /// Chat action: archive.
        archive,
        /// Chat action: bring back from the archive.
        unarchive,
        /// Chat action: move to Chats.
        move_to_chats,
        /// Chat action: move to Other mail.
        move_to_other,
        /// Chat action: move to Newsletters.
        move_to_newsletters,
        /// Chat action: let Pulse choose the category again.
        sort_automatically,
        /// Chat action, and a button on a person's card: join the chat with
        /// the one of another address of theirs (asks which).
        join_with,
        /// What picking someone in that dialog does.
        join_text,
        /// The question's button.
        join_confirm,
        /// In the question: one of the two is blocked, and will not be.
        join_unblocks,
        /// Nobody can be joined with the user.
        join_own_address,
        /// Button beside an address of a person: a chat of its own again.
        separate,
        /// Chat action: block the person the chat is with (asks first).
        block,
        /// Button and chat action: take a block back.
        unblock,
        /// Message action in a thread: block its sender (asks first).
        block_sender,
        /// Message action in a thread: take the block back.
        unblock_sender,
        /// What blocking an address does.
        block_question_text,
        /// The same, asked in a thread, where others may write too.
        block_in_thread_text,
        /// The button that blocks it.
        block_confirm,
        /// The address is the user's own.
        block_own_address,
        /// The mark of a chat with a blocked person.
        blocked,
        /// In place of the composer in such a chat.
        blocked_line,
        /// Mark of a chat with somebody who writes from a new address under a
        /// name the user knows, and the name of the warning in it.
        new_address,
        /// Button in that warning: the person has one more address.
        new_address_same,
        /// Button in that warning: do not warn of this address again.
        new_address_fine,
        /// The user's own texts for messages: a settings group, and the list to
        /// take one from.
        templates,
        /// What the group is about.
        templates_note,
        /// Instead of an empty list to take one from.
        templates_none,
        /// The message took no text at that moment.
        template_not_inserted,
        /// Button, and the title of the form.
        template_new,
        /// Title of the form of a stored one.
        template_edit,
        /// Field: what the user finds it by.
        template_name,
        /// Field: what is inserted.
        template_text,
        /// Under the name: it was not stored.
        template_too_long,
        /// Button in the form; a question follows.
        template_delete,
        /// Below the question's title.
        template_delete_text,
        /// Title of the list to take one from.
        template_insert,
        /// Its search field.
        template_search,
        /// Menu item: the same list.
        menu_insert_template,
        /// Settings group: the blocked senders.
        blocked_title,
        /// What the group is about.
        blocked_note,
        /// Chat action: delete the whole chat on the server.
        delete_chat,
        /// Title of the question before deleting a chat.
        delete_chat_title,
        /// What deleting a chat on the server does.
        delete_chat_text,
        /// What of it cannot be undone.
        delete_chat_warning,
        /// The core refused to delete a chat: what the reason may be.
        delete_chat_refused,
        /// Deleting a chat failed, wholly or part-way; the error follows.
        delete_chat_failed,
        /// Button, chat action and title: leave a newsletter.
        unsubscribe,
        /// While the user's mail server is asked how to leave it.
        unsubscribe_asking,
        /// Under every question about it: what the sender learns.
        unsubscribe_warning,
        /// The newsletter offers nothing Pulse can use.
        unsubscribe_not_offered,
        /// Notice: its mail is gone from the server, so nothing says how.
        unsubscribe_gone,
        /// Title: the sender took the request.
        unsubscribe_accepted_title,
        /// What to expect after that; the button next to it deletes the chat.
        unsubscribe_accepted_text,
        /// Title: the sender did not take the request.
        unsubscribe_failed_title,
        /// Button: opens a web page in the browser.
        open_page,
        /// Button: closes a dialog that reports something finished.
        done,
        /// Button: older messages.
        show_earlier,
        /// Button and field: search inside the open chat.
        search_in_chat,
        /// Button: close the search inside a chat.
        close_search,
        /// A file being saved.
        saving,
        /// A file being handed to another app.
        opening,
        /// A file saved.
        saved,
        /// Type badge of a file without a short extension.
        file_badge_fallback,

        // Composer.
        /// The text field.
        message_placeholder,
        /// Button: attach files.
        attach,
        /// Button: send.
        send,
        /// Button: drop the reply.
        remove_reply,
        /// Above the composer: the answer to an encrypted message is not.
        reply_not_encrypted,
        /// The lock's name for a screen reader; pressed is closed.
        lock_label,
        /// Tooltip of the closed lock.
        lock_closed,
        /// Tooltip of the open lock.
        lock_open,
        /// Above the composer: the closed lock holds back hidden copies.
        lock_hidden_copies,
        /// Above the composer: the closed lock holds the message back, for
        /// want of the user's own key.
        lock_no_own_key,
        /// The same in the forward pane, which has no lock to open.
        forward_no_own_key,
        /// Above the composer: the closed lock holds the message back, for
        /// it goes out from another address than the key is for.
        lock_other_address,
        /// The same in the forward pane.
        forward_other_address,
        /// Button beside the signature: send without it.
        send_unsigned,
        /// Button above the composer: show the key that changed.
        lock_look_at_key,
        /// Under a message that was not sent: somebody's key is another one
        /// by now.
        not_sent_key_changed,
        /// Not sent: somebody it goes to cannot get it encrypted.
        error_not_for_everybody,
        /// Not sent in the clear: the lock is closed by now.
        error_lock_closed,
        /// The user's key is missing, when sending or opening something.
        error_own_key_missing,
        /// Not sent encrypted: it goes out from another address.
        error_other_address,
        /// Not sent: what was encrypted could not be read back.
        error_not_read_back,
        /// Somebody's key changed.
        error_key_changed,
        /// The file given for someone's key holds none.
        error_not_a_key_file,
        /// The key in the file is for another address.
        error_not_their_key,
        /// The key in the file expired, was revoked or is of a kind Pulse
        /// does not accept.
        error_key_not_usable,
        /// The own key cannot be replaced while mail waits to be sent.
        error_unsent_mail,
        /// The question before the lock opens: its title.
        lock_question,
        /// What opening it means.
        lock_question_text,
        /// Button: open the lock.
        lock_question_confirm,

        // Encrypted messages.
        /// In the empty composer while the lock is closed.
        encrypted_placeholder,
        /// Instead of the text of a message that could not be decrypted.
        encrypted_message,
        /// Why: no key for it.
        locked_no_key,
        /// Why: too large to come with the rest of the mail.
        locked_not_loaded,
        /// Why: changed, cut off, or far too large.
        locked_damaged,
        /// Button: try to read it.
        decrypt,
        /// The same button while it runs.
        decrypting,
        /// Under a message: encrypted, not signed.
        encrypted_unsigned,
        /// Encrypted, signed with the key known for its sender.
        encrypted_signed,
        /// Encrypted by the user, signed with their key.
        encrypted_signed_by_you,
        /// Encrypted, signed with a key not known for its sender.
        encrypted_unknown_signer,
        /// Encrypted, the signature is wrong.
        encrypted_bad_signature,
        /// Under a message that was not encrypted, in a chat whose lock is
        /// closed.
        not_encrypted,

        // Settings.
        /// Section: accounts.
        accounts,
        /// Button: add an account.
        add_account,
        /// Button: remove an account.
        remove,
        /// An account's removal, before its first batch.
        removing,
        /// What removing an account deletes.
        remove_account_text,
        /// Removing an account deletes its encryption key too.
        remove_key_warning,
        /// Section: end-to-end encryption.
        encryption_title,
        /// Under the section: what it is, and what it is not yet.
        encryption_note,
        /// Under an export that could not hold every key.
        export_key_missing,
        /// An account without a key.
        encryption_off,
        /// An account with one, above the key's number.
        encryption_on,
        /// Under the number: why to keep a copy.
        encryption_copy_note,
        /// Button: open the export form, whose file holds the key.
        encryption_save_copy,
        /// Button: ask before switching it on.
        encryption_open,
        /// The question's title.
        encryption_question,
        /// The question: what to know first.
        encryption_question_detail,
        /// Button: switch it on.
        encryption_turn_on,
        /// Button: save the public half of the key, for others.
        encryption_save_public,
        /// Button: ask before replacing the key.
        encryption_replace,
        /// That question's title.
        replace_key_question,
        /// What to know first.
        replace_key_detail,
        /// Button: replace it.
        replace_key_confirm,

        // Someone's encryption key.
        /// Label of the key in a person's card.
        key_label,
        /// Button there: show the key.
        key_open,
        /// The key: none is known.
        key_unknown,
        /// The key: known, never compared.
        key_not_compared,
        /// The key: the user compared it.
        key_verified,
        /// The key: another one came.
        key_changed,
        /// The key: revoked, expired, or not accepted.
        key_unusable,
        /// In the dialog: where a key comes from.
        key_unknown_text,
        /// The owner revoked the key in use.
        key_revoked_text,
        /// The key in use expired, or is not accepted.
        key_unusable_text,
        /// Label: the number of their key.
        key_theirs,
        /// Label: the number of the user's key.
        key_yours,
        /// How to compare the numbers.
        key_compare,
        /// Button: the numbers are the same.
        key_matches,
        /// Button: they are not, after all.
        key_take_back,
        /// Label: the number of another key that came.
        key_new,
        /// What it may mean, and what to do.
        key_new_text,
        /// Button: use it from now on.
        key_accept,
        /// Button: stay with the one in use.
        key_keep,
        /// Button: take a key from a file.
        key_from_file,
        /// The file held the key that is in use.
        key_loaded_known,
        /// Button: close the dialog.
        key_close,
        /// A removal refused while a send runs.
        remove_while_sending,
        /// A removal that failed after the account was hidden.
        remove_finishes_later,
        /// Section: appearance.
        appearance,
        /// Setting: light, dark or as the system is.
        theme_mode,
        /// Theme: system.
        theme_system,
        /// Theme: light.
        theme_light,
        /// Theme: dark.
        theme_dark,
        /// Setting: the colours while the app is light.
        light_theme,
        /// Under it.
        light_theme_about,
        /// Setting: the colours while the app is dark.
        dark_theme,
        /// Under it.
        dark_theme_about,
        /// Light theme.
        theme_classic,
        /// Light theme, black and white.
        theme_mono,
        /// Light theme, light blue.
        theme_sky,
        /// Dark theme.
        theme_graphite,
        /// Dark theme, dark blue.
        theme_midnight,
        /// Dark theme, white on black.
        theme_ink,
        /// Setting: the accent colour.
        accent,
        /// Under it.
        accent_about,
        /// Accent colour.
        accent_blue,
        /// Accent colour.
        accent_violet,
        /// Accent colour.
        accent_rose,
        /// Accent colour.
        accent_coral,
        /// Accent colour.
        accent_amber,
        /// Accent colour.
        accent_teal,
        /// Accent colour.
        accent_plum,
        /// Accent colour.
        accent_azure,
        /// Accent colour.
        accent_green,
        /// Accent colour.
        accent_lime,
        /// Accent colour.
        accent_brown,
        /// Accent colour.
        accent_graphite,
        /// The accent the user makes; also the title of its picker.
        accent_own,
        /// In the picker: the colour may be shown in another shade.
        accent_own_about,
        /// In the picker: the accent, next to *Messages*.
        own_accent_part,
        /// Button: messages get the colour of the accent again.
        reset_colour,
        /// Button: a second colour makes a gradient.
        add_colour,
        /// Button: takes one of two colours away.
        remove_colour,
        /// One of two colours.
        first_colour,
        /// One of two colours.
        second_colour,
        /// Label: the `#RRGGBB` of a colour.
        colour_code,
        /// What is wrong with it.
        colour_code_hint,
        /// Spoken name of the slider of hues.
        colour_hue,
        /// Spoken name of the slider from grey to the full colour.
        colour_saturation,
        /// Spoken name of the slider from black to the bright colour.
        colour_brightness,
        /// Button: take the picked colour.
        apply,
        /// Spoken name of the sample conversation.
        theme_preview,
        /// In the sample conversation: a message of the user.
        preview_greeting,
        /// In the sample conversation: the quote of it.
        preview_question,
        /// In the sample conversation: the answer.
        preview_answer,
        /// In the sample conversation: a new message.
        preview_plan,
        /// Setting: language.
        language,
        /// Language: system.
        language_system,
        /// Language: English (its own name).
        language_english,
        /// Language: Russian (its own name).
        language_russian,
        /// Section: notifications.
        notifications,
        /// Setting: what a notification shows.
        notify_content,
        /// Notifications show the sender and the text.
        notify_sender_and_text,
        /// Notifications show the sender only.
        notify_sender_only,
        /// Notifications show neither.
        notify_nothing,
        /// Section: how messages are sent.
        messages,
        /// Section: how Pulse behaves on this Mac.
        general,
        /// Setting: Pulse starts when the user logs in.
        open_at_login,
        /// Under it: what is seen of Pulse then.
        open_at_login_about,
        /// Setting: people have their names and photos from Contacts.
        show_contacts,
        /// Under it: what it does.
        show_contacts_about,
        /// Under it, when it is on and macOS refuses: where to allow it.
        show_contacts_refused,
        /// Setting: when Pulse locks.
        app_lock,
        /// Under it: what it does.
        app_lock_about,
        /// Under it: it cannot be turned on, this Mac has no password.
        app_lock_no_password,
        /// Under it and on the lock screen: macOS could not ask.
        app_lock_failed,
        /// Choice: it does not lock.
        app_lock_never,
        /// Choice: after a minute without use.
        app_lock_minute,
        /// Choice: after five minutes.
        app_lock_five_minutes,
        /// Choice: after a quarter of an hour.
        app_lock_quarter_hour,
        /// Choice: after an hour.
        app_lock_hour,
        /// Why macOS asks for Touch ID or the password before that changes. It
        /// says it after "Pulse is trying to".
        app_lock_change_reason,
        /// Why it asks before Pulse opens, said in the same way.
        app_unlock_reason,
        /// Title of the lock screen.
        app_locked,
        /// Its button.
        app_unlock,
        /// Title: Pulse opened without a check.
        app_lock_unprotected_title,
        /// Why, and what to do.
        app_lock_unprotected_text,
        /// Setting: macOS opens links to email addresses with Pulse.
        default_mail,
        /// Under it, while another app opens them.
        default_mail_about,
        /// Under it, once Pulse opens them.
        default_mail_is_pulse,
        /// Its button.
        default_mail_use,
        /// Notice: another app still opens them, macOS or the user refused.
        default_mail_unchanged,
        /// Setting: sent messages can be taken back for a moment.
        undo_send,
        /// Under it: how long, and what happens.
        undo_send_about,
        /// Section: storage.
        storage,
        /// Setting: the attachment cache limit.
        cache_limit,
        /// What happens beyond the cache limit.
        cache_note,
        /// Under *Show in notifications*: what it means.
        notify_content_about,
        /// Under the Chats switch: what the category holds.
        notify_chats_about,
        /// Under the Other mail switch: what the category holds.
        notify_other_about,
        /// Under the Newsletters switch: what the category holds.
        notify_newsletters_about,
        /// Settings row: export.
        export_title,
        /// Under it: what the file holds.
        export_about,
        /// Settings row: import, which is not offered there.
        import_title,
        /// Under it: where import is.
        import_about,
        /// Settings group: deleting all local data.
        danger_zone,
        /// Settings row: delete all local data.
        wipe_row_title,
        /// Under it: what is deleted.
        wipe_about,
        // Your data: export and import (plan U26–U29).
        /// Section: export and import.
        your_data,
        /// Button: open the export form.
        export_open,
        /// What an export leaves out.
        export_note,
        /// Field: the export file's passphrase.
        passphrase,
        /// Field: the passphrase typed again.
        passphrase_again,
        /// Hint under the passphrase.
        passphrase_hint,
        /// Button: export now.
        export_submit,
        /// Problem: the passphrase is too short.
        passphrase_too_short,
        /// Problem: the two passphrases differ.
        passphrases_differ,
        /// Button: open the import form (welcome screen).
        import_open,
        /// Field: the backup file.
        import_file,
        /// Field: the backup's passphrase.
        import_passphrase,
        /// Button: import now.
        import_submit,
        /// Problem: no file chosen.
        import_no_file,
        /// Problem: the chosen file could not be read.
        import_unreadable,
        /// Export file error: not a Pulse backup.
        export_error_not_an_export,
        /// Export file error: made by a newer Pulse.
        export_error_newer,
        /// Export file error: wrong passphrase or changed file.
        export_error_wrong_passphrase,
        /// Export file error: damaged content.
        export_error_damaged,
        /// Export file error: over 256 MB.
        export_error_too_large,

        // Deleting all local data (plan U34).
        /// Button: ask to delete all of Pulse's data on this Mac.
        wipe_open,
        /// Title of the question before deleting everything.
        wipe_title,
        /// What deleting everything removes, and what it keeps.
        wipe_text,
        /// Warning in the question: it cannot be undone.
        wipe_warning,
        /// Button: delete everything.
        wipe_confirm,
        /// Title after a wipe that left keychain entries.
        wipe_done_title,
        /// Title after a wipe that could not delete everything.
        wipe_failed_title,
        /// Text after a wipe that could not delete everything.
        wipe_failed_text,
        /// Account state: not running.
        activity_stopped,
        /// Account state: connecting.
        activity_connecting,
        /// Account state: syncing.
        activity_syncing,
        /// Account state: up to date.
        activity_idle,
        /// Account state: offline.
        activity_offline,
        /// Account state: needs sign-in.
        activity_needs_sign_in,
        /// Account state: failing.
        activity_failed,
        /// Account state: mail comes in but does not go out.
        cannot_send,

        // Notifications (plan U44): the client hands these to the
        // notifier whenever the app's language changes.
        /// Title of a notice whose sender is hidden.
        notice_new_message,
        /// Title of a reminder's notice, and the mark on its chat's row.
        reminder,
        /// The same when nobody answered the user's last message.
        no_reply,
        /// Title of a notice about a message that was not sent.
        notice_not_sent,
        /// Title of a notice about a message that may not have been sent.
        notice_maybe_not_sent,
        /// Button of a notice from a group: opens a field for an answer.
        notice_reply_to_all,
        /// Button of a notice: marks its chat read. Short: it stands beside
        /// two others.
        notice_mark_read,

        // Errors (by `CoreError` category).
        /// Network.
        error_network,
        /// Auth.
        error_auth,
        /// Storage.
        error_storage,
        /// Protocol.
        error_protocol,
        /// Validation.
        error_validation,
        /// Not found.
        error_not_found,
        /// A file could not be written.
        error_save,
        /// A file could not be opened in another app.
        error_open,

        // Units.
        /// Bytes.
        unit_bytes,
        /// Kilobytes.
        unit_kb,
        /// Megabytes.
        unit_mb,
        /// Gigabytes.
        unit_gb,
        /// The decimal separator.
        decimal_separator,

        // The menu bar.
        /// Menu bar: the File menu.
        menu_file,
        /// Menu bar: the Edit menu.
        menu_edit,
        /// Menu bar: the Chat menu.
        menu_chat,
        /// Menu bar: the Window menu.
        menu_window,
        /// Menu item: open the settings.
        menu_settings,
        /// Menu item: lock Pulse now.
        menu_lock,
        /// Menu item: hide Pulse.
        menu_hide,
        /// Menu item: hide the other apps.
        menu_hide_others,
        /// Menu item: show every app again.
        menu_show_all,
        /// Menu item of the menu bar icon: show the window.
        menu_open,
        /// The menu bar icon: nothing is unread in the chats.
        no_new_messages,
        /// Menu item: quit.
        menu_quit,
        /// Menu item: close the window.
        menu_close_window,
        /// Menu item: undo typing.
        menu_undo,
        /// Menu item: redo typing.
        menu_redo,
        /// Menu item: cut.
        menu_cut,
        /// Menu item: copy.
        menu_copy,
        /// Menu item: paste.
        menu_paste,
        /// Menu item: select all.
        menu_select_all,
        /// Menu item: search in every chat.
        menu_search_all,
        /// Menu item: open the chat below in the list.
        menu_next_chat,
        /// Menu item: open the chat above in the list.
        menu_previous_chat,
        /// Menu item: archive the open chat, or bring it back.
        menu_archive,
        /// Menu item: mark the open chat read, or unread.
        menu_mark_read,
        /// Menu item: minimize the window.
        menu_minimize,
        /// Menu item: zoom the window.
        menu_zoom,
        /// Menu item: enter or leave full screen.
        menu_fullscreen,
    }
    formats {
        /// Short weekday names, Monday first (chat list times).
        weekdays: [&'static str; 7],
        /// Full weekday names, Monday first (day separators).
        weekdays_long: [&'static str; 7],
        /// Short month names, January first.
        months: [&'static str; 12],
        /// Full month names, January first, as a heading has them.
        months_long: [&'static str; 12],
        /// "Show 5 more files": the rest of a message's files.
        show_more_files: fn(usize) -> String,
        /// "2 new": the unread badge's label.
        unread: fn(u32) -> String,
        /// "Reply to Anna".
        reply_to: fn(&str) -> String,
        /// Button: remove this address from the list.
        remove_address: fn(&str) -> String,
        /// "To: Anna, Ben and 2 more": above the composer; names, and how
        /// many people are not named.
        message_goes_to: fn(&str, u32) -> String,
        /// "ben@example.com (hidden copy)": a Bcc recipient.
        hidden_copy: fn(&str) -> String,
        /// Above the composer: the closed lock holds the message back, for
        /// want of the keys of these people and of so many more.
        lock_no_key: fn(&str, usize) -> String,
        /// The same, while the user has to say whether the new keys of these
        /// people are theirs.
        lock_key_changed: fn(&str, usize) -> String,
        /// In the forward pane: the same for this address.
        forward_key_changed: fn(&str) -> String,
        /// In the forward pane: the lock of the chat with this address is
        /// closed, and a key is missing.
        forward_held: fn(&str) -> String,
        /// "Messages since 2 Dec": the oldest message Pulse has with a
        /// person.
        messages_since: fn(&str) -> String,
        /// That a list shows only its first rows.
        first_shown: fn(usize) -> String,
        /// "Download Contract.pdf".
        download_file: fn(&str) -> String,
        /// "Open Contract.pdf": in the app macOS chooses for it.
        open_file: fn(&str) -> String,
        /// "Remove Contract.pdf".
        remove_file: fn(&str) -> String,
        /// "Copy code 482913": the button under a message with a sign-in code.
        copy_code: fn(&str) -> String,
        /// "You reacted 👍": beside *Undo*, while it has not gone out.
        you_reacted: fn(&str) -> String,
        /// "sends in 4 s": how long there is to undo.
        sends_in: fn(i64) -> String,
        /// "👍 not sent": the preview of a chat.
        reaction_not_sent: fn(&str) -> String,
        /// "👍: status unknown".
        reaction_unknown: fn(&str) -> String,
        /// "👍 on “See you on Friday”": the preview of a chat, from the emoji
        /// and the message it is on.
        reaction_on: fn(&str, &str) -> String,
        /// "Invited by Anna Novak (anna@example.com)": on an invitation.
        meeting_from: fn(&str) -> String,
        /// "Saved to Downloads as Contract.pdf".
        saved_to: fn(&str) -> String,
        /// "Subject: Invoice": the line over a message, for screen readers.
        subject_line: fn(&str) -> String,
        /// "Messages with anna@home.example": the line over the messages of
        /// one address of a person, for screen readers.
        address_line: fn(&str) -> String,
        /// "Forwarded from Karol": a forwarded message's card, for screen
        /// readers.
        forwarded_from: fn(&str) -> String,
        /// Banner: a forward to this address failed after its pane was left.
        forward_failed: fn(&str) -> String,
        /// Notice: a file could not be read (a folder, for one).
        file_unreadable: fn(&str) -> String,
        /// Notice: the composer could not take a file just then.
        file_not_attached: fn(&str) -> String,
        /// "Contract.pdf is larger than 25 MB".
        file_too_large: fn(&str) -> String,
        /// Banner: the account is offline.
        account_offline: fn(&str) -> String,
        /// Banner: the account needs sign-in.
        account_needs_sign_in: fn(&str) -> String,
        /// Banner: the account cannot sync.
        account_failed: fn(&str) -> String,
        /// Banner: the account's outgoing server cannot be reached.
        sending_offline: fn(&str) -> String,
        /// Banner: the outgoing server refuses the sign-in.
        sending_refused: fn(&str) -> String,
        /// Banner: the outgoing mail waits for another reason.
        sending_failed: fn(&str) -> String,
        /// Under a message that waits for its time: when it goes out.
        goes_out: fn(&str) -> String,
        /// Under a failed send: the mail server's reason.
        not_sent_reason: fn(&str) -> String,
        /// The question before deleting a chat from the list, by its title.
        delete_chat_named: fn(&str) -> String,
        /// Title of the reminder dialog, by the chat's title.
        remind_about: fn(&str) -> String,
        /// The time on the row of a chat put away: when it comes back.
        remind_until: fn(&str) -> String,
        /// The question before leaving a newsletter, by its chat's title.
        unsubscribe_from: fn(&str) -> String,
        /// What it does: the host the request goes to.
        unsubscribe_one_click: fn(&str) -> String,
        /// Under it: the message that names the host, by subject and date.
        unsubscribe_source: fn(&str, &str) -> String,
        /// It is done on a page of this host, in the browser.
        unsubscribe_on_page: fn(&str) -> String,
        /// This host refused the request.
        unsubscribe_refused: fn(&str) -> String,
        /// This host could not be reached, or did not answer the request.
        unsubscribe_unanswered: fn(&str) -> String,
        /// "Options for me@example.com": the accessible name of an account's
        /// menu.
        account_options_named: fn(&str) -> String,
        /// "Remove me@example.com": the accessible name of the *Remove*
        /// button of an account or of a sender whose images load.
        remove_account_named: fn(&str) -> String,
        /// Title of the dialog that joins a person's chats, by their name.
        join_title: fn(&str) -> String,
        /// "Merge “Anna” and “Anna Novak”?": the question's title.
        join_question: fn(&str, &str) -> String,
        /// What happens; the chat keeps this name.
        join_question_text: fn(&str) -> String,
        /// The addresses, separated by commas, whose mail is in one chat then.
        join_addresses: fn(&str) -> String,
        /// "Copy anna@home.example": the accessible name of the button.
        copy_named: fn(&str) -> String,
        /// "Show the key of anna@home.example": the accessible name of the
        /// button.
        key_open_named: fn(&str) -> String,
        /// "Separate anna@home.example": the accessible name of the button.
        separate_named: fn(&str) -> String,
        /// The warning about a new address: the address of the person with that
        /// name whom the user knows, then the new one.
        new_address_line: fn(&str, &str) -> String,
        /// In a question about a person: the addresses it goes for.
        every_address: fn(&str) -> String,
        /// "Block news@shop.example?": the question's title.
        block_question: fn(&str) -> String,
        /// "Edit Thanks": the accessible name of the button in Settings.
        template_edit_named: fn(&str) -> String,
        /// "Delete Thanks?": the question's title.
        template_delete_title: fn(&str) -> String,
        /// "Unblock news@shop.example": the accessible name of the button in
        /// Settings.
        unblock_named: fn(&str) -> String,
        /// "Remove me@example.com?": the question's title.
        remove_account_title: fn(&str) -> String,
        /// What switching encryption on does, for the account's address.
        encryption_question_text: fn(&str) -> String,
        /// What replacing the key of this address means.
        replace_key_text: fn(&str) -> String,
        /// Title of the dialog about the key of this address.
        key_title: fn(&str) -> String,
        /// The warning about sends that may or may not have gone out.
        uncertain_sends_warning: fn(u32) -> String,
        /// The warning about messages that wait for their time.
        scheduled_sends_warning: fn(u32) -> String,
        /// How many messages of an account could not be read.
        unreadable_messages: fn(u32) -> String,
        /// "Removing… 120 of 500".
        removing_progress: fn(u32, u32) -> String,
        /// How much of a file is sent: `2`, `3.4 MB`.
        part_of: fn(&str, &str) -> String,
        /// "12 remote images aren't shown, 3 of them trackers": above an
        /// original. All of them, then the trackers.
        remote_images_blocked: fn(u32, u32) -> String,
        /// "3 tracking images aren't shown", which nothing loads.
        trackers_removed: fn(u32) -> String,
        /// Button: "Always load from news@example.com".
        always_load_images_from: fn(&str) -> String,
        /// "Remote images from news@example.com load automatically."
        remote_images_remembered: fn(&str) -> String,
        /// Pictures inside the message that an original cannot show.
        pictures_missing: fn(u32) -> String,
        /// After a wipe: the sign-ins left in the keychain.
        wipe_keychain_left: fn(u32) -> String,
        /// Title of a notice summing up several new messages.
        notice_new_messages: fn(u32) -> String,
        /// Title of a notice summing up several reminders.
        notice_reminders: fn(u32) -> String,
    }
}
