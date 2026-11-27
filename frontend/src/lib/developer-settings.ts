// Helper + shared id for the developer settings dialog. Kept in its own module
// (separate from the component) so the component file only exports a React
// component — otherwise Next.js Fast Refresh bails to a full page reload.

export const DIALOG_ID = "developer_settings_dialog";

// The library (`@oracularhades/lighthouse` api-url.ts) reads this key at
// request time, so changing it repoints every API call. Unset = use the origin
// the frontend is served from.
export const CUSTOM_API_STORAGE_KEY = "custom_api";

// Open the dialog from anywhere (it's mounted once, globally, in _app).
export function openDeveloperSettings(): void {
  if (typeof document === "undefined") { return; }
  const dialog = document.getElementById(DIALOG_ID);
  if (dialog instanceof HTMLDialogElement) {
    dialog.showModal();
  }
}
