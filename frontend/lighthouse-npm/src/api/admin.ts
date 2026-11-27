import { getApiURL } from "../api-url.js";
import { getRequest, postRequest, requestJson } from "../request.js";
import type { DataResponse, IndexJob, IndexJobAction, OkResponse } from "../types.js";

/** Crawl jobs. */
async function job_list(): Promise<DataResponse<IndexJob[]> & { took: number }> {
  return requestJson<DataResponse<IndexJob[]> & { took: number }>(`${getApiURL()}/admin/index/job/list`, getRequest());
}

/** Create or delete crawl jobs. */
async function job_update(actions: IndexJobAction[]): Promise<OkResponse> {
  return requestJson<OkResponse>(`${getApiURL()}/admin/index/job/update`, postRequest({ actions }));
}

const admin = { index: { job: { list: job_list, update: job_update } } };
export default admin;
