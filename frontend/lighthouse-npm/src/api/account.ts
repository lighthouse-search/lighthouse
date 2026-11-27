import { getApiURL } from "../api-url.js";
import { getRequest, requestJson } from "../request.js";
import type { Account, DataResponse } from "../types.js";

/** The signed-in account. */
async function me(): Promise<DataResponse<Account>> {
  return requestJson<DataResponse<Account>>(`${getApiURL()}/account/me`, getRequest());
}

/** Every account on the instance. */
async function list(): Promise<DataResponse<Account[]>> {
  return requestJson<DataResponse<Account[]>>(`${getApiURL()}/account/list`, getRequest());
}

const account = { me, list };
export default account;
