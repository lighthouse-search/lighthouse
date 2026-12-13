
diesel::table! {
    accounts (id) {
        id -> Varchar,
        name -> Nullable<Text>,
        username -> Nullable<Text>,
        email -> Nullable<Text>,
        profile_pic -> Nullable<Text>,
        pronouns -> Nullable<Text>,
        created -> Nullable<BigInt>,
        locked -> Nullable<Bool>,
        suspended -> Nullable<Bool>,
        admin -> Bool
    }
}

// Password hashes live apart from accounts so they can't end up in an account response by accident.
diesel::table! {
    passwords (account_id) {
        account_id -> Varchar,
        // Argon2id PHC string (includes the salt and parameters).
        password_hash -> Text,
        updated -> Nullable<BigInt>
    }
}

// id is the SHA-256 (hex) of the reset token emailed to the person.
diesel::table! {
    password_resets (id) {
        id -> Varchar,
        account_id -> Varchar,
        created -> Nullable<BigInt>,
        expires -> BigInt
    }
}

diesel::table! {
    crawler_queue (id) {
        id -> BigInt,
        url -> Nullable<Text>, // https://user:password@example.com:443/page
        referrer -> Nullable<Text>,
        status -> Nullable<Text>, // considering, pending, crawling, crawled, blocked, disallowed, failed
        crawling_node -> Nullable<Text>,
        crawling_since -> Nullable<BigInt>,
        created -> BigInt,
        depth -> Nullable<Integer>, // How many more links to follow from this page (`lighthouse crawl --depth`); NULL: no limit.
    }
}

// A signed-in browser (or other client). Created at sign-in with the ed25519 public key the client generated; every
// request it makes after that carries an RFC 9421 signature with keyid = id. Signing out deletes the row.
diesel::table! {
    device (id) {
        id -> Varchar,
        account_id -> Varchar,
        name -> Nullable<Text>,
        // Raw 32-byte ed25519 public key, base64.
        public_key -> Text,
        created -> BigInt,
    }
}

diesel::allow_tables_to_appear_in_same_query!(accounts, passwords, password_resets, crawler_queue, device);
