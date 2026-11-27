use diesel::prelude::*;

use serde_json::json;

use crate::responses::*;
use crate::structs::*;
use crate::tables::*;

pub async fn account_me(auth: RequestAuthenticationOutput) -> ApiResult {
    let mut db = crate::DB_POOL.get()?;

    let account_result: Accounts = accounts::table
    .filter(accounts::id.eq(&auth.account_id))
    .select(accounts::all_columns)
    .first::<Accounts>(&mut db)?;

    let accounts_me: AccountsMe = account_result.into();

    ok(json!({
        "ok": true,
        "data": accounts_me,
    }))
}

// TODO: This isn't verifying administrator permissions; any signed-in account can list every account.
pub async fn account_list(_auth: RequestAuthenticationOutput) -> ApiResult {
    let mut db = crate::DB_POOL.get()?;

    let account_result: Vec<Accounts> = accounts::table
    .select(accounts::all_columns)
    .load::<Accounts>(&mut db)?;

    let account_public_result: Vec<AccountsAdmin> = account_result
    .into_iter()
    .map(AccountsAdmin::from)
    .collect();

    ok(json!({
        "ok": true,
        "data": account_public_result,
    }))
}
