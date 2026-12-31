ALTER TABLE parity_compact_error
    ADD CONSTRAINT parity_compact_error_kind_length
        CHECK (char_length(error_kind) <= 128),
    ADD CONSTRAINT parity_compact_error_message_length
        CHECK (char_length(error_message) <= 512);
